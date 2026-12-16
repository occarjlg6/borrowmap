//! Exercise the verification boundary with real, offline Cargo workspaces.
use cargo_borrowmap::list;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

mod support;

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        Self(support::temp_dir("test evidence"))
    }
    fn put(&self, file: &str, body: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    fn package(&self, path: &str, name: &str, deps: &str, code: &str) {
        self.put(
            &format!("{path}/Cargo.toml"),
            &format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2021'\n{deps}\n"),
        );
        self.put(&format!("{path}/src/lib.rs"), code);
    }
    fn run(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .args(["--json", "--verify-tests", "--offline"])
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            matches!(out.status.code(), Some(0 | 1)),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn transitively_blocked_baselines_do_not_hide_a_working_fix() {
    let dir = Project::new();
    dir.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['base','app','client','unrelated']",
    );
    dir.package("base","base","","pub fn size(s:String)->usize {let _saved=s; s.len()}\n#[test] fn unit(){assert_eq!(size(\"hey\".into()),3);}");
    dir.package(
        "app",
        "app",
        "[dependencies]\nbase={path='../base'}",
        "pub use base::size;\n#[test] fn unit(){ assert_eq!(size(String::new()),0); }",
    );
    dir.package(
        "client",
        "client",
        "[dependencies]\napp={path='../app'}",
        "#[test] fn unit(){assert_eq!(app::size(\"abc\".into()),3);}",
    );
    dir.package("unrelated", "unrelated", "", "#[test] fn unit() {}");
    let r = dir.run(&["--workspace"]);
    let b = &r["tests"];
    assert_eq!(b["incomplete"], false, "{b}");
    assert_eq!(b["skipped"], json!(["app", "base", "client"]));
    assert_eq!(b["passed"], 1);
    let first = &r["cases"][0]["fixes"][0];
    assert_eq!(first["number"], 1, "{first}");
    assert_eq!(first["tests"]["passed"], 4);
    assert_eq!(first["tests"]["edited_tested_after_only"], json!(["base"]));
    assert!(first["proof"]
        .as_str()
        .unwrap()
        .contains("tested only after the edit"));
    let r = dir.run(&["--test-scope=affected"]);
    let tests = &r["cases"][0]["fixes"][0]["tests"];
    assert_eq!(tests["ran"], json!(["app", "base", "client"]));
    assert_eq!(tests["passed"], 3);
    dir.put(
        "client/src/lib.rs",
        "#[test] fn unit(){assert_eq!(app::size(\"abc\".into()),4);}",
    );
    let r = dir.run(&["--test-scope", "affected"]);
    for f in list(&r["cases"][0]["fixes"])
        .iter()
        .filter(|f| f["check"] == "ok")
    {
        assert!(f["number"].is_null());
        assert_eq!(f["tests"]["new_failure_details"][0]["package"], "client");
    }
}

#[test]
fn workspace_features_and_explicit_test_limits() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['app','stock','client']",
    );
    d.package(
        "stock",
        "stock",
        "",
        r#"
pub struct Stock(pub bool);
impl Stock { pub fn change(&mut self){self.0 = true;} }
/// ```compile_fail
/// let mut s=stock::Stock(false);
/// let old = stock::label(&s,"value");
/// s.change();
/// println!("{old}");
/// ```
pub fn label<'a>(s:&'a Stock, word:&'a str) -> &'a str {
    if s.0 { &word[..0] } else { word }
}"#,
    );
    d.package(
        "client",
        "client",
        "[dependencies]\nstock={path='../stock'}",
        "#[test] fn worker() {assert!(!stock::Stock(false).0);}",
    );
    d.package(
        "app",
        "app",
        "[features]\nlabels=[]\n[dependencies]\nstock={path='../stock'}",
        r#"
#[cfg(feature="labels")]
pub fn receive(s:&mut stock::Stock, sku:&str)->String {
    let before=stock::label(s,sku);
    s.change();
    format!("{before}")
}
#[test]
fn old_value() { assert_eq!(receive(&mut stock::Stock(false),"A"),"A"); }
"#,
    );
    let find = |r: &Value| {
        list(&r["cases"][0]["fixes"])
            .iter()
            .find(|f| f["kind"] == "Signature")
            .unwrap()
            .clone()
    };
    for flags in [
        &["--workspace", "-F", "labels"][..],
        &["--features=app/labels"],
        &[
            "-p",
            "app",
            "--features",
            "labels",
            "--test-scope",
            "workspace",
        ],
    ] {
        let r = d.run(flags);
        let b = &r["tests"];
        assert_eq!(b["passed"], 2, "{b}");
        assert_eq!(b["incomplete"], false);
        let fix = find(&r);
        assert!(fix["number"].is_null(), "{fix}");
        let t = &fix["tests"];
        assert_eq!(t["by_kind"]["doc"]["failed"], 1, "{t}");
        assert_eq!(t["new_failure_details"][0]["package"], "stock");
        assert_eq!(t["by_kind"]["unit"]["passed"], 2);
        assert_eq!(t["ran"], json!(["app", "client", "stock"]));
        assert_eq!(r["cases"][0]["fixes"][0]["number"], 1);
    }
    let f = find(&d.run(&["-p", "app", "-Flabels"]));
    assert!(f["number"].is_null());
    assert_eq!(f["tests"]["incomplete"], true);
    assert_eq!(f["tests"]["ran"], json!(["app"]));
    assert_eq!(f["tests"]["outside_selection"], json!(["stock"]));
    assert!(!f["proof"].as_str().unwrap().contains("tests ok"));
}

#[test]
fn broad_check_targets_do_not_drop_doctests_and_old_failures_are_distinct() {
    let d = Project::new();
    d.package(
        ".",
        "doc_only",
        "",
        r#"
pub struct State(String);
impl State {
    fn peek(&self)->&str{&self.0}
    fn clear(&mut self){self.0.clear();}
}
/// ```
/// assert_eq!(doc_only::read(),"hello");
/// ```
pub fn read()->String{
    let mut s=State("hello".into());
    let old=s.peek();
    s.clear();
    format!("{old}")
}
#[test] fn smoke(){}
"#,
    );
    for target in ["--tests", "--all-targets"] {
        let r = d.run(&["--", target]);
        let f = list(&r["cases"][0]["fixes"])
            .iter()
            .find(|f| f["kind"] == "EffectOrder")
            .unwrap();
        assert!(f["number"].is_null());
        assert_eq!(f["tests"]["new_failures"], 1, "{f}");
        assert_eq!(f["tests"]["new_failure_details"][0]["kind"], "doc");
        assert_eq!(f["tests"]["by_kind"]["unit"]["passed"], 1);
    }
    let r = d.run(&["--unit-only"]);
    let t = &r["cases"][0]["fixes"][0]["tests"];
    assert_eq!(t["passed"], 1);
    assert_eq!(t["doc_requested"], false);
    assert!(!list(&t["notes"]).is_empty());
    d.put("examples/stale.rs", "fn main(){let _:u32 = false;}");
    let r = d.run(&[]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["number"], 1, "{f}");
    assert_eq!(f["tests"]["passed"], 2);
    assert!(!list(&f["tests"]["notes"]).is_empty());
    let full = d.run(&["--all-targets"]);
    // If the library fails first, Cargo does not even reach the
    // example until a candidate is applied in the private copy.
    assert!(full.to_string().contains("E0308"), "{full}");
    assert!(list(&full["cases"][0]["fixes"])
        .iter()
        .all(|f| f["number"].is_null()));
}

#[test]
fn identity_includes_real_targets_and_survives_doctest_line_shifts() {
    let d = Project::new();
    d.package(
        ".",
        "shift",
        "",
        r#"
pub fn echo(s:String)->String {
    s.clone(
    )
}
/// ```
/// assert_eq!(1,2);
/// ```
/// ```no_run
/// panic!("not run");
/// ```
pub fn f() {}
#[test] fn smoke(){ panic!("test from_log ... ok"); }
#[test] #[ignore="not available"] fn manual(){}
"#,
    );
    d.put("tests/a.rs", "#[test] fn smoke(){}");
    d.put("tests/b.rs", "#[test] fn smoke(){panic!();}");
    let r = d.run(&["audit"]);
    let b = &r["tests"];
    assert_eq!(b["incomplete"], false, "{b}");
    assert_eq!(b["by_kind"]["doc"]["failed"], 1);
    assert_eq!(b["by_kind"]["integration"]["failed"], 1);
    assert_eq!(b["by_kind"]["unit"]["failed"], 1);
    assert_eq!(b["ignored"], 1);
    assert_eq!(b["passed"], 2);
    assert!(list(&b["failure_details"])
        .iter()
        .any(|e| e["file"] == "tests/b.rs" && e["name"] == "smoke"));
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["number"], 1, "{f}");
    assert_eq!(f["tests"]["new_failures"], 0);
    assert_eq!(list(&f["tests"]["existing_failure_details"]).len(), 3);
}

#[test]
fn custom_harness_and_test_build_errors_never_claim_a_green_suite() {
    let d = Project::new();
    d.package(
        ".",
        "custom",
        "[[test]]\nname='script'\nharness=false",
        "pub fn hello(){}",
    );
    d.put("tests/script.rs", "fn main(){println!(\"custom checks\");}");
    let r = d.run(&[]);
    let b = &r["tests"];
    assert_eq!(b["incomplete"], false, "{b}");
    assert_eq!(list(&b["custom"]).len(), 1);
    assert!(b["summary"].as_str().unwrap().contains("Custom harness"));
    d.put("tests/script.rs", "fn main(){std::process::exit(1);}");
    let b = d.run(&[])["tests"].clone();
    assert_eq!(b["incomplete"], true, "{b}");
    assert!(!list(&b["errors"]).is_empty());
    d.put("tests/script.rs", "fn main(){let _:bool=4;}");
    d.put("src/lib.rs", "pub fn f(s:String)->String{s.clone()}");
    let r = d.run(&["audit"]);
    let f = &r["cases"][0]["fixes"][0];
    assert!(f["number"].is_null());
    assert!(
        f["tests"]["before_errors"].to_string().contains("E0308"),
        "{f}"
    );
}

#[test]
fn one_old_failure_does_not_mask_a_new_custom_process_failure() {
    let d = Project::new();
    d.package(
        ".",
        "mixed",
        "[[test]]\nname='script'\nharness=false",
        "pub fn f(s:String)->String{s.clone()}\n#[test] fn known_failure(){panic!()}\n",
    );
    d.put(
        "tests/script.rs",
        r#"fn main() {
        if !include_str!("../src/lib.rs").contains("s.clone()") {
            std::process::exit(5)
        }
    }"#,
    );
    let r = d.run(&["audit"]);
    assert_eq!(r["tests"]["incomplete"], false, "{r}");
    assert_eq!(list(&r["tests"]["failures"]).len(), 1);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["tests"]["incomplete"], true, "{f}");
    assert!(
        f["tests"]["after_errors"]
            .to_string()
            .contains("tests/script.rs"),
        "{f}"
    );
    assert!(f["number"].is_null());
}

#[test]
fn a_timeout_withholds_the_patch_and_stops_repeated_execution() {
    let d = Project::new();
    d.package(
        ".",
        "timeout",
        "",
        r#"
pub fn length(s:String)->usize {let _moved=s; s.len()}
#[test] fn too_slow(){std::thread::sleep(std::time::Duration::from_secs(8));}
"#,
    );
    let r = d.run(&["--test-timeout", "1"]);
    assert_eq!(
        list(&r["trace"])
            .iter()
            .filter(|t| t["timed_out"] == true)
            .count(),
        1,
        "{r}"
    );
    for f in list(&r["cases"][0]["fixes"])
        .iter()
        .filter(|f| f["check"] == "ok")
    {
        assert!(f["number"].is_null());
        assert_eq!(f["tests"]["timed_out"], true);
        assert_eq!(f["tests"]["incomplete"], true);
    }
}

#[test]
fn scalar_read_precedes_the_feature_switch_and_both_builds_are_checked() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['relay','client']",
    );
    d.package(
        "relay",
        "relay",
        "[features]\nbackground=[]",
        r#"
fn send(_:String) {}
pub fn deliver(body:String) -> usize {
    #[cfg(feature="background")]
    let result = std::thread::spawn(move || send(body)).join().unwrap();
    #[cfg(not(feature="background"))]
    let result = send(body.clone());
    result;
    body.len()
}
#[test]
fn size(){ assert_eq!(deliver("é".into()),2); }
"#,
    );
    d.package(
        "client",
        "client",
        "[dependencies]\nrelay={path='../relay'}",
        r#"
#[test] fn consumer(){ assert_eq!(relay::deliver("db".into()),2); }
"#,
    );
    let r = d.run(&["--workspace", "--features", "relay/background"]);
    let fixes = list(&r["cases"][0]["fixes"]);
    let f = &fixes[0];
    assert_eq!(f["kind"], "Measure", "{f}");
    assert_eq!(f["number"], 1);
    assert_eq!(f["tests"]["passed"], 2);
    assert!(list(&f["edits"])
        .iter()
        .any(|e| e["before"] == "body.clone()" && e["replacement"] == "body"));
    for f in fixes.iter().filter(|f| f["number"].is_number()) {
        let cfg = list(&f["configuration_checks"]);
        assert_eq!(cfg.len(), 2, "{f}");
        assert!(cfg
            .iter()
            .all(|c| c["result"] == "passed"
                && !c["command"].as_str().unwrap().contains("--features")));
        assert!(!f["patch"]
            .as_str()
            .unwrap()
            .contains("let value = body.clone()"));
    }
}

#[test]
fn default_feature_consumer_can_reject_a_feature_unified_signature() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['base','app']",
    );
    d.package(
        "base",
        "base",
        "[features]\nupdate=[]",
        r#"
pub struct Store { pub label:String, pub count:usize }
impl Store { pub fn count(&mut self)->usize { self.count } }
#[cfg(feature="update")]
pub fn run(s:&mut Store) {
    let label=&s.label;
    let n=s.count();
    println!("{label}:{n}");
}
#[cfg(not(feature="update"))]
pub const F:fn(&mut Store)->usize = Store::count;
"#,
    );
    d.package(
        "app",
        "app",
        "[dependencies]\nbase={path='../base'}",
        "pub use base::Store;",
    );
    let r = d.run(&["--workspace", "--features", "base/update", "--", "--tests"]);
    let f = list(&r["cases"][0]["fixes"])
        .iter()
        .find(|f| f["title"] == "Try a shared receiver")
        .unwrap();
    assert!(f["number"].is_null(), "{f}");
    assert_eq!(f["check"], "unverified");
    assert!(list(&f["configuration_checks"])
        .iter()
        .any(|c| c["package"] == "app"
            && c["result"] == "regression"
            && c["command"].as_str().unwrap().contains("--tests")));
}

#[test]
fn the_only_feature_gate_can_be_in_a_downstream_caller() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['base','app']",
    );
    d.package(
        "base",
        "base",
        "",
        r#"
pub struct Store { pub label:String, pub count:usize }
impl Store { pub fn count(&mut self)->usize { self.count } }
pub fn run(s:&mut Store) {
    let label=&s.label;
    let n=s.count();
    println!("{label}:{n}");
}
#[test]
fn exercise() { run(&mut Store { label: "a".into(), count: 1 }); }
"#,
    );
    d.package(
        "app",
        "app",
        "[features]\nswitch=[]\n[dependencies]\nbase={path='../base'}",
        r#"
pub use base::Store;
#[cfg(not(feature="switch"))]
pub const F:fn(&mut Store)->usize = Store::count;
#[test]
fn exercise() { base::run(&mut Store { label: "a".into(), count: 1 }); }
"#,
    );
    let r = d.run(&["--workspace", "--all-features"]);
    let fixes = list(&r["cases"][0]["fixes"]);
    let f = fixes
        .iter()
        .find(|f| f["title"] == "Try a shared receiver")
        .unwrap();
    // With all features enabled both unit tests passed on this edit, but
    // changing the receiver invalidates the default caller's function type.
    assert!(f["number"].is_null(), "{f}");
    assert!(list(&f["configuration_checks"]).iter().any(|c| {
        c["package"] == "app"
            && c["result"] == "regression"
            && c["error"].as_str().is_some_and(|s| s.contains("E0308"))
    }));
    assert!(fixes
        .iter()
        .any(|f| f["number"] == 1 && f["tests"]["passed"] == 2));
}

#[test]
fn keeps_explicit_release_and_tests_the_scalar_snapshot_instead_of_borrowing_a_guard() {
    let d = Project::new();
    d.package(
        ".",
        "guard",
        "",
        r#"
use std::sync::Mutex;
pub fn update_twice(m:&Mutex<i32>)->i32 {
    let mut g=m.lock().unwrap();
    *g+=1;
    drop(g);
    let mut g2=m.lock().unwrap();
    *g2+=10;
    *g + *g2
}
#[test] fn preserves_release(){assert_eq!(update_twice(&Mutex::new(1)),14);}
"#,
    );
    let r = d.run(&["--test-timeout", "15"]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["number"], 1, "{f}");
    assert_eq!(f["tier"], "review");
    assert_eq!(f["tests"]["passed"], 1);
    assert!(f["patch"].as_str().unwrap().contains("let g_value = *g;"));
    assert!(!f["patch"].as_str().unwrap().contains("drop(&"));
}

#[test]
fn two_blocking_errors_get_a_single_verified_patch_for_the_consumer() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['ledger','consumer']",
    );
    d.package(
        "ledger",
        "ledger",
        "",
        r#"
pub fn post(entries:&mut Vec<String>,line:String,sink:&dyn Fn(&str)) {
    entries.push(line);
    sink(&line);
}
pub fn close(m:&std::sync::Mutex<Vec<String>>,sink:&dyn Fn(usize))->usize {
    let guard=m.lock().unwrap();
    drop(guard);
    sink(guard.len());
    guard.len()
}
"#,
    );
    d.package(
        "consumer",
        "consumer",
        "[dependencies]\nledger={path='../ledger'}",
        r#"
#[test] fn both() {
    let m=std::sync::Mutex::new(vec![String::from("a")]);
    let mut entries=Vec::new();
    ledger::post(&mut entries,"line".into(),&|s|assert_eq!(s,"line"));
    assert_eq!(ledger::close(&m,&|n|{assert!(m.try_lock().is_ok());assert_eq!(n,1);}),1);
}
"#,
    );
    let r = d.run(&["--workspace"]);
    assert_eq!(list(&r["cases"]).len(), 2, "{r}");
    for case in list(&r["cases"]) {
        let f = &case["fixes"][0];
        assert_eq!(f["number"], 1, "{f}");
        assert_eq!(f["kind"], "Combined");
        assert_eq!(f["tests"]["passed"], 1);
        assert_eq!(f["tier"], "review");
        assert_eq!(list(&f["components"]).len(), 2);
        assert_eq!(list(&f["addresses"]).len(), 2);
        assert_eq!(f["verified_dependents"], json!(["consumer", "ledger"]));
    }
    let out = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
        .args(["apply", "1", "--report", r["report_id"].as_str().unwrap()])
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let file = fs::read_to_string(d.0.join("ledger/src/lib.rs")).unwrap();
    assert!(file.contains("entries.push(line.clone());"));
    assert!(file.contains("let guard_len = guard.len();\n    drop(guard);"));
    assert_eq!(file.matches("guard_len").count(), 3);
}

#[test]
fn a_previously_uncompiled_consumer_needs_independent_evidence() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['base','app']",
    );
    d.package(
        "base",
        "base",
        "",
        r#"
pub fn push(log:&mut Vec<String>,s:String)->usize { log.push(s);s.len() }
#[test] fn smoke(){ assert_eq!(push(&mut vec![],String::new()),0); }
"#,
    );
    d.package(
        "app",
        "app",
        "[dependencies]\nbase={path='../base'}",
        r#"
pub fn hidden(){let s=String::new().as_str();println!("{s}");}
"#,
    );
    let r = d.run(&["-p", "base"]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["number"], 1, "{f}");
    assert_eq!(f["newly_visible"][0]["code"], "E0716");
    assert_eq!(f["failed_dependents"], json!(["app"]));
    assert_eq!(f["tier"], "review");
    assert_eq!(f["remaining"], 1);
    assert!(!f["proof"].as_str().unwrap().contains("rustc ok"));
    let all = d.run(&["--workspace"]);
    assert!(!list(&all["cases"][0]["fixes"])
        .iter()
        .any(|f| f["number"].is_number()));
    d.put(
        "base/src/lib.rs",
        "pub async fn push(log:&mut Vec<String>,s:String)->usize {log.push(s);s.len()}",
    );
    let opaque = d.run(&["-p", "base"]);
    assert!(list(&opaque["cases"][0]["fixes"])
        .iter()
        .all(|f| f["newly_visible"].is_null() && f["number"].is_null()));
}

#[test]
fn workspace_policy_prevents_excluded_tests_even_when_workspace_scope_is_requested() {
    let dir = Project::new();
    dir.put(
        "Cargo.toml",
        r#"[workspace]
resolver="2"
members=["base","client","live"]
[workspace.metadata.borrowmap.tests]
exclude-packages=["live"]
exclude-targets=["client/remote_db"]
"#,
    );
    let marker = dir.0.join("target/service-was-called");
    let contact =
        format!(r#"#[test] fn contact() {{ std::fs::write({marker:?}, "contact").unwrap(); }}"#);
    dir.package("live", "live", "", &contact);
    dir.package(
        "base",
        "base",
        "",
        r#"pub fn size(s:String)->usize {let _saved=s; s.len()}
#[test] fn unit(){assert_eq!(size("hey".into()),3);}"#,
    );
    dir.package(
        "client",
        "client",
        "[dependencies]\nbase={path='../base'}",
        "#[test] fn local(){assert_eq!(base::size(String::new()),0);}",
    );
    dir.put("client/tests/remote_db.rs", &contact);
    let r = dir.run(&["-p", "base", "--test-scope", "workspace"]);
    assert_eq!(r["tests"]["protected"], json!(["client", "live"]));
    let choice = &r["cases"][0]["fixes"][0];
    assert!(choice["number"].is_null(), "{choice}");
    assert!(choice["tests"]["errors"].to_string().contains("policy"));
    assert!(!marker.exists());
    let units = dir.run(&["--workspace", "--unit-only"]);
    assert_eq!(units["tests"]["protected"], json!(["live"]));
    let choice = &units["cases"][0]["fixes"][0];
    assert_eq!(choice["number"], 1, "{choice}");
    assert_eq!(choice["tests"]["ran"], json!(["base", "client"]));
    assert!(!marker.exists());
    dir.put(
        "Cargo.toml",
        r#"[workspace]
resolver="2"
members=["base","client","live"]
[workspace.metadata.borrowmap.tests]
exclude-targets=["client/misspelled"]
"#,
    );
    let rejected = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
        .args(["--verify-tests", "--workspace", "--offline"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("client/misspelled"));
    assert!(!marker.exists());
    // Positive control that the protected test would leave a marker.
    let control = Command::new("cargo")
        .args(["test", "--offline", "-p", "live", "--lib"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert!(control.status.success(), "{control:?}");
    assert!(marker.exists());
}

#[test]
fn affected_tests_cannot_silently_drop_a_feature_of_an_indirect_dependency() {
    let dir = Project::new();
    dir.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['flags','bridge','worker']",
    );
    dir.package(
        "flags",
        "flags",
        "[features]\nexpress=[]",
        r#"pub fn express()->bool { cfg!(feature="express") }"#,
    );
    dir.package(
        "bridge",
        "bridge",
        "[dependencies]\nflags={path='../flags'}",
        "pub use flags::express;",
    );
    dir.package(
        "worker",
        "worker",
        "[dependencies]\nbridge={path='../bridge'}",
        r#"
pub fn size(s:String)->usize {let _saved=s; s.len()}
#[test] fn delivery_only_fails_in_requested_configuration(){
    assert_eq!(size("ok".into()),2);
    assert!(!bridge::express());
}
"#,
    );
    let all = dir.run(&["--workspace", "-Fflags/express"]);
    let broken = &all["cases"][0]["fixes"][0];
    assert!(broken["number"].is_null());
    assert_eq!(broken["tests"]["new_failures"], 1, "{broken}");
    let guidance = all["cases"][0]["guidance"].as_str().unwrap();
    assert!(
        guidance.contains("delivery_only_fails_in_requested_configuration"),
        "{guidance}"
    );
    let narrow = dir.run(&["--workspace", "-Fflags/express", "--test-scope", "affected"]);
    let held = &narrow["cases"][0]["fixes"][0];
    assert!(held["number"].is_null(), "{held}");
    let guidance = narrow["cases"][0]["guidance"].as_str().unwrap();
    for cue in [
        held["review_id"].as_str().unwrap(),
        "flags/express",
        "--test-scope selected",
    ] {
        assert!(guidance.contains(cue), "{guidance}");
    }
    assert_eq!(held["tests"]["incomplete"], true);
    assert!(held["tests"]["errors"]
        .to_string()
        .contains("flags/express"));
}

#[test]
fn empty_and_ignored_harnesses_do_not_borrow_a_green_result_from_another_package() {
    let dir = Project::new();
    dir.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['base','app']",
    );
    dir.package("base", "base", "", "pub fn length(s:String)->usize {let _saved=s; s.len()}\n#[test] #[ignore] fn later(){ panic!() }");
    dir.package("app", "app", "", "#[test] fn unit() {}");
    let r = dir.run(&["--workspace"]);
    let fix = &r["cases"][0]["fixes"][0];
    assert_eq!(fix["tests"]["passed"], 1);
    assert_eq!(fix["tests"]["ignored"], 1);
    assert_eq!(fix["tests"]["ran"], json!(["app", "base"]));
    assert_eq!(fix["tests"]["exercised"], json!(["app"]));
    assert_eq!(fix["tests"]["empty_edited"], json!(["base"]));
    assert!(fix["proof"]
        .as_str()
        .unwrap()
        .contains("no tests ran in base"));
    assert!(!fix["proof"].as_str().unwrap().contains("tests ok"));
}

#[test]
fn generated_package_selectors_survive_registry_collisions_and_feature_changes() {
    // The dependency already belongs to the CLI's lockfile and is available
    // to the offline suite. The workspace member can even be its own release.
    for version in ["0.1.0", "1.0.157"] {
        let d = Project::new();
        d.put(
            "Cargo.toml",
            &format!(
                r#"[package]
name = "serde_json"
version = "{version}"
edition = "2021"
[features]
tasks = []
[dependencies]
released = {{package = "serde_json", version = "=1.0.157"}}
"#
            ),
        );
        d.put(
            "src/lib.rs",
            r#"
pub use released::Value;
#[cfg(feature="tasks")]
pub fn count(job:String) -> usize { let _work = job; job.len() }
#[cfg(feature="tasks")]
#[test] fn exact_count(){ assert_eq!(count("A".into()),1); }
"#,
        );
        let mut flags = vec!["-F", "tasks"];
        if version == "0.1.0" {
            flags.push("-p=serde_json@0.1.0");
        }
        let r = d.run(&flags);
        let f = &r["cases"][0]["fixes"][0];
        assert_eq!(r["selection"]["selected"], json!(["serde_json"]));
        assert_eq!(f["number"], 1, "{f}");
        assert_eq!(f["tests"]["passed"], 1, "{f}");
        let check = &f["configuration_checks"][0];
        assert_eq!(check["result"], "passed", "{check}");
        let expected = if version == "0.1.0" {
            "-p serde_json@0.1.0"
        } else {
            "-p path+file:"
        };
        assert!(
            check["command"].as_str().unwrap().contains(expected),
            "{check}"
        );
    }
}

#[test]
fn workspace_with_package_flag_still_covers_all_non_excluded_members() {
    let d = Project::new();
    d.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['a','b','c']",
    );
    for member in ["a", "b", "c"] {
        d.package(member, member, "", "#[test] fn ready(){}");
    }
    let r = d.run(&["--workspace", "-p", "a", "--exclude=c"]);
    assert_eq!(r["selection"]["selected"], json!(["a", "b"]));
    assert_eq!(r["tests"]["ran"], json!(["a", "b"]));
    assert_eq!(r["tests"]["passed"], 2);
}

#[test]
fn external_markdown_tracks_the_attribute_when_edits_move_it() {
    for owner in [
        "#![doc = include_str!(\"../README.md\")]",
        "#[doc = include_str!(\"../README.md\")]\npub mod guide {}",
    ] {
        for after in [false, true] {
            if after && owner.starts_with("#!") {
                continue;
            }
            let dir = Project::new();
            let body="pub fn take(x:std::sync::Arc<String>)->std::sync::Arc<String>{\nstd::sync::Arc::clone(\n&x\n)\n}";
            let src = if after {
                format!("{body}\n{owner}\n")
            } else {
                format!("{owner}\n{body}\n{}", "// padding\n".repeat(12))
            };
            dir.package(".", "guide", "", &src);
            dir.put(
                "README.md",
                "\n\n\n\n\n\n\n```rust\nassert_eq!(3+4,7);\n```\n",
            );
            let r = dir.run(&["audit"]);
            let fix = &r["cases"][0]["fixes"][0];
            assert_eq!(fix["tests"]["by_kind"]["doc"]["passed"], 1, "{r}");
            assert_eq!(fix["tests"]["incomplete"], false, "{r}");
            assert_eq!(fix["number"], 1);
        }
    }
}

#[test]
fn normalized_doc_target_collisions_keep_each_test_in_its_package() {
    let dir = Project::new();
    dir.put(
        "Cargo.toml",
        "[workspace]\nresolver='2'\nmembers=['a','b','c']",
    );
    let doc = "/// ```\n/// assert_eq!(1,1);\n/// ```\n";
    dir.package(
        "a",
        "foo-core",
        "",
        &format!("{doc}pub fn take(x:String)->String{{x.clone()}}"),
    );
    dir.package("b", "foo_core", "", &format!("{doc}pub fn other(){{}}"));
    dir.package(
        "c",
        "extra",
        "[lib]\nname='foo_core'",
        &format!("{doc}pub fn third(){{}}"),
    );
    let r = dir.run(&["audit", "--workspace"]);
    let t = &r["cases"][0]["fixes"][0]["tests"];
    assert_eq!(t["incomplete"], false, "{r}");
    assert_eq!(t["by_kind"]["doc"]["passed"], 3);
    for pkg in ["foo-core", "foo_core", "extra"] {
        assert!(list(&t["targets"])
            .iter()
            .any(|a| a["kind"] == "doc" && a["package"] == pkg && a["passed"] == 1));
    }
}
