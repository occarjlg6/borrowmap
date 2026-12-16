//! Exercise the real cargo subcommand on disposable, dependency-free projects.
use cargo_borrowmap::list;
use serde_json::{json, Value};
use std::collections::BTreeMap;
mod support;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str, src: &str) -> Self {
        let dir = support::temp_dir(name);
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
    // Cargo excludes nested packages from .crate archives. Use a disposable
    // two-member workspace here, including a failure unrelated to the edits.
    let project = Fixture(support::temp_dir("store"));
    let root = project.0.clone();
    for (path, text) in [
        ("Cargo.toml", "[workspace]\nmembers=['app','store']\nresolver='2'\n"),
        ("app/Cargo.toml", "[package]\nname='app'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nstore={path='../store'}\n"),
        ("app/src/lib.rs", "pub mod report;"),
        ("app/src/report.rs", r#"use store::Catalog;

pub fn receive(catalog: &mut Catalog, sku: &str) -> String {
    let label = store::pricing::shelf_label(catalog, sku);
    catalog.restock();
    format!("received {label}")
}"#),
        ("store/Cargo.toml", "[package]\nname='store'\nversion='0.1.0'\nedition='2021'\n"),
        ("store/src/lib.rs", r#"pub mod pricing;
pub struct Catalog(bool);
impl Catalog {
    pub fn restock(&mut self) { self.0 = true; }
}
#[test]
fn existing_failure() { assert_eq!(1999 / 100 * 85, 1699); }"#),
        ("store/src/pricing.rs", r#"use super::Catalog;

pub fn shelf_label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str {
    if catalog.0 { sku.split('-').next().unwrap_or(sku) } else { sku }
}"#),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let report = cli(&root, &["--tests", "--html"]);
    let cases = list(&report["cases"]);
    assert_eq!(cases.len(), 1);
    let lens = &cases[0]["lens"];
    assert_eq!(lens["defined"], "store/src/pricing.rs:3:8");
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
    assert_eq!(report["schema"], 4);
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
    assert!(html.contains("app/src/report.rs:5:5:E0502"));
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
            assert!(f[0]["proof"]
                .as_str()
                .unwrap()
                .contains("tested only after the edit"));
            assert!(!f[0]["proof"].as_str().unwrap().contains("tests ok"));
        }
    }
}

#[test]
fn newly_unused_writes_and_bypassed_helpers_are_inspectable_only() {
    let dir = Fixture::new(
        "unused",
        r#"
pub fn snapshot(){
    let mut count=10;
    let before=&count;
    count=20;
    println!("{before} -> {count}");
}
pub struct Doc { name: String, views: u32 }
impl Doc { fn visit(&mut self){ self.views+=1; } }
pub fn log(d:&mut Doc){
    let name=&d.name;
    d.visit();
    println!("{name} {}",d.views);
}
"#,
    );
    let report = cli(&dir.0, &[]);
    let cases = list(&report["cases"]);
    assert_eq!(cases.len(), 2, "{report}");
    for (kind, lint) in [
        ("EffectOrder", "unused_assignments"),
        ("Field", "dead_code"),
    ] {
        let fix = cases
            .iter()
            .flat_map(|case| list(&case["fixes"]))
            .find(|f| {
                f["kind"] == kind && list(&f["new_warnings"]).iter().any(|w| w["code"] == lint)
            })
            .unwrap_or_else(|| panic!("Missing {lint} in {report}"));
        assert_eq!(fix["check"], "ok");
        assert_eq!(fix["tier"], "blocked", "{fix}");
        assert!(fix["number"].is_null());
        assert!(fix["review_id"].is_string());
        assert!(fix["advisory"].as_str().unwrap().contains(lint));
        assert!(list(&fix["edits"]).is_empty());
        assert!(fix["patch"].as_str().unwrap().contains("@@"));
    }
}

#[test]
fn an_edit_already_vetoed_by_a_warning_does_not_run_the_project_tests() {
    // One diagnostic ensures the compiler verdict is for this patch alone.
    // Batches can have a separate, joint verification requirement.
    let dir = Fixture::new(
        "unused-trial",
        r#"
pub fn snapshot(){
    let mut count=10;
    let before=&count;
    count=20;
    println!("{before} -> {count}");
}
#[test] fn runs_for_eligible_edits(){ snapshot() }
"#,
    );
    let r = cli(&dir.0, &["--verify-tests"]);
    let fixes = list(&r["cases"][0]["fixes"]);
    let warning = fixes.iter().find(|f| f["kind"] == "EffectOrder").unwrap();
    assert!(
        warning["advisory"]
            .as_str()
            .unwrap()
            .contains("unused_assignments"),
        "{warning}"
    );
    assert!(warning["number"].is_null() && warning["tests"].is_null());
    assert!(warning["review_id"].is_string());
    assert!(fixes
        .iter()
        .any(|f| f["number"].is_number() && f["tests"]["passed"] == 1));
    let runs = list(&r["trace"])
        .iter()
        .filter(|t| t["purpose"].as_str().unwrap().starts_with("Test "))
        .count();
    assert_eq!(
        runs,
        fixes.iter().filter(|f| f["number"].is_number()).count()
    );
}

#[test]
fn an_indexed_read_can_keep_the_mutable_accessor_and_avoid_a_collection_copy() {
    let code = r#"
pub struct Rack {
    usage: Vec<u32>,
    quotas: Vec<u32>,
}
impl Rack {
    fn slot(&mut self, n: usize) -> &mut u32 {
        &mut self.usage[n]
    }

    pub fn reconcile(&mut self, rack: usize) {
        let slot = self.slot(rack);
        *slot = self.quotas[rack].min(*slot);
    }
}
#[test]
fn respect_cached_quota() {
    let mut r = Rack { usage: vec![3,4], quotas: vec![8,2] };
    r.reconcile(0);
    r.reconcile(1);
    assert_eq!(r.usage,[3,2]);
    assert_eq!(r.quotas,[8,2]);
}
"#;
    let dir = Fixture::new("one-element", code);
    let r = cli(&dir.0, &["--verify-tests"]);
    let fix = &r["cases"][0]["fixes"][0];
    assert_eq!(fix["kind"], "EarlyRead", "{fix}");
    assert_eq!(fix["tier"], "review");
    assert_eq!(fix["number"], 1);
    assert_eq!(fix["tests"]["passed"], 1);
    let patch = fix["patch"].as_str().unwrap();
    assert!(patch.contains("let item_quotas = self.quotas[rack];"));
    assert!(patch.contains("*slot = item_quotas.min(*slot);"));
    assert!(patch.contains("let slot = self.slot(rack);"));
    assert!(!patch.contains(".clone()"));
    let array = |code: &str| {
        code.replace("quotas: Vec<u32>", "quotas: [u32;2]")
            .replace("quotas: vec![8,2]", "quotas: [8,2]")
    };
    let arrays = Fixture::new("one-array-element", &array(code));
    let r = cli(&arrays.0, &["--verify-tests"]);
    let fix = &r["cases"][0]["fixes"][0];
    assert_eq!(fix["kind"], "EarlyRead", "{fix}");
    assert_eq!(fix["tests"]["passed"], 1);
    assert_eq!(fix["number"], 1);
    for variant in [
        code.replace(
            "&mut self.usage[n]",
            "self.quotas[n] = 9; &mut self.usage[n]",
        ),
        code.replace(
            "self.quotas[rack]",
            "self.quotas[{ println!(\"index\"); rack }]",
        ),
        code.replace("*slot = self.", "println!(\"before\"); *slot = self."),
        code.replace(
            "*slot = self.quotas[rack].min(*slot);",
            "if *slot > 0 { *slot = self.quotas[rack]; }",
        ),
    ] {
        // An array is Copy. Falling back to copying the whole field
        // would compile but observe that field at the wrong time.
        let other = Fixture::new("conditional-effect", &array(&variant));
        let r = cli(&other.0, &[]);
        let case = &r["cases"][0];
        assert!(
            matches!(case["code"].as_str(), Some("E0503" | "E0502")),
            "{case}"
        );
        assert!(
            list(&case["fixes"]).iter().all(
                |f| f["kind"] != "EarlyRead" && f["title"] != "Read the field before borrowing"
            ),
            "{case}"
        );
    }
}

#[test]
fn unused_code_in_other_functions_does_not_veto_a_real_field_fix() {
    let dir = Fixture::new(
        "unrelated",
        r#"
fn spare(){ let mut n=1; println!("{n}"); n=2; }
pub struct Doc { name: String, views: u32 }
impl Doc { fn visit(&mut self){ self.views+=1; } }
pub fn count(d:&mut Doc) { d.visit(); }
pub fn log(d:&mut Doc){
    let name=&d.name;
    d.visit();
    println!("{name} {}",d.views);
}
"#,
    );
    let report = cli(&dir.0, &[]);
    let field = list(&report["cases"][0]["fixes"])
        .iter()
        .find(|f| f["kind"] == "Field")
        .unwrap();
    assert!(field["number"].is_number(), "{field}");
    assert_eq!(field["tier"], "review");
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

#[test]
fn everyday_rewrites_run_at_the_actual_compiler_location() {
    let cases=[
        ("snapshot",r#"fn f(){let mut n=10;let before=&n;n=20;println!("{before} {n}");}"#,"Snapshot","before=n"),
        ("words",r#"fn f(mut words:Vec<String>){let first=&words[0];words.clear();println!("{first}");}"#,"Clone","words[0].clone()"),
        ("maybe",r#"fn f(mut v:Vec<String>){if let Some(x)=v.first(){v.clear();println!("{x}");}}"#,"Clone","first().cloned()"),
        ("call",r#"fn log(s:String){println!("{s}");}
fn f(s:String){log(s);log(s);}"#,"Signature","log(&s);log(&s)"),
        ("vec",r#"fn print(x:Vec<String>){println!("{x:?}");}
fn f(items:Vec<String>){print(items);print(items);}"#,"Signature","&[String]"),
        ("option",r#"fn append(v:Option<&mut String>){if let Some(x)=v{x.push('!');}}
fn f(){let mut x=String::new();let opt=Some(&mut x);append(opt);append(opt);}"#,"Borrow","opt.as_deref_mut()"),
        ("slice","fn f(v:&mut [i32],i:usize){let a=&v[..i];let b=&mut v[i..];b[0]+=a[0];}","Split","v.split_at_mut(i)"),
        ("map","fn f(v:&mut std::collections::HashMap<String,usize>){for key in v.keys(){if key.is_empty(){v.remove(key);}}}","Retain","v.retain(|key, _| !(key.is_empty()))"),
        ("slot",r#"fn f(x:&mut Option<String>)->&str{if let Some(y)=x.as_ref(){return y;}*x=Some("missing".into());x.as_ref().unwrap()}"#,"Initialize","x.get_or_insert_with("),
        ("async","use std::sync::Mutex;fn send(_:impl Send){} async fn work(m:&Mutex<i32>){let mut guard=m.lock().unwrap();*guard+=1; async{}.await;}fn f(){send(work(&Mutex::new(0)));}","Scope","*guard+=1; }"),
        ("owned",r#"fn f(_prefix:&str,id:usize)->&str { let s=format!("badge-{id}"); s.as_str() }"#,"Signature","; s }"),
    ];
    for (name, src, kind, fragment) in cases {
        let dir = Fixture::new(name, src);
        let r = cli(&dir.0, &[]);
        let choice = &r["cases"][0]["fixes"][0];
        assert_eq!(choice["number"], 1, "{name}: {choice}");
        assert_eq!(choice["kind"], kind, "{name}: {choice}");
        assert!(
            choice["patch"].as_str().unwrap().contains(fragment),
            "{name}: {choice}"
        );
        let edits = list(&choice["edits"]);
        assert!(edits
            .windows(2)
            .all(|p| p[0]["start"].as_u64() <= p[1]["start"].as_u64()));
    }
}

#[test]
fn thread_scope_preserves_question_marks_newlines_and_shared_patch_identity() {
    let src = r#"use std::thread;
fn f() {
    let v = vec![1, 2, 3];
    let a = thread::spawn(|| println!("sum? {}", v.iter().sum::<i32>()));
    let b = thread::spawn(|| println!("len = {}", v.len()));
    a.join().unwrap();
    b.join().unwrap();
}
"#
    .replace('\n', "\r\n");
    let dir = Fixture::new("thread", &src);
    let r = cli(&dir.0, &[]);
    let scoped = list(&r["cases"])
        .iter()
        .flat_map(|c| list(&c["fixes"]))
        .filter(|f| f["kind"] == "ThreadScope")
        .collect::<Vec<_>>();
    assert_eq!(scoped.len(), 2, "{r}");
    assert!(scoped[0]["number"].is_number() && scoped[0]["number"] == scoped[1]["number"]);
    assert_eq!(list(&scoped[0]["addresses"]).len(), 2);
    let new = scoped[0]["edits"][0]["replacement"].as_str().unwrap();
    assert!(
        new.contains("thread::scope(|scope| {\r\n        let a = scope.spawn"),
        "{new}"
    );
    assert!(!new.replace("\r\n", "").contains('\n'));
    assert_eq!(
        list(&r["trace"])
            .iter()
            .filter(|t| t["purpose"] == "Join the threads within the borrow's scope")
            .count(),
        1
    );
}

#[test]
fn guard_used_after_await_and_comments_block_structural_changes() {
    let dir = Fixture::new(
        "guard",
        r#"use std::sync::Mutex;
fn send(_:impl Send){} async fn work(m:&Mutex<i32>){let mut guard=m.lock().unwrap();async{}.await;*guard+=1;}
fn f(){send(work(&Mutex::new(0)));}"#,
    );
    let r = cli(&dir.0, &[]);
    assert!(!list(&r["cases"][0]["fixes"])
        .iter()
        .any(|f| f["kind"] == "Scope"));
    assert!(r["cases"][0]["guidance"]
        .as_str()
        .unwrap()
        .contains("reacquire"));
}

#[test]
fn honors_declared_msrv_and_source_preambles() {
    let dir = Fixture::new(
        "msrv",
        "fn f(x:&mut [u32],i:usize,j:usize){let a=&mut x[i];let b=&mut x[j];*b+=*a;}",
    );
    let manifest = dir.0.join("Cargo.toml");
    let mut toml = fs::read_to_string(&manifest).unwrap();
    toml.push_str("\nrust-version='1.82'\n");
    fs::write(manifest, toml).unwrap();
    let r = cli(&dir.0, &[]);
    let fix = &r["cases"][0]["fixes"][0];
    assert!(
        fix["patch"].as_str().unwrap().contains("split_at_mut"),
        "{fix}"
    );
    assert!(fix["number"].is_number());
    for prefix in ["\u{feff}", "#!/usr/bin/env rust-script\n"] {
        let path = dir.0.join("src/lib.rs");
        let body = r#"fn f(mut v:Vec<String>){let x=&v[0];v.clear();println!("{x}");}"#;
        fs::write(&path, format!("{prefix}{body}")).unwrap();
        let r = cli(&dir.0, &[]);
        let first = &r["cases"][0]["fixes"][0];
        assert_eq!(first["number"], 1);
        assert!(Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .args(["apply", "1"])
            .current_dir(&dir.0)
            .output()
            .unwrap()
            .status
            .success());
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            format!("{prefix}{}", body.replace("&v[0]", "v[0].clone()"))
        );
    }
}

#[test]
fn shared_probe_translates_definitions_and_skips_unambiguous_helpers() {
    let dir = Fixture::new(
        "batch-probes",
        r#"
fn same(x:&str)->&str{x}
fn a(x:&mut String){let v=same(x);x.clear();println!("{v}");}
fn b(x:&mut String){let v=other::read(x);x.clear();println!("{v}");}
fn c(x:&mut String){let v=other::read(x);x.clear();println!("{v}");}
mod other { pub fn read(x:&str)->&str{x} }
"#,
    );
    let r = cli(&dir.0, &[]);
    let cases = list(&r["cases"]);
    assert_eq!(cases[0]["lens"]["basis"], "local signature");
    assert_eq!(cases[1]["lens"]["basis"], "compiler");
    assert_eq!(cases[1]["lens"]["defined"], "src/lib.rs:6:20");
    assert_eq!(cases[1]["lens"]["defined"], cases[2]["lens"]["defined"]);
    assert_eq!(
        list(&r["trace"])
            .iter()
            .filter(|t| t["purpose"] == "Identify callee and result lifetime")
            .count(),
        1
    );
}

#[test]
fn generic_methods_and_inline_statements_get_a_written_signature() {
    let dir = Fixture::new(
        "generic-method",
        r#"
struct Store<T>{value:T}
impl<T> Store<T>{fn view(&self)->&T{&self.value}}
fn f(s:&mut Store<String>){let t=s.view(); s.value.clear(); println!("{t}");}
"#,
    );
    let r = cli(&dir.0, &[]);
    let case = &r["cases"][0];
    assert_eq!(case["lens"]["result_borrows_from"], json!(["self"]));
    assert_eq!(case["lens"]["basis"], "local signature");
    assert!(list(&case["fixes"])
        .iter()
        .any(|f| f["kind"] == "EffectOrder" && f["check"] == "ok"));
}

#[test]
fn no_fix_guidance_names_the_collection_in_the_actual_loop() {
    let dir = Fixture::new(
        "loop_advice",
        r#"
        fn extend(scores: &mut Vec<i32>) {
            for score in scores.iter() {
                if *score == 2 { scores.push(4); }
            }
        }
    "#,
    );
    let r = cli(&dir.0, &[]);
    let hint = r["cases"][0]["guidance"].as_str().unwrap();
    assert!(
        hint.contains("`scores`") && hint.contains("`push`"),
        "{hint}"
    );
}

#[test]
fn compiler_sites_constrain_reference_and_callback_changes() {
    for (name, body, kind, fragment) in [
        ("fallback",r#"fn label(n:u32, cached:&Option<String>)->usize {
 let value=cached.as_ref().unwrap_or(&format!("row {n}"));
 value.len()
}"#,"Temporary","let fallback = format!("),
        ("branch", "fn choose(value:&mut i32, flip:bool)->&mut i32 {let n=&mut *value; if flip { *n=-*n; n } else { value } }","Reuse","else { n }"),
        ("callback",r#"struct Counter(u32); impl Counter {
 fn edit(&mut self, f:impl FnOnce(&mut Self)){ f(self); }
 fn run(&mut self){ self.edit(|c| println!("self.0={}", self.0)); }
}"#,"Reuse",r#"println!("self.0={}", c.0)"#),
        ("macro",r#"macro_rules! capacity { ($x:expr)=> { $x.limit.max(2) }; }
struct Buf { limit:usize }
impl Buf {
 fn grow(&mut self, n:usize){self.limit=n;}
 fn run(&mut self){let buf=&mut *self; buf.grow(capacity!(self));}
}"#,"Reuse","capacity!(buf)"),
        ("lookup",r#"fn find(values:&mut [Option<u16>])->&mut Option<u16> {
  for (pos, item) in values.iter_mut().enumerate() {
    let Some(n) = item else {return item};
    assert!(*n!=0);
  }
  &mut values[0]
}"#,"Lookup","return &mut values[pos]"),
        ("box",r#"struct Rule(Box<dyn Fn(&str)->bool>);
fn rule(suffix:&str)->Rule{Rule(Box::new(move |s| s.ends_with(suffix)))}"#,"Owned","suffix.as_str()"),
        ("visitor",r#"fn each(ids:&[u16], mut read:impl FnMut(&u16)) {for id in ids {read(id);}}
fn collect(ids:&[u16])->Vec<&u16>{let mut out=vec![]; each(ids,|id|out.push(id));out}"#,
            "Signature","FnMut(&'items u16)"),
    ] {
        let dir = Fixture::new(name,body);
        let r = cli(&dir.0,&[]);
        let c=&r["cases"][0];
        let fix=&c["fixes"][0];
        assert_eq!(fix["kind"],kind,"{name} {c}");
        assert_eq!(fix["number"],1,"{name} {c}");
        assert!(fix["patch"].as_str().unwrap().contains(fragment),"{name} {fix}");
        if matches!(kind,"Temporary"|"Reuse"|"Lookup"){
            assert_eq!(fix["tier"],"review");
        }
        if name=="macro" || name=="fallback"{
            let pins = list(&c["pins"]);
            let primary = pins.iter().find(|p|p["primary"]==true).unwrap();
            let caller = pins.iter().find(|p|p["macro_call"]==true).unwrap();
            assert_eq!(caller["file"],"src/lib.rs");
            assert_ne!(primary["byte_start"],caller["byte_start"]);
            assert!(c["id"].as_str().unwrap().starts_with(primary["file"].as_str().unwrap()));
        }
    }
}

#[test]
fn keep_the_read_in_place_and_limit_evaluation_order_changes() {
    let dir = Fixture::new(
        "order_oracles",
        r#"
trait State { fn old(&mut self)->&u16; fn advance(&mut self); }
fn snapshot(state:&mut dyn State)->u16 {
    let old = state.old();
    state.advance();
    *old
}
fn tail(storage:&mut Vec<i16>) { storage[storage.len()-1] = -1; }
fn option(row:&mut Option<Vec<u8>>)->usize {
    if let Some(bytes)=row {row.take(); bytes.len()} else {0}
}
fn boxed()->String {
    let v:Box<dyn std::fmt::Display + '_> = {let n=String::from("cache"); Box::new(&n)};
    v.to_string()
}
fn nested(x:&mut Vec<u8>)->Option<u8>{x.get({x.push(0);1}).copied()}
fn lazy(x:&mut Vec<u8>,p:bool)->bool {p && x.get({x.push(0);1}).is_some()}
"#,
    );
    let r = cli(&dir.0, &["--", "--keep-going"]);
    for (name, kind, text) in [
        ("snapshot", "Snapshot", "let old = *state.old();"),
        ("tail", "Snapshot", "let index = storage.len()-1;"),
        ("option", "Take", "Some(bytes)=row.take()"),
        ("boxed", "MoveValue", "Box::new(n)"),
        ("nested", "Argument", "let argument = {x.push(0);1};"),
    ] {
        let c = list(&r["cases"])
            .iter()
            .find(|c| c["function"] == name)
            .unwrap();
        let top = &c["fixes"][0];
        assert_eq!(top["check"], "ok", "{name} {c}");
        assert_eq!(top["kind"], kind);
        assert!(
            top["patch"].as_str().unwrap().contains(text),
            "{name} {top}"
        );
    }
    let lazy = list(&r["cases"])
        .iter()
        .find(|c| c["function"] == "lazy")
        .unwrap();
    assert!(list(&lazy["fixes"]).iter().all(|f| f["kind"] != "Argument"));
}

#[test]
fn computing_inputs_early_always_requires_review() {
    let source = r#"
struct Registry<'a> { versions: &'a (String, u8) }
fn record(_: &mut Registry, _: &str) {}
fn save(r: &mut Registry) { record(&mut *r, &r.versions.0); }

fn sum(v: &mut Vec<std::num::Wrapping<u32>>, i: usize, j: usize) {
    let operand = 3;
    v[i] += v[j];
    assert_eq!(operand, 3);
}
fn job(f: impl FnOnce() -> usize + 'static) -> Box<dyn FnOnce() -> usize> { Box::new(f) }
fn later(items: &[usize]) -> Box<dyn FnOnce() -> usize> {
    job(move || items[0])
}
fn next(i: usize) -> usize { i + 1 }
fn skip(v: &mut Vec<std::num::Wrapping<u32>>, i: usize) {
    v[next(i)] += v[next(i+1)];
}
"#;
    let project = Fixture::new("earlier", source);
    let r = cli(&project.0, &[]);
    let cases = list(&r["cases"]);
    for (name, needed) in [
        ("save", "let field = &r.versions.0;"),
        ("sum", "let local_value = v[j];"),
        ("later", "let element = items[0];"),
    ] {
        let c = cases.iter().find(|c| c["function"] == name).unwrap();
        let choice = list(&c["fixes"])
            .iter()
            .find(|f| f["number"].is_number() && f["patch"].as_str().unwrap().contains(needed))
            .unwrap_or_else(|| panic!("missing {needed} in {}", c["fixes"]));
        assert_eq!(choice["tier"], "review");
        assert!(!list(&choice["risks"]).is_empty());
    }
    let effectful = cases.iter().find(|c| c["function"] == "skip").unwrap();
    assert!(list(&effectful["fixes"])
        .iter()
        .all(|f| f["kind"] != "EarlyRead"));
}

#[test]
fn inferred_lifetime_in_a_public_signature_remains_a_review_decision() {
    let dir = Fixture::new(
        "named-lifetime",
        "pub fn pick(x:&str, y:&str)->&str { if x.len() > y.len() { x } else { y } }",
    );
    let report = cli(&dir.0, &[]);
    let lifetime = list(&report["cases"][0]["fixes"])
        .iter()
        .find(|f| f["kind"] == "Signature" && f["origin"] == "rustc")
        .expect("recognized matching lifetime edits");
    assert_eq!(lifetime["tier"], "review");
    assert_eq!(lifetime["class"], 2);
    assert_eq!(lifetime["check"], "ok");
    assert_eq!(lifetime["dimensions"]["api"], "Public API · workspace only");
}

#[test]
fn compiler_evidence_for_one_conditional_call_does_not_activate_a_disabled_sibling() {
    let dir = Fixture::new(
        "gated-call",
        r#"
fn inspect(s:String) { println!("{s}"); }
fn broken(s:String) {
    #[cfg(any())]
    inspect(s);
    #[cfg(all())]
    inspect(s);
    println!("{s}");
}
"#,
    );
    let report = cli(&dir.0, &[]);
    let fixes = list(&report["cases"][0]["fixes"]);
    assert!(fixes
        .iter()
        .any(|f| f["kind"] == "Clone" && f["number"].is_number()));
    let helper = fixes.iter().find(|f| f["kind"] == "Signature").unwrap();
    assert_eq!(helper["check"], "unverified");
    assert!(helper["number"].is_null());
}

#[test]
fn explicit_outlives_bounds_are_checked_separately_and_can_be_necessary() {
    for (n, sig, body, valid) in [
        (
            "where-last",
            "fn pick<'a,'b,T>(_:&'b [T], v:&'a str)->&'a str where T: Copy, 'b:'a",
            "v",
            true,
        ),
        (
            "where-first",
            "fn pick<'a,'b,T>(_:&'b [T], v:&'a str)->&'a str where 'b:'a, T: Copy",
            "v",
            true,
        ),
        (
            "inline",
            "fn pick<'a,'b:'a,T>(_:&'b [T], v:&'a str)->&'a str",
            "v",
            true,
        ),
        (
            "required",
            "fn pick<'a,'b>(s:&'b [u8], v:&'a str)->&'a str where 'b:'a",
            "std::str::from_utf8(s).unwrap_or(v)",
            false,
        ),
    ] {
        let dir = Fixture::new(n, &format!("{sig} {{ {body} }}\nfn run(xs:&mut Vec<u8>){{let r=pick(xs,\"ok\");xs.push(1);println!(\"{{r}}\");}}"));
        let report = cli(&dir.0, &[]);
        let case = &report["cases"][0];
        let fix = list(&case["fixes"])
            .iter()
            .find(|f| f["kind"] == "Signature")
            .unwrap_or_else(|| panic!("missing bound check for {n}"));
        assert_eq!(fix["check"] == "ok", valid, "{n}");
        assert_eq!(fix["number"].is_number(), valid);
        assert_eq!(case["lens"]["basis"], "declared lifetime bound");
        if !valid {
            assert!(list(&case["fixes"])
                .iter()
                .any(|f| f["kind"] == "Owned" && f["number"] == 1));
        }
    }
}

#[test]
fn explicit_release_never_becomes_a_borrow_or_clone() {
    let dir = Fixture::new(
        "release",
        r#"
#![allow(dropping_references, forgetting_references)]
use std::mem::drop as release;
use std::sync::Mutex;
pub fn guard(m: &Mutex<i32>) -> i32 {
    let g = m.lock().unwrap();
    drop(g);
    let g2 = m.lock().unwrap();
    *g + *g2
}
pub fn forget(s: String) { std::mem::forget(s); println!("{s}"); }
pub fn aliased(s: String) { release(s); println!("{s}"); }
"#,
    );
    let r = cli(&dir.0, &["--verify-tests"]);
    assert_eq!(list(&r["cases"]).len(), 3);
    for case in list(&r["cases"]) {
        if case["function"] == "guard" {
            let fixes = list(&case["fixes"]);
            assert_eq!(fixes.len(), 1, "{case}");
            assert_eq!(fixes[0]["kind"], "Measure");
            assert!(fixes[0]["patch"]
                .as_str()
                .unwrap()
                .contains("let g_value = *g;"));
            continue;
        }
        assert!(case["guidance"].as_str().unwrap().contains("explicit drop"));
        assert!(
            !list(&case["fixes"]).iter().any(|f| f["number"].is_number()),
            "{case}"
        );
    }
    assert!(list(&r["trace"])
        .iter()
        .filter(|t| t["command"].as_str().unwrap().starts_with("cargo test "))
        .all(|t| t["purpose"]
            .as_str()
            .unwrap()
            .contains("Read *g before the move")));
}

#[test]
fn indirect_consumers_must_still_release_locks_even_without_lints_or_tests() {
    // The test is an independent behavioral control. First check the
    // ordinary (no tests) recommendations, then actually exercise each one.
    for (setup, consume) in [
        ("", "::core::mem::r#drop(g)"),
        ("let finish = std::mem::drop;", "finish(g)"),
        ("", "api::close(g)"),
        ("", "release(Some(g))"),
    ] {
        let code = format!(
            r#"#![allow(warnings)]
use std::sync::Mutex;
mod api;
fn release<T>(_: T) {{}}
pub fn prior(m: &Mutex<usize>) -> usize {{
    let g = m.lock().unwrap();
    {setup}
    {consume};
    *m.try_lock().expect("lock still held") += 1;
    *g
}}
#[test] fn releases() {{
    let m = Mutex::new(8);
    assert_eq!(prior(&m), 8);
    assert_eq!(*m.lock().unwrap(), 9);
}}
"#
        );
        let dir = Fixture::new("consume-guard", &code);
        fs::write(dir.0.join("src/api.rs"), "pub use std::mem::drop as close;").unwrap();
        let report = cli(&dir.0, &[]);
        let case = &report["cases"][0];
        let choices = list(&case["fixes"])
            .iter()
            .filter(|f| f["number"].is_number())
            .collect::<Vec<_>>();
        assert_eq!(choices.len(), 1, "{consume} {case}");
        assert_eq!(choices[0]["kind"], "Measure");
        let run = |cmd: &str, args: &[&str]| {
            let result = Command::new(cmd)
                .current_dir(&dir.0)
                .args(args)
                .output()
                .unwrap();
            assert!(result.status.success(), "{consume} {result:?}");
        };
        run(
            env!("CARGO_BIN_EXE_cargo-borrowmap"),
            &[
                "apply",
                "1",
                "--report",
                report["report_id"].as_str().unwrap(),
            ],
        );
        let applied = fs::read_to_string(dir.0.join("src/lib.rs")).unwrap();
        assert!(
            applied.contains(&format!("let g_value = *g;\n    {consume};")),
            "{applied}"
        );
        run("cargo", &["test", "--offline"]);
    }
}

#[test]
fn consuming_a_dynamic_borrow_must_still_let_the_next_borrow_succeed() {
    for method in ["borrow", "borrow_mut"] {
        let dir = Fixture::new(
            "consume-ref",
            &format!(
                r#"
use std::cell::RefCell;
fn release<T>(_: T) {{}}
pub fn prior(m: &RefCell<i32>) -> i32 {{
    let g = m.{method}();
    release(g);
    *m.try_borrow_mut().expect("borrow still active") += 1;
    *g
}}
#[test] fn releases() {{
    let m = RefCell::new(8);
    assert_eq!(prior(&m), 8);
    assert_eq!(*m.borrow(), 9);
}}
"#
            ),
        );
        let report = cli(&dir.0, &["--verify-tests"]);
        let fixes = list(&report["cases"][0]["fixes"]);
        assert_eq!(fixes.len(), 1, "{report}");
        assert_eq!(fixes[0]["kind"], "Measure");
        assert_eq!(fixes[0]["number"], 1);
        assert_eq!(fixes[0]["tests"]["passed"], 1);
    }
}

#[test]
fn an_unknown_observation_on_a_guard_needs_manual_review() {
    let dir = Fixture::new(
        "unhandled-guard",
        r#"
use std::sync::RwLock;
fn consume<T>(_: T) {}
pub fn first(m: &RwLock<Vec<String>>) -> Option<String> {
    let g = m.read().unwrap();
    consume(g);
    g.first().cloned()
}
"#,
    );
    let r = cli(&dir.0, &[]);
    let case = &r["cases"][0];
    assert!(
        list(&case["fixes"]).iter().all(|f| f["number"].is_null()),
        "{case}"
    );
    assert!(
        case["guidance"].as_str().unwrap().contains("guard"),
        "{case}"
    );
}

#[test]
fn hidden_release_lint_blocks_the_edit_before_tests() {
    // A re-export in a second file is invisible to the local syntax guard.
    let dir = Fixture::new(
        "release-warning",
        r#"
mod api;
pub fn foo(s: String) { api::relinquish(s); println!("{s}"); }
"#,
    );
    fs::write(
        dir.0.join("src/api.rs"),
        "pub use std::mem::drop as relinquish;",
    )
    .unwrap();
    let r = cli(&dir.0, &["--verify-tests"]);
    let borrow = list(&r["cases"][0]["fixes"])
        .iter()
        .find(|f| f["kind"] == "Borrow")
        .unwrap();
    assert_eq!(
        borrow["new_warnings"][0]["code"], "dropping_references",
        "{borrow}"
    );
    assert!(borrow["number"].is_null() && borrow["tests"].is_null());
}

#[test]
fn reborrow_mutable_reference_in_an_ordinary_binding() {
    let dir = Fixture::new(
        "mutable-binding",
        r#"
pub fn append(r: &mut Vec<i32>) {
    let moved = r;
    moved.push(1);
    r.push(2);
}
#[test]
fn both_pushes(){ let mut xs=vec![]; append(&mut xs); assert_eq!(xs,[1,2]); }
"#,
    );
    let r = cli(&dir.0, &["--verify-tests"]);
    let fix = &r["cases"][0]["fixes"][0];
    assert_eq!(fix["number"], 1, "{fix}");
    assert!(fix["patch"].as_str().unwrap().contains("= &mut *r;"));
    assert_eq!(fix["tests"]["passed"], 1);
}

#[test]
fn scalar_read_does_not_guess_at_application_methods_or_shadowed_bindings() {
    for source in [
        "struct Counter; impl Counter {fn len(&self)->usize {panic!()}} fn save(_: Counter){} fn run(c:Counter)->usize { save(c); c.len() }",
        "fn save(_:String){} fn run(s:String)->usize { save(s); let n=s.len(); let s=String::new(); n+s.len() }",
        "fn save(_:String){} fn run(s:String)->usize { save(s); let f=|| s.len(); f() }",
        "fn save(_:String){} fn run(mut s:String)->usize { save({s.push('!'); s}); s.len() }"
    ] {
        let dir = Fixture::new("measure-boundary",source);
        let r = cli(&dir.0,&[]);
        assert_eq!(r["cases"][0]["code"],"E0382");
        assert!(!list(&r["cases"][0]["fixes"]).iter().any(|f| f["kind"]=="Measure"),"{source}");
    }
}

#[test]
fn parameter_note_resolves_methods_modules_and_renamed_calls_without_name_matching() {
    for (name, src) in [
        (
            "other-file",
            r#"mod log;
        use log::log_name as record;
        fn secondary(){record("Other".to_string());}
        fn f(s:String){log::log_name(s);println!("{s}");}
        mod other{pub fn log_name(s:String){println!("{s}");}}
        fn unrelated(s:String){other::log_name(s);}"#,
        ),
        (
            "inline",
            r#"mod log{pub fn log_name(s:String){println!("{s}");}}
        fn f(s:String){log::log_name(s);println!("{s}");}"#,
        ),
        (
            "method",
            r#"struct Log;impl Log{fn log_name(&self,s:String){println!("{s}");}}
        fn f(s:String){Log.log_name(s);println!("{s}");}"#,
        ),
        (
            "public",
            r#"pub fn log_name(s:String){println!("{s}");}
        fn f(s:String){log_name(s);println!("{s}");}"#,
        ),
    ] {
        let d = Fixture::new(name, src);
        if name == "other-file" {
            fs::write(
                d.0.join("src/log.rs"),
                r#"pub fn log_name(s:String){println!("{s}");}"#,
            )
            .unwrap();
        }
        let r = cli(&d.0, &[]);
        let f = list(&r["cases"][0]["fixes"])
            .iter()
            .find(|f| f["kind"] == "Signature")
            .unwrap_or_else(|| panic!("{name}: {r}"));
        assert!(f["number"].is_number(), "{name}: {f}");
        let patch = f["patch"].as_str().unwrap();
        assert!(patch.contains("log_name(&s)"), "{name}: {patch}");
        assert!(!patch.contains("other::log_name(&s)"));
        if name == "other-file" {
            assert!(patch.contains("record(\"Other\")"));
            assert_eq!(f["modified_files"], json!(["src/lib.rs", "src/log.rs"]));
        }
        if name == "public" {
            assert_eq!(f["tier"], "review");
        }
    }
}

#[test]
fn explicitly_generated_sources_are_flagged_for_review() {
    let code = "pub fn size(s:String) -> usize {let _work=s; s.len()}";
    let project = Fixture::new(
        "source header",
        &format!("// @generated by an external schema tool\n{code}"),
    );
    let r = cli(&project.0, &[]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["tier"], "review", "{f}");
    assert!(f["risks"].to_string().contains("generator"), "{f}");
    assert!(f["cost"].as_str().unwrap().contains("generated file"));
    fs::write(project.0.join("src/lib.rs"), code).unwrap();
    let r = cli(&project.0, &[]);
    let f = &r["cases"][0]["fixes"][0];
    assert_eq!(f["tier"], "local", "{f}");
    assert!(!f["risks"].to_string().contains("generator"));
}
