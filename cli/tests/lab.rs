//! Exercise the real cargo subcommand on disposable, dependency-free projects.
use cargo_borrowmap::list;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str, src: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "borrowmap-lab-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\n[package]\nname=\"example\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
        )
        .unwrap();
        fs::write(dir.join("src/lib.rs"), src).unwrap();
        Self(dir)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fingerprints(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == "target" {
            continue;
        }
        if path.is_file() {
            files.insert(path.clone(), fs::read(path).unwrap());
        } else {
            files.extend(fingerprints(&path));
        }
    }
    files
}

fn cli(root: &Path, args: &[&str]) -> Value {
    let snapshot = fingerprints(root);
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
        .args(["--json", "--offline"])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(snapshot, fingerprints(root), "Non-target files changed");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    for trace in list(&report["trace"]) {
        assert!(trace["command"].is_string() && trace["ms"].is_number());
    }
    report
}

#[test]
fn two_crates_signature_three_trials_and_real_test_ledger() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/store-workspace");
    let report = cli(&root, &["--tests"]);
    let cases = list(&report["cases"]);
    assert_eq!(cases.len(), 1);
    let lens = &cases[0]["lens"];
    assert_eq!(lens["defined"], "store/src/pricing.rs:10:8");
    assert_eq!(lens["result_borrows_from"], json!(["catalog", "sku"]));
    assert_eq!(lens["experiment"], "accepted");
    assert!(lens["type"].as_str().unwrap().starts_with("for<"));
    let fixes = list(&cases[0]["fixes"]);
    assert_eq!(fixes.len(), 3);
    for fix in fixes {
        assert_eq!(fix["check"], "ok");
        assert_eq!(fix["tests"]["new_failures"], 0);
        assert_eq!(fix["tests"]["incomplete"], false);
        assert_eq!(list(&fix["tests"]["before_failures"]).len(), 1);
        assert_eq!(
            fix["tests"]["before_failures"],
            fix["tests"]["after_failures"]
        );
    }
    assert_eq!(report["schema"], 3);
    assert_eq!(list(&report["tests"]["failures"]).len(), 1);
    assert_eq!(
        fixes
            .iter()
            .map(|f| f["class"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [4, 2, 1]
    );
    assert!(fixes[1]["cost"].as_str().unwrap().contains("API of store"));
    assert!(fixes[2]["cost"].as_str().unwrap().contains("effects"));
    assert!(fixes[0]["cost"].as_str().unwrap().contains("owned"));
    assert!(fixes.iter().all(|f| f["edits"][0]["original"].is_null()
        && f["edits"][0]["hash"].as_str().unwrap().len() == 64));
    let html = fs::read_to_string(root.join("target/borrowmap/index.html")).unwrap();
    assert!(html.contains("app/src/report.rs:6:5:E0502"));
    assert!(html.contains("default-src 'none'"));
    assert!(!html.contains("<!--REPORT-->"));
    let store = cli(&root, &["-p", "store"]);
    assert_eq!(store["ok"], true);
    assert!(list(&store["cases"]).is_empty());
}

#[test]
fn rustc_signatures_from_calls() {
    let f = Fixture::new(
        "signatures",
        r#"
pub fn borrow<'a>(v:&'a str, other:&str)->&'a str {v}
pub fn view(v:&str)->&str {v}
pub fn generic<T>(x:&T)->&T {x}
pub fn tail<'a>(x:&str,y:&'a str)->&'a str {y}
pub fn choose<'a>(x:&'a str,y:&'a str)->&'a str {if x.is_empty(){y}else{x}}
pub fn maybe(s:&str)->Option<&str> {Some(s)}
pub struct Catalog{ pub name:String }
impl Catalog {
    pub fn find(&self,key:&str)->Option<&str> {Some(&self.name)}
}
pub fn a(value:&mut String){let r=borrow(value,""); value.clear(); println!("{r}");}
pub fn b(value:&mut String){let r=view(value); value.clear(); println!("{r}");}
pub fn c(value:&mut String){let r=generic(&*value); value.clear(); println!("{r}");}
pub fn d(value:&mut String){let r=tail("",value); value.clear(); println!("{r}");}
pub fn e(value:&mut String){let r=choose(value,""); value.clear(); println!("{r}");}
pub fn f(value:&mut String){let r=maybe(value); value.clear(); println!("{r:?}");}
pub fn g(value:&mut Catalog){let r=value.find("A"); value.name.clear(); println!("{r:?}");}
pub fn h(value:&mut String){let r=str::trim(value); value.clear(); println!("{r}");}
pub fn i(value:&mut String){let r=String::as_str(value); value.clear(); println!("{r}");}
"#,
    );
    let r = cli(&f.0, &[]);
    let cases = list(&r["cases"]);
    for (callee, expected) in [
        ("borrow", vec!["v"]),
        ("view", vec!["v"]),
        ("generic", vec!["x"]),
        ("tail", vec!["y"]),
        ("choose", vec!["x", "y"]),
        ("maybe", vec!["s"]),
        ("find", vec!["self"]),
        ("str::trim", vec!["argument 1"]),
        ("String::as_str", vec!["argument 1"]),
    ] {
        let c = cases
            .iter()
            .find(|c| c["lens"]["callee"] == callee)
            .unwrap_or_else(|| {
                panic!(
                    "no signature for {callee}: {:?}",
                    cases
                        .iter()
                        .map(|c| (&c["id"], &c["lens"]))
                        .collect::<Vec<_>>()
                )
            });
        assert_eq!(c["lens"]["result_borrows_from"], json!(expected));
    }
}

#[test]
fn weaker_requirements_are_compiler_experiments() {
    let samples = [
        (
            "shared",
            "pub struct X {name:String} impl X { fn read(&mut self)->usize { self.name.len() } }
          pub fn demo(c:&mut X){let v=&c.name; c.read(); println!(\"{v}\");}",
            "Try a shared receiver",
        ),
        (
            "static",
            "pub fn log(v:&'static str) {println!(\"{v}\");}
          pub fn demo(){let text=String::new(); log(&text);}",
            "Try a shorter input lifetime",
        ),
        (
            "bound",
            "pub fn log<T:'static>(v:T) {}
          pub fn demo(){let text=String::new(); log(&text);}",
            "Try a shorter input lifetime",
        ),
        (
            "field",
            "pub struct X {name:String,n:u32} impl X { fn bump(&mut self){self.n+=1;} }
          pub fn demo(c:&mut X){let v=&c.name; c.bump(); println!(\"{v}\");}",
            "Update only the field",
        ),
    ];
    for (key, src, title) in samples {
        let f = Fixture::new(key, src);
        let r = cli(&f.0, &[]);
        assert!(
            list(&r["cases"][0]["fixes"])
                .iter()
                .any(|fix| fix["title"] == title && fix["check"] == "ok"),
            "{key}: {r}"
        );
    }
}

#[test]
fn snapshot_before_mutation_beats_reordering_even_with_optional_tests() {
    let dir = Fixture::new(
        "order",
        r#"
struct Logger(String);
impl Logger { fn tag(&self)->&str{&self.0} fn record(&mut self){ self.0.push('!'); } }
fn flow(log:&mut Logger)->String {
    let before=log.tag();
    log.record();
    format!("started-as:{before}")
}
#[test]
fn tag(){assert_eq!(flow(&mut Logger("v0".to_string())),"started-as:v0");}
"#,
    );
    for args in [vec![], vec!["--verify-tests"]] {
        let r = cli(&dir.0, &args);
        let f = list(&r["cases"][0]["fixes"]);
        assert_eq!(f[0]["kind"], "Owned");
        assert_eq!(f[0]["tier"], "local");
        assert_eq!(f[0]["number"], 1);
        let swap = f.iter().find(|f| f["kind"] == "EffectOrder").unwrap();
        if args.is_empty() {
            assert_eq!(swap["tier"], "review");
        } else {
            assert_eq!(swap["tier"], "blocked");
            assert!(swap["number"].is_null());
            assert_eq!(swap["tests"]["new_failures"], 1);
            assert!(f[0]["proof"].as_str().unwrap().contains("tests ok"));
        }
    }
}

#[test]
fn scope_is_not_field_access_and_binary_or_private_signatures_are_internal() {
    let dir = Fixture::new(
        "visibility",
        r#"
mod local {
    pub fn log(s:&'static str) {println!("{s}");}
    pub fn run(){let s=String::new();log(&s);}
}
"#,
    );
    for binary in [false, true] {
        if binary {
            fs::rename(dir.0.join("src/lib.rs"), dir.0.join("src/main.rs")).unwrap();
            fs::write(
                dir.0.join("src/main.rs"),
                r#"pub fn log(s:&'static str) {println!("{s}");}
                fn main(){let s=String::new();log(&s);}"#,
            )
            .unwrap();
        }
        let r = cli(&dir.0, &[]);
        let fix = list(&r["cases"][0]["fixes"])
            .iter()
            .find(|f| f["kind"] == "Signature")
            .unwrap();
        assert_eq!(fix["cost"], "signature change");
    }
    fs::write(
        dir.0.join("src/main.rs"),
        r#"use std::sync::Mutex;
    fn main(){
        let m=Mutex::new(vec![1]);
        let mut g=m.lock().unwrap();
        g.push(2);
        let out=m.into_inner().unwrap();
        println!("{out:?}");
    }"#,
    )
    .unwrap();
    let r = cli(&dir.0, &[]);
    let fix = list(&r["cases"][0]["fixes"])
        .iter()
        .find(|f| f["kind"] == "Scope")
        .unwrap();
    assert_eq!(fix["class"], 1);
    assert_eq!(fix["cost"], "scope change · earlier drop");
}
