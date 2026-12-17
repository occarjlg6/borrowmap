use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
mod support;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        let p = support::temp_dir("check");
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
        .arg("borrowmap")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn run(dir: &Path, args: &[&str]) -> Value {
    let output = cli(dir, args);
    assert!(
        matches!(output.status.code(), Some(0 | 1 | 3)),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn workspace(path: &Path) {
    fs::create_dir_all(path.join("src")).unwrap();
    fs::write(
        path.join("Cargo.toml"),
        "[package]\nname='sample'\nversion='0.1.0'\nedition='2021'\n",
    )
    .unwrap();
    fs::write(path.join("src/main.rs"), "fn main() {}\n").unwrap();
}

#[test]
fn normal_run_is_noninteractive_and_builds_only_in_scratch() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    let output = cli(&tmp.0, &["--offline"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(!tmp.0.join("Cargo.lock").exists());
    assert!(tmp.0.join("target/borrowmap/scratch/Cargo.lock").exists());
    for args in [
        ["--", "--target-dir=target"],
        ["--", "--message-format=short"],
        ["--offline", "--bad-option"],
    ] {
        assert_eq!(cli(&tmp.0, &args).status.code(), Some(2));
    }
}

#[test]
fn compiler_extensions_and_other_messages() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    for (source,kind) in [
        ("fn main() { let n: u32 = false; }","other"),
        ("fn wait(_:impl Send){} fn main(){ wait(async { let x=std::rc::Rc::new(1); async{}.await; drop(x); }); }","send"),
        ("fn bad<'a,'b>(x:&'a str) -> &'b str { x } fn main() {}","lifetime"),
    ]{
        fs::write(tmp.0.join("src/main.rs"),source).unwrap();
        let r=run(&tmp.0,&["--offline","--json"]);
        let items=if kind=="other" {&r["other"]} else {&r["cases"]};
        assert_eq!(items[0]["kind"],kind,"{}",r);
        if kind=="send"{assert!(items[0]["pins"].as_array().unwrap().len()>=3);}
    }
}

#[test]
fn programs_agree_with_primary_spans() {
    // Program shapes reconstructed from section 5.1. Appendix A and section
    // 4.2 supply t09, t06 and t02v verbatim. No external fixtures required.
    let programs: BTreeMap<String, String> =
        serde_json::from_str(include_str!("programs.json")).unwrap();
    let tmp = Temp::new();
    let dir = &tmp.0;
    workspace(dir);
    fs::create_dir(dir.join("src/bin")).unwrap();
    for (name, src) in &programs {
        fs::write(dir.join(format!("src/bin/{name}.rs")), src).unwrap();
    }
    let baseline = Command::new("cargo")
        .args([
            "check",
            "--offline",
            "--all-targets",
            "--keep-going",
            "--message-format=json",
        ])
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", dir.join("target/baseline"))
        .output()
        .unwrap();
    let mut expected = BTreeSet::new();
    let mut failing = BTreeSet::new();
    for line in baseline
        .stdout
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
    {
        let row: Value = serde_json::from_slice(line).unwrap();
        let msg = &row["message"];
        if msg["level"] != "error" {
            continue;
        }
        let primary = msg["spans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["is_primary"] == true)
            .unwrap();
        let code = msg["code"]["code"].as_str().unwrap();
        let file = cargo_borrowmap::workspace::report_path(primary["file_name"].as_str().unwrap());
        expected.insert(format!(
            "{}:{}:{}:{}",
            file, primary["line_start"], primary["column_start"], code
        ));
        failing.insert(file.to_owned());
    }
    let report = run(
        dir,
        &[
            "--json",
            "--max-family",
            "0",
            "--",
            "--offline",
            "--all-targets",
        ],
    );
    let cases = report["cases"].as_array().unwrap();
    let actual = cases
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
    assert_eq!(cases.len(), 23, "{actual:?}");
    assert_eq!(programs.len() - failing.len(), 8);
    assert!(cases.iter().all(|c| c.get("model").is_none()));
}

#[test]
fn unchanged_errors_do_not_block_a_repair_and_flags_reach_trials() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    fs::write(
        tmp.0.join("Cargo.toml"),
        "[package]\nname='sample'\nversion='0.1.0'\nedition='2021'\n[features]\nprod=[]\n",
    )
    .unwrap();
    // Two identically named variables deliberately give the diagnostics the
    // same text. Inserting a borrow shifts the later one in the same file.
    fs::write(
        tmp.0.join("src/main.rs"),
        r#"
#[cfg(feature="prod")]
fn first(v:&Vec<String>){ for item in v.into_iter() {println!("{item}");} }
#[cfg(feature="prod")]
fn second(v:&Vec<String>){ for item in v.into_iter() {println!("{item}");} }
fn main(){}
"#
        .replace("v.into_iter()", "(*v).into_iter()"),
    )
    .unwrap();
    let plain = run(&tmp.0, &["--json", "--offline"]);
    assert_eq!(plain["ok"], true);
    let args = ["--", "--offline", "--features", "prod"];
    let result = cli(&tmp.0, &[&["--json"][..], &args].concat());
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for c in cases {
        let f = &c["fixes"][0];
        assert_eq!(f["check"], "ok", "{c}");
        assert_eq!(f["class"], 0);
        assert!(f["number"].is_number());
        assert_eq!(f["batch"], 2);
    }
    assert!(report["trace"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["purpose"].as_str().unwrap().contains("default features")));
    for t in report["trace"].as_array().unwrap() {
        if t["purpose"].as_str().unwrap().contains("default features") {
            assert!(t["command"]
                .as_str()
                .unwrap()
                .ends_with("--offline -p sample"));
            continue;
        }
        assert!(t["command"]
            .as_str()
            .unwrap()
            .ends_with("--offline --features prod"));
    }
    let short = cli(&tmp.0, &[&["--format", "short"][..], &args].concat());
    let text = String::from_utf8(short.stdout).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.contains("src/main.rs:") && text.contains("cargo borrowmap apply"));
}

#[test]
fn unrelated_failure_stays_visible_when_a_maybe_incorrect_hint_works() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    fs::write(
        tmp.0.join("src/main.rs"),
        r#"
fn consume(_:String){} fn main(){ let word=String::from("mango"); consume(word); println!("{word}"); }
fn broken()->&'static str {let s = String::new(); &s}
"#,
    )
    .unwrap();
    let r = run(&tmp.0, &["--json", "--offline", "--max-family", "0"]);
    let fix = r["cases"][0]["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["check"] == "ok")
        .unwrap();
    assert_eq!(fix["origin"], "rustc");
    assert_eq!(fix["remaining"], 1);
    assert!(fix["patch"].as_str().unwrap().contains(".clone()"));
    assert!(r["cases"][1]["guidance"].is_string());
    assert_eq!(r["cases"][1]["code"], "E0515");
}

#[test]
fn keep_features_enabled_by_reverse_dependencies() {
    let tmp = Temp::new();
    let dir = &tmp.0;
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nresolver='2'\nmembers=['common','consumer','independent']\n",
    )
    .unwrap();
    for (member, manifest, source) in [
        (
            "common",
            "[features]\nprod=[]",
            r#"
#[cfg(feature="prod")]
pub fn extract(word:&Option<String>)->String {word.unwrap()}
"#,
        ),
        (
            "consumer",
            "[dependencies]\ncommon={path='../common',features=['prod']}",
            "",
        ),
        ("independent", "", ""),
    ] {
        let d = dir.join(member);
        fs::create_dir_all(d.join("src")).unwrap();
        fs::write(
            d.join("Cargo.toml"),
            format!("[package]\nname='{member}'\nversion='0.1.0'\nedition='2021'\n{manifest}\n"),
        )
        .unwrap();
        fs::write(d.join("src/lib.rs"), source).unwrap();
    }
    let report = run(dir, &["--json", "--", "--offline", "--workspace"]);
    let fixes = report["cases"][0]["fixes"].as_array().unwrap();
    let wrong = fixes
        .iter()
        .find(|f| f["patch"].as_str().unwrap().contains(".as_ref()"))
        .unwrap();
    assert_eq!(wrong["check"], "partial", "{wrong}");
    assert!(wrong["error"].as_str().unwrap().contains("E0308"));
    assert!(wrong["number"].is_null());
    assert!(fixes.iter().any(|f| f["check"] == "ok" && f["class"] == 4));
}

#[test]
fn reverse_consumers_outside_default_members_are_checked_with_original_selection() {
    let dir = Temp::new();
    fs::write(dir.0.join("Cargo.toml"),"[workspace]\nresolver='2'\nmembers=['core_lib','app','bridge','worker']\ndefault-members=['app']\n").unwrap();
    for (name,dep,src) in [
        ("core_lib","", "pub struct Store {pub name:String,pub count:usize}\nimpl Store {pub fn count(&mut self)->usize {self.count}}"),
        ("bridge","core_lib", "pub use core_lib::Store;"),
        ("app","core_lib", r#"pub fn run(s:&mut core_lib::Store){
            let label=&s.name;
            let n=s.count();
            println!("{label}:{n}");
        }"#),
        ("worker","bridge","pub const F:fn(&mut bridge::Store)->usize = bridge::Store::count;"),
    ] {
        let path=dir.0.join(name);
        fs::create_dir_all(path.join("src")).unwrap();
        let deps=if dep.is_empty(){String::new()}else{format!("[dependencies]\n{dep}={{path='../{dep}'}}\n")};
        fs::write(path.join("Cargo.toml"),format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2021'\n{deps}")).unwrap();
        fs::write(path.join("src/lib.rs"),src).unwrap();
    }
    for args in [
        vec![],
        vec!["-p", "app"],
        vec!["--", "--workspace", "--exclude", "worker"],
    ] {
        let report = run(&dir.0, &[&["--json", "--offline"][..], &args].concat());
        let fix = report["cases"][0]["fixes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["title"] == "Try a shared receiver")
            .unwrap();
        assert_eq!(fix["check"], "rejected", "{fix}");
        assert!(fix["number"].is_null());
        assert_eq!(fix["new_errors"][0]["code"], "E0308");
        assert_eq!(
            fix["new_errors"][0]["location"]["file"],
            "worker/src/lib.rs"
        );
    }
    fs::write(
        dir.0.join("worker/src/lib.rs"),
        "pub fn run(s:&mut bridge::Store)->usize{s.count()}",
    )
    .unwrap();
    let report = run(&dir.0, &["--json", "-p", "app", "--offline"]);
    let fix = report["cases"][0]["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["title"] == "Try a shared receiver")
        .unwrap();
    assert_eq!(fix["check"], "ok", "{fix}");
    assert_eq!(
        fix["verified_dependents"],
        serde_json::json!(["app", "bridge", "core_lib", "worker"])
    );
    assert_eq!(fix["unchecked_dependents"], serde_json::json!([]));
}

#[test]
fn batch_reports_original_errors_separately_and_opaque_returns_are_solo() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    for modifier in ["", "async ", "opaque"] {
        let (prefix, ty) = if modifier == "opaque" {
            ("", "impl AsRef<str>")
        } else {
            (modifier, "String")
        };
        fs::write(tmp.0.join("src/main.rs"),format!("struct D{{s:String}}\n{prefix}fn one(d:&mut D)->{ty}{{d.s}}\nfn two(d:&D)->String{{d.s}}\nfn main(){{}}")).unwrap();
        let report = run(&tmp.0, &["--json", "--offline"]);
        let fixes = report["cases"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["fixes"].as_array().unwrap())
            .filter(|f| f["number"].is_number())
            .collect::<Vec<_>>();
        assert!(fixes.len() >= 2, "{report}");
        for f in &fixes {
            assert_eq!(f["remaining"], 1, "{f}");
            assert!(!f["proof"].as_str().unwrap().contains("rustc ok"));
            if !modifier.is_empty() {
                assert_eq!(f["verified_solo"], true);
            }
        }
        if modifier.is_empty() {
            assert!(fixes
                .iter()
                .any(|f| f["batch"] == 2 && f["batch_remaining"] == 0));
        }
    }
}

#[test]
fn cli_contract_distinguishes_tool_errors_from_compiler_errors_and_test_selection() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    for (cmd, expected) in [
        ("apply", "--dry-run"),
        ("audit", "--public"),
        ("show", "diff"),
    ] {
        let out = cli(&tmp.0, &[cmd, "--help"]);
        assert!(out.status.success());
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(help.contains(expected) && !help.contains("--max-family"));
    }
    let out = cli(&tmp.0, &["--format", "bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("bogus"));
    for (src, want) in [
        ("fn main(){", 3),
        ("", 3),
        ("fn main(){let _:usize=false;}", 3),
        ("fn main(){let s=String::new();drop(s);drop(s);}", 1),
        ("fn main(){}", 0),
    ] {
        fs::write(tmp.0.join("src/main.rs"), src).unwrap();
        let out = cli(&tmp.0, &["--offline"]);
        assert_eq!(out.status.code(), Some(want), "{src:?} {out:?}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains(" 0 │"));
    }
    fs::create_dir(tmp.0.join("tests")).unwrap();
    fs::write(
        tmp.0.join("tests/example.rs"),
        "#[test] fn f(){let s=String::new();drop(s);drop(s);}",
    )
    .unwrap();
    let report = run(&tmp.0, &["--json", "--", "--offline", "--tests"]);
    assert!(!report["cases"].as_array().unwrap().is_empty());
    assert!(report["tests"].is_null());
    let report = run(&tmp.0, &["--json", "--offline", "--verify-tests"]);
    assert!(report["by"]["command"]
        .as_str()
        .unwrap()
        .contains("--verify-tests"));
    assert!(report["tests"]["incomplete"] == true);
}

#[test]
fn generated_rust_errors_have_read_only_paths_without_scratch_locations() {
    let tmp = Temp::new();
    workspace(&tmp.0);
    fs::write(tmp.0.join("build.rs"),r#"fn main(){
        std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("generated.rs"),
        "pub fn bad(s:&String)->String{*s}").unwrap();
    }"#).unwrap();
    fs::write(
        tmp.0.join("src/main.rs"),
        r#"include!(concat!(env!("OUT_DIR"), "/generated.rs"));fn main(){}"#,
    )
    .unwrap();
    let report = run(&tmp.0, &["--json", "--offline"]);
    let case = &report["cases"][0];
    assert_eq!(case["pins"][0]["file"], "<OUT_DIR>/generated.rs");
    assert!(!report.to_string().contains("borrowmap/scratch"), "{case}");
    assert!(case["fixes"].as_array().unwrap().is_empty());
    assert!(case["guidance"].as_str().unwrap().contains("build.rs"));
}

#[test]
fn locked_clean_check_avoids_mirror_and_stale_lock_falls_back_without_mutation() {
    let tmp = Temp::new();
    let dir = &tmp.0;
    workspace(dir);
    assert!(Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(dir)
        .status()
        .unwrap()
        .success());
    let lock = fs::read(dir.join("Cargo.lock")).unwrap();
    let cold = run(dir, &["--offline", "--json"]);
    assert_eq!(cold["baseline"], "scratch");
    assert!(!dir.join("target/debug").exists());
    assert!(cli(dir, &["clean", "--all"]).status.success());
    assert!(!dir.join("target").exists());
    assert!(Command::new("cargo")
        .args(["check", "--offline", "--locked"])
        .current_dir(dir)
        .status()
        .unwrap()
        .success());
    let clean = run(dir, &["--offline", "--json"]);
    assert_eq!(clean["baseline"], "workspace-locked");
    assert_eq!(clean["ok"], true);
    assert!(!dir.join("target/borrowmap/scratch").exists());

    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname='changed'\nversion='0.2.0'\nedition='2021'\n",
    )
    .unwrap();
    let changed = run(dir, &["--offline", "--json"]);
    assert_eq!(changed["baseline"], "scratch");
    assert_eq!(changed["ok"], true);
    assert_eq!(lock, fs::read(dir.join("Cargo.lock")).unwrap());
    assert_eq!(cli(dir, &["--offline", "--locked"]).status.code(), Some(2));
    assert_eq!(lock, fs::read(dir.join("Cargo.lock")).unwrap());
}

#[test]
fn even_locked_workspace_build_scripts_only_run_in_scratch() {
    let tmp = Temp::new();
    let dir = &tmp.0;
    workspace(dir);
    fs::write(
        dir.join("build.rs"),
        r#"fn main(){std::fs::write("marker","built").unwrap();}"#,
    )
    .unwrap();
    assert!(Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(dir)
        .status()
        .unwrap()
        .success());
    let r = run(dir, &["--offline", "--json"]);
    assert_eq!(r["baseline"], "scratch");
    assert!(!dir.join("marker").exists());
    assert!(dir.join("target/borrowmap/scratch/marker").is_file());
}

#[test]
fn exact_version_selectors_keep_their_cargo_spelling_without_an_extra_trial() {
    let dir = Temp::new();
    workspace(&dir.0);
    fs::write(
        dir.0.join("src/main.rs"),
        "fn consume(_:String){} fn main(){let s=String::new();consume(s);println!(\"{s}\");}",
    )
    .unwrap();
    let r = run(&dir.0, &["--offline", "--json", "-p", "sample@0.1.0"]);
    let fix = &r["cases"][0]["fixes"][0];
    assert_eq!(fix["scope"], "sample");
    assert_eq!(fix["number"], 1);
    assert!(r["trace"].as_array().unwrap().iter().all(|t| t["command"]
        .as_str()
        .unwrap()
        .contains("-p sample@0.1.0")
        && t["purpose"] != "Verify workspace dependents"));
}
