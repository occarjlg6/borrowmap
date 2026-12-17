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
    assert_eq!(a["test_plan"]["provisional"], true);
    assert_eq!(a["test_plan"]["passes_at_most"], 8);
    assert_eq!(a["test_plan"]["packages"], serde_json::json!(["supply"]));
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
fn plans_for_wide_feature_graphs_bound_both_runs_and_previews() {
    let features = (0..300)
        .map(|i| format!("choice_{i:03}=[]\n"))
        .collect::<String>();
    let p = Project::new(&features, "pub fn get(s:String)->String{s.clone()}");
    let flags = ["--plan", "--max-configs", "3", "--max-trials", "9"];
    let plan = p.audit(&flags, 0);
    assert_eq!(plan, p.audit(&flags, 0));
    assert_eq!(plan["rows"].as_array().unwrap().len(), 3);
    assert_eq!(plan["limits"]["cargo_checks"], 9);
    assert_eq!(plan["omitted_count"], 298);
    assert_eq!(plan["omitted"].as_array().unwrap().len(), 128);
    assert!(!p.0.join("target").exists());
}

#[test]
fn exclusive_variants_keep_separate_positions_and_shared_site_has_each_baseline() {
    let p = Project::new(FEATURES, EXCLUSIVE);
    let r = p.audit(&["--verify-tests"], 0);
    assert_eq!(r["matrix"]["completed"], 4);
    assert_eq!(r["matrix"]["site_attempts"], 12);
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
    let summary = String::from_utf8_lossy(&filtered.stdout);
    assert_eq!(summary.matches("[m4]").count(), 2, "{summary}");
    assert!(!summary.contains("[m1]"));
    assert!(!summary.contains("Tests were not requested"));
    assert!(summary.contains("tests 1 passed"));
    assert!(summary.contains("Full audit · 3 sites examined · 3 findings"));
    let wrong_row = p.run(&["show", "--plain", "--filter", "config:m1 feature:remote"]);
    assert!(String::from_utf8_lossy(&wrong_row.stdout).contains("0 of 3"));
    let id = r["cases"][1]["fixes"][0]["review_id"].as_str().unwrap();
    let show = p.run(&["show", id]);
    assert!(show.status.success());
    let text = String::from_utf8_lossy(&show.stdout);
    assert!(text.contains("m1 · unconfirmed"), "{text}");
    assert!(
        text.contains(&format!("m4 · compiled · {id} · 1 passed")),
        "{text}"
    );
    assert!(
        text.contains("Selected build · cargo borrowmap audit") && text.contains("supply/remote"),
        "{text}"
    );
    assert!(!text.contains("cargo borrowmap apply"), "{text}");
    assert_eq!(text.matches("An implicit conversion").count(), 1, "{text}");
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

#[test]
fn broken_backend_custom_condition_and_missing_target_keep_distinct_evidence() {
    let p = Project::new(
        r#"default=['base']
base=[]
other=[]
[workspace]
[workspace.metadata.borrowmap.profiles.alt]
args=['--no-default-features','-F','other']
[workspace.metadata.borrowmap.profiles.elsewhere]
args=['--target','aarch64-unknown-borrowmap-missing']"#,
        r#"
#![allow(unexpected_cfgs)]
#[cfg(all(feature="other",feature="base"))] compile_error!("incompatible backends");
#[cfg(local_backend)] pub fn local(k:String)->String {k.clone()}
pub fn normalize(k:String)->String {k.clone()}
#[cfg(feature="other")]
#[test]fn retained(){assert_eq!(normalize("a".into()),"b");}
"#,
    );
    let mixed = p.audit(&["--features", "other"], 2);
    let failed = &mixed["matrix"]["rows"][0];
    assert_eq!(failed["status"], "failed");
    let error = failed["problem"].as_str().unwrap().replace('\\', "/");
    assert!(
        error.contains("incompatible backends") && error.contains("src/lib.rs:3"),
        "{error}"
    );
    assert_eq!(mixed["matrix"]["rows"][1]["status"], "complete");
    assert!(mixed["matrix"]["notes"]
        .to_string()
        .contains("local_backend"));
    assert!(!mixed["cases"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["function"] == "local"));
    let report = p.audit(&["--profile", "alt", "--verify-tests"], 0);
    let row = &report["matrix"]["rows"][0];
    assert!(row["check"]
        .as_str()
        .unwrap()
        .contains("--no-default-features"));
    assert_eq!(row["tests"]["by_kind"]["unit"]["failed"], 1);
    let fix = &report["cases"][0]["fixes"][0];
    assert_eq!(fix["tests_verdict"], "existing-failures");
    assert_eq!(fix["tests"]["new_failures"], 0);
    assert_eq!(fix["permission"], "review-only");

    let saved = p.0.join("target/borrowmap/latest.json");
    let before = fs::read(&saved).unwrap();
    let missing = p.run(&[
        "audit",
        "--matrix",
        "--offline",
        "--profile",
        "elsewhere",
        "--json",
    ]);
    assert_eq!(missing.status.code(), Some(2));
    let message = String::from_utf8_lossy(&missing.stderr);
    assert!(
        message.contains("aarch64-unknown-borrowmap-missing")
            && message.contains("rustc --print target-list"),
        "{message}"
    );
    assert!(!message.contains("--crate-name"));
    assert_eq!(before, fs::read(saved).unwrap());
}

#[test]
fn completed_build_does_not_imply_completed_tests() {
    let p = Project::new(
        "",
        r#"pub fn normalize(k:String)->String {k.clone()}
#[test] fn slow(){std::thread::sleep(std::time::Duration::from_secs(10));}"#,
    );
    let report = p.audit(
        &[
            "--max-configs",
            "1",
            "--verify-tests",
            "--test-timeout",
            "1",
        ],
        0,
    );
    let row = &report["matrix"]["rows"][0];
    assert_eq!(row["status"], "complete");
    assert_eq!(row["tests"]["timed_out"], true);
    assert_eq!(row["tests"]["incomplete"], true);
    let fix = &report["cases"][0]["fixes"][0];
    assert_eq!(fix["tests_verdict"], "timeout");
    assert!(fix["number"].is_null());
    assert_eq!(
        report["cases"][0]["matrix_evidence"][0]["tests"],
        "Tests timed out"
    );
}

#[test]
fn unavailable_runner_cannot_turn_an_empty_test_log_into_success() {
    let p = Project::new(
        "",
        "pub fn get(s:String)->String{s.clone()}\n#[test] fn required() {}",
    );
    let rustc = Command::new("rustc").arg("-vV").output().unwrap();
    let version = String::from_utf8(rustc.stdout).unwrap();
    let host = version
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .unwrap()
        .replace('-', "_")
        .to_ascii_uppercase();
    let out = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
        .args([
            "borrowmap",
            "audit",
            "--matrix",
            "--max-configs",
            "1",
            "--offline",
            "--verify-tests",
            "--json",
        ])
        .env(
            format!("CARGO_TARGET_{host}_RUNNER"),
            "borrowmap-absent-test-runner",
        )
        .current_dir(&p.0)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["matrix"]["rows"][0]["tests"]["incomplete"], true);
    let fix = &report["cases"][0]["fixes"][0];
    assert_eq!(fix["tests_verdict"], "incomplete");
    assert_eq!(fix["permission"], "review-only");
    assert_eq!(
        report["cases"][0]["matrix_evidence"][0]["tests"],
        "Tests incomplete"
    );
}

#[test]
fn small_plans_reach_several_complementary_sites_before_repeating_defaults() {
    let p = Project::new(
        "default=['base']\nbase=[]\ncache=[]\nremote=[]\nmetrics=[]\nspare=[]",
        r#"
#[cfg(all(feature="base",feature="cache"))]
pub fn cache() {}
#[cfg(feature="remote")]
pub fn send(s:String)->String {s.clone()}
#[cfg(not(feature="remote"))]
pub fn send(s:String)->String {s.to_owned()}
#[cfg(feature="metrics")]
pub fn count(s:String)->String {s.to_owned()}
#[cfg(not(feature="metrics"))]
pub fn count(s:String)->String {s.clone()}
"#,
    );
    let args = ["--max-configs", "2", "--plan"];
    let preview = p.audit(&args, 0);
    assert_eq!(preview, p.audit(&args, 0));
    assert!(!p.0.join("target").exists());
    assert!(!p.0.join("Cargo.lock").exists());
    let rows = preview["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(!rows[0]["check"].as_str().unwrap().contains("--features"));
    let sample = rows[1]["check"].as_str().unwrap();
    assert!(sample.contains("supply/metrics,supply/remote"), "{sample}");
    assert!(!sample.contains("spare"));
    let more = p.audit(&["--plan", "--max-configs", "16"], 0);
    let checks = more["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["check"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        checks
            .iter()
            .filter(|cmd| cmd.contains("supply/cache") && !cmd.contains("--no-default-features"))
            .count(),
        1
    );
    assert!(checks
        .iter()
        .any(|cmd| cmd.contains("supply/metrics") && cmd.contains("--no-default-features")));
    let result = p.audit(&["--max-configs", "2"], 0);
    let cases = result["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    assert!(cases
        .iter()
        .all(|case| case["fixes"][0].get("number").is_none()));
}

#[test]
fn proposed_samples_avoid_conflicts_including_default_feature_aliases() {
    let p = Project::new(
        "default=['portable']\nportable=['local']\nlocal=[]\nremote=[]\nnetwork=[]\nlogging=[]",
        r#"
#[cfg(all(feature="remote",feature="local"))] compile_error!("one backend only");
#[cfg(all(feature="network",feature="logging"))] compile_error!("unsupported pair");
pub fn client() -> bool {
    cfg!(feature="remote") || cfg!(not(feature="remote")) ||
    cfg!(feature="network") || cfg!(not(feature="network")) ||
    cfg!(feature="logging") || cfg!(not(feature="logging"))
}
"#,
    );
    let plan = p.audit(&["--plan", "--max-configs", "16"], 0);
    for row in plan["rows"].as_array().unwrap() {
        let check = row["check"].as_str().unwrap();
        assert!(
            !check.contains("supply/remote") || check.contains("--no-default-features"),
            "{check}"
        );
        assert!(
            !check.contains("supply/network") || !check.contains("supply/logging"),
            "{check}"
        );
    }
    let explicit = p.audit(&["--plan", "-F", "remote"], 0);
    assert!(explicit["rows"][0]["check"]
        .as_str()
        .unwrap()
        .contains("-F remote"));
}

#[test]
fn ranking_is_separate_from_permissions_and_keeps_namesakes_distinct() {
    let source = r#"
fn callback(_: &mut String) {}
fn convert(x: impl Into<String>) -> String { x.into() }
pub fn pass(s: &str) -> String { convert(s.to_owned()) }
mod left {
    #[cfg(not(feature="write"))]
    fn inspect(s:&mut String) -> usize {s.len()}
    #[cfg(feature="write")]
    fn inspect(s:&mut String) -> usize {s.push('a'); s.len()}
}
mod right {
    fn inspect(s:&mut String) -> usize {s.len()}
}
pub fn direct(s:String) -> String { s.clone() }
"#;
    let p = Project::new("write=[]", source);
    let r = p.audit(&[], 0);
    let cases = r["cases"].as_array().unwrap();
    let impacts = cases
        .iter()
        .map(|c| c["impact"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(impacts, ["direct", "direct", "direct", "indirect", "low"]);
    let methods = cases
        .iter()
        .filter(|c| c["function"] == "inspect")
        .collect::<Vec<_>>();
    assert_eq!(methods.len(), 2);
    assert_ne!(methods[0]["id"], methods[1]["id"]);
    assert_eq!(methods[0]["fixes"].as_array().unwrap().len(), 1);
    assert_eq!(methods[1]["fixes"].as_array().unwrap().len(), 2);
    assert!(r["audit_gaps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["configuration"] == "m2" && g["line"] == 9));
    assert!(cases[3]["impact_reason"]
        .as_str()
        .unwrap()
        .contains("callee"));
    assert!(cases[4]["impact_reason"]
        .as_str()
        .unwrap()
        .contains("empty body"));
    for c in cases {
        for fix in c["fixes"].as_array().unwrap() {
            assert_eq!(fix["permission"], "review-only");
        }
    }
    let low = p.run(&["show", "--plain", "--filter", "impact:low"]);
    let output = String::from_utf8_lossy(&low.stdout);
    assert!(
        output.contains("1 of 5") && output.contains("empty body"),
        "{output}"
    );
    assert_eq!(fs::read_to_string(p.0.join("src/lib.rs")).unwrap(), source);
}

#[test]
fn nested_conditions_and_test_policy_are_visible_before_any_build() {
    let source = r#"
#[cfg_attr(feature="a", cfg(all(feature="b",feature="c")))]
fn maybe(arg: &mut i32) -> i32 {*arg}
#[cfg(platform_override)]
fn external(_: &mut i32) {}
#[test] fn forbidden() { panic!("no tests authorized"); }
"#;
    let p = Project::new("a=[]\nb=[]\nc=[]", source);
    let path = p.0.join("Cargo.toml");
    let extended = fs::read_to_string(&path).unwrap()
        + "\n[workspace.metadata.borrowmap.tests]\nexclude-packages=['supply']\n";
    fs::write(&path, extended).unwrap();
    let plan = p.audit(&["--plan", "--verify-tests", "--unit-only"], 0);
    assert_eq!(plan["test_plan"]["passes_at_most"], 0);
    assert_eq!(plan["test_plan"]["unit_only"], true);
    assert_eq!(plan["test_plan"]["excluded"], serde_json::json!(["supply"]));
    assert!(plan["rows"].as_array().unwrap().iter().any(|r| r["check"]
        .as_str()
        .unwrap()
        .contains("supply/a,supply/b,supply/c")));
    assert!(plan["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().unwrap().contains("platform_override")));
    assert!(!p.0.join("target").exists());
    assert!(!p.0.join("Cargo.lock").exists());
}

#[test]
fn workspace_features_are_qualified_and_observed_through_forwarding() {
    let p = Project::new("", "");
    fs::write(
        p.0.join("Cargo.toml"),
        r#"
[workspace]
members=["core_lib","client","ignored"]
resolver="2"
"#,
    )
    .unwrap();
    let add = |name: &str, manifest: &str, src: &str| {
        let root = p.0.join(name);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2021'\n{manifest}\n"),
        )
        .unwrap();
        fs::write(root.join("src/lib.rs"), src).unwrap();
    };
    add(
        "core_lib",
        "[features]\nextra=[]",
        r#"
#[cfg(feature="extra")] pub fn get(s:String)->String {s.clone()}
pub fn any(s:String)->String {s.clone()}
"#,
    );
    add(
        "client",
        r#"
[dependencies]
core_lib={path="../core_lib",optional=true}
[features]
extra=["dep:core_lib","core_lib/extra"]
[[bin]]
name="run"
path="src/main.rs"
required-features=["extra"]
"#,
        "pub fn empty() {}",
    );
    fs::write(
        p.0.join("client/src/main.rs"),
        r#"
fn main() {let v=String::new(); let _ = core_lib::get(v.clone());}
"#,
    )
    .unwrap();
    add(
        "ignored",
        "[features]\nextra=[]",
        "compile_error!(\"excluded\");",
    );
    let flags = ["--workspace", "--exclude", "ignored"];
    let plan = p.audit(&["--workspace", "--exclude", "ignored", "--plan"], 0);
    let commands = plan["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["command"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(commands
        .iter()
        .all(|c| c.contains("--exclude ignored") && !c.contains("ignored/extra")));
    assert!(commands.iter().any(|c| c.contains("client/extra")));
    assert!(commands.iter().any(|c| c.contains("core_lib/extra")));
    assert!(!p.0.join("Cargo.lock").exists());
    let r = p.audit(&flags, 0);
    let rows = r["matrix"]["rows"].as_array().unwrap();
    let forwarded = rows
        .iter()
        .find(|row| row["check"].as_str().unwrap().contains("client/extra"))
        .unwrap();
    assert!(forwarded["active_features"]["core_lib"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s == "extra"));
    let binary = r["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["package"] == "client")
        .unwrap();
    assert_eq!(binary["fixes"].as_array().unwrap().len(), 1);
    assert_eq!(binary["fixes"][0]["configuration"], forwarded["name"]);
    assert!(rows.iter().all(|row| row["tests"].is_null()));
}
