//! Exercise the real check and the scratch copy without registry dependencies.
use serde_json::Value;
mod support;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        let path = support::temp_dir("audit");
        let project = Self(path);
        fs::write(
            project.0.join("Cargo.toml"),
            "[package]\nname='lean'\nversion='0.1.0'\nedition='2021'\n",
        )
        .unwrap();
        fs::create_dir(project.0.join("src")).unwrap();
        fs::write(project.0.join("src/lib.rs"), source).unwrap();
        project
    }
    fn audit(&self, flags: &[&str]) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .args(["borrowmap", "audit", "--json"])
            .args(flags)
            .args(["--", "--offline"])
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = cargo_borrowmap::apply::invalidate(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn audit_only_lists_checks_that_pass_and_only_offers_copy_patches() {
    let source = r#"pub fn redundant(x: String) -> String { x.clone() }
pub fn essential(x: String) -> (String,String) { (x.clone(), x) }
#[cfg(any())]
fn excluded(x: String) -> String { x.clone() }
fn length(x: &mut String) -> usize { x.len() }
pub fn api(x: &mut String) -> usize { length(x) + x.len() }
pub fn read(x: &mut String) -> usize { x.len() }
fn disabled_parameter(#[cfg(any())] x: &mut String) {}
fn disabled_element(x: String) { let _ = [#[cfg(any())] x.clone(), x]; }
"#;
    let project = Project::new(source);
    let report = project.audit(&[]);
    let findings = report["cases"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{report}");
    let copy = findings.iter().find(|c| c["category"] == "copy").unwrap();
    assert_eq!(copy["pins"][0]["line"], 1);
    assert_eq!(copy["fixes"][0]["edits"][0]["before"], ".clone()");
    let private = findings
        .iter()
        .find(|c| c["category"] == "private")
        .unwrap();
    assert_eq!(private["pins"][0]["line"], 5);
    assert!(private["fixes"][0]["edits"].as_array().unwrap().is_empty());
    assert!(private["fixes"][0]["patch"]
        .as_str()
        .unwrap()
        .contains("fn length(x: &String)"));
    assert!(private["fixes"][0]["review_id"].is_string());
    assert!(private["fixes"][0]["advisory"].is_string());
    assert_eq!(report["audit_counts"]["findings"], 2);
    assert!(private["fixes"][0]["number"].is_null());
    let report = project.audit(&["--public"]);
    let public = report["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["category"] == "public" && c["pins"][0]["line"] == 7)
        .unwrap();
    assert!(public["fixes"][0]["edits"].as_array().unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(project.0.join("src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn diff_checks_only_changed_lines_and_tests_can_disprove_equivalence() {
    // The second clone type-checks as a move, but its custom Clone has
    // observable behavior. Keep the unrelated, unchanged clone out of scope.
    let before = r#"pub fn unchanged(x: String) -> String { x.clone() }
pub struct Count(u8);
impl Clone for Count { fn clone(&self) -> Self { Count(self.0 + 1) } }
pub fn next(x: Count) -> Count { x }
#[test] fn increments() { assert_eq!(next(Count(0)).0, 1); }
"#;
    let project = Project::new(before);
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&project.0)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args([
                "-c",
                "user.name=BorrowMap test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=.no-hooks",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--quiet"]);
    git(&["add", "--", "src/lib.rs"]);
    git(&["commit", "--quiet", "-m", "fixture"]);
    let after = before.replace("Count { x }", "Count { x.clone() }");
    fs::write(project.0.join("src/lib.rs"), &after).unwrap();
    fs::write(project.0.join("src/untracked.rs"), before).unwrap();
    let report = project.audit(&["--diff", "HEAD", "--verify-tests"]);
    assert_eq!(report["audit_diff"]["tracked_only"], true);
    assert_eq!(report["audit_diff"]["untracked_rust"], 1);
    assert_eq!(report["cases"][0]["fixes"][0]["review_id"], "r1");
    assert_eq!(report["examined"], 1, "{report}");
    assert_eq!(report["cases"][0]["pins"][0]["line"], 4);
    assert_eq!(report["tests"]["passed"], 1);
    assert_eq!(
        report["cases"][0]["fixes"][0]["tests"]["new_failures"], 1,
        "{report}"
    );
    assert!(report["cases"][0]["fixes"][0]["number"].is_null());
    assert_eq!(
        fs::read_to_string(project.0.join("src/lib.rs")).unwrap(),
        after
    );
}

#[test]
fn removing_an_explicit_conversion_is_not_evidence_of_an_allocation_saved() {
    let source = r#"
pub fn check(r:Result<(),()>) -> Result<(),String>{
    r.map_err(|_| "remote dropped reply".to_string())?;
    Ok(())
}
"#;
    let project = Project::new(source);
    let r = project.audit(&[]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["tier"], "review", "{r}");
    assert!(f["cost"].as_str().unwrap().contains("may still allocate"));
    assert!(f["number"].is_number());
}

#[test]
fn expression_probes_distinguish_active_calls_from_disabled_siblings() {
    let dir = Project::new(
        r#"pub fn take(x:String)->String {
        #[cfg(all())] { x.clone() }
        #[cfg(any())] { x.clone() }
    }
    pub fn one(x:String)->String {
        match true {
            #[cfg(any())] true => x.to_owned(),
            _ => x.clone()
        }
    }
    fn count(x:&mut String)->usize { #![allow(unused)] x.len() }
    "#,
    );
    let r = dir.audit(&[]);
    let active = r["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["pins"][0]["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(active, [2, 8, 11], "{r}");
    assert_eq!(r["audit_counts"]["unconfirmed"], 2);
    assert_eq!(r["audit_gaps"].as_array().unwrap().len(), 2);
}

#[test]
fn an_unrelated_passing_test_cannot_authorize_a_signature_audit() {
    let dir = Project::new(
        r#"
        trait Select { fn select(&self) -> u8; }
        pub struct V;
        impl Select for V { fn select(&self) -> u8 { 1 } }
        impl V { #[allow(dead_code)] fn select(&mut self) -> u8 { 2 } }
        pub fn read(v:&V)->u8 { v.select() }
        mod inner { pub fn length(x:&mut String)->usize {x.len()} }
        struct Slot(*mut u32);
        impl Slot { fn get(&mut self)->&mut u32 {unsafe { &mut *self.0 }} }
        #[test] fn math() {assert_eq!(1+2,3);}
    "#,
    );
    let r = dir.audit(&["--verify-tests"]);
    let cases = r["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3, "{r}");
    for c in cases {
        let f = &c["fixes"][0];
        assert_eq!(c["category"], "private");
        assert_eq!(f["dimensions"]["api"], "Internal signature");
        assert_eq!(f["tests"]["passed"], 1);
        assert!(f["number"].is_null());
        assert_eq!(f["permission"], "review-only");
        assert_eq!(f["edits"].as_array().unwrap().len(), 0);
    }
}
