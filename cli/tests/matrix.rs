//! Run real Cargo selections in local, registry-independent workspaces.
use serde_json::Value;
mod support;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Project(PathBuf);
impl Project {
    fn new(features: &str, source: &str) -> Self {
        let dir = support::temp_dir("configuration");
        fs::write(dir.join("Cargo.toml"),format!("[package]\nname='supply'\nversion='0.1.0'\nedition='2021'\n[features]\n{features}\n")).unwrap();
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
        Self(dir)
    }
    fn run(&self, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .arg("borrowmap")
            .args(flags)
            .env("CARGO_NET_OFFLINE", "true")
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn audit(&self, flags: &[&str], code: i32) -> Value {
        let out = self.run(&[&["audit", "--matrix", "--offline", "--json"][..], flags].concat());
        assert_eq!(
            out.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = cargo_borrowmap::apply::invalidate(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}
const EXCLUSIVE: &str = r#"
#[cfg(all(feature="local",feature="remote"))]
compile_error!("choose one backend");
#[cfg(feature="local")]
pub fn get(s:String)->String {s.clone()}
#[cfg(feature="remote")]
pub fn get(s:String)->String {s.to_owned()}
pub fn shared(s:String)->String {s.clone()}
#[test] fn passes(){assert_eq!(shared("a".into()),"a");}
"#;
const FEATURES: &str = "default=['local']\nlocal=[]\nremote=[]";

#[test]
fn plan_does_not_build_or_write_and_preserves_selections() {
    let p = Project::new(FEATURES, EXCLUSIVE);
    let flags = [
        "--plan",
        "--max-configs",
        "2",
        "--verify-tests",
        "--lib",
        "-p",
        "supply",
    ];
    let a = p.audit(&flags, 0);
    assert_eq!(a, p.audit(&flags, 0));
    assert_eq!(a["rows"].as_array().unwrap().len(), 2);
    assert_eq!(a["omitted_count"], 2);
    for row in a["rows"]
        .as_array()
        .unwrap()
        .iter()
        .chain(a["omitted"].as_array().unwrap())
    {
        let cmd = row["check"].as_str().unwrap();
        assert!(cmd.contains("-p supply") && cmd.contains("--lib") && cmd.contains("--offline"));
        assert!(!cmd.contains("supply/remote") || cmd.contains("--no-default-features"));
        assert!(!cmd.contains("supply/local,supply/remote"));
    }
    let a = p.audit(&["--plan", "--all-features"], 0);
    assert_eq!(a["rows"].as_array().unwrap().len(), 1);
    assert!(a["rows"][0]["check"]
        .as_str()
        .unwrap()
        .contains("--all-features"));
    assert!(!p.0.join("Cargo.lock").exists());
    assert!(!p.0.join("target").exists());
}

#[test]
fn exclusive_variants_keep_separate_positions_and_shared_site_has_each_baseline() {
    let p = Project::new(FEATURES, EXCLUSIVE);
    let r = p.audit(&["--verify-tests"], 0);
    assert_eq!(r["matrix"]["completed"], 4);
    assert_eq!(r["matrix"]["partial"], false);
    assert_eq!(r["examined"], 3);
    assert_eq!(r["cases"].as_array().unwrap().len(), 3);
    assert!(r.get("tests").is_none());
    for row in r["matrix"]["rows"].as_array().unwrap() {
        assert_eq!(row["tests"]["passed"], 1);
    }
    assert_eq!(r["cases"][2]["fixes"].as_array().unwrap().len(), 4);
    assert_ne!(r["cases"][0]["id"], r["cases"][1]["id"]);
    assert_eq!(r["cases"][1]["fixes"][0]["configuration"], "m4");
    assert_eq!(r["cases"][1]["matrix_evidence"][0]["result"], "unconfirmed");
    let mut ids = std::collections::BTreeSet::new();
    for f in r["cases"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["fixes"].as_array().unwrap())
    {
        assert_eq!(f["permission"], "review-only");
        assert_eq!(f["remaining"], 0);
        assert!(!f["proof"].as_str().unwrap().contains("other error"));
        assert_eq!(f["tier"], "blocked");
        assert!(f.get("number").is_none());
        assert_eq!(f["edits"], serde_json::json!([]));
        assert!(ids.insert(f["review_id"].as_str().unwrap()));
    }
    let filtered = p.run(&[
        "show",
        "--plain",
        "--filter",
        "config:m4 feature:remote tests:passed",
    ]);
    assert!(
        String::from_utf8_lossy(&filtered.stdout).contains("2 of 3"),
        "{filtered:?}"
    );
    let wrong_row = p.run(&["show", "--plain", "--filter", "config:m1 feature:remote"]);
    assert!(String::from_utf8_lossy(&wrong_row.stdout).contains("0 of 3"));
    assert!(p.run(&["show", "r1"]).status.success());
    assert!(!p.run(&["apply", "1"]).status.success());
    assert_eq!(
        fs::read_to_string(p.0.join("src/lib.rs")).unwrap(),
        EXCLUSIVE
    );
}

#[test]
fn partial_builds_are_visible_and_total_exhaustion_keeps_the_old_report() {
    let p = Project::new(
        "broken=[]\nvalid=[]",
        r#"
#[cfg(feature="broken")] compile_error!("missing environment");
pub fn take(s:String)->String {s.clone()}
"#,
    );
    let r = p.audit(&[], 2);
    let rows = r["matrix"]["rows"].as_array().unwrap();
    assert_eq!(r["matrix"]["partial"], true);
    assert!(rows.iter().any(|row| row["status"] == "failed"));
    assert!(rows.last().unwrap()["status"] == "complete");
    let path = p.0.join("target/borrowmap/latest.json");
    let first = fs::read(&path).unwrap();
    let stopped = p.run(&["audit", "--matrix", "--max-trials=1", "--json"]);
    assert_eq!(stopped.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&stopped.stderr).contains("No configuration completed"));
    assert_eq!(fs::read(&path).unwrap(), first);
    let cap = rows[0]["cargo_checks"].to_string();
    let r = p.audit(&["--max-trials", &cap], 2);
    assert_eq!(r["matrix"]["completed"], 1);
    assert_eq!(r["matrix"]["cargo_checks"].to_string(), cap);
    assert_eq!(r["matrix"]["rows"][1]["status"], "incomplete");
    assert_eq!(r["matrix"]["rows"][2]["status"], "skipped");
}
