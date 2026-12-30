use cargo_borrowmap::{apply, workspace};
use serde_json::{json, Value};
mod support;
use std::fs;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        let dir = support::temp_dir("apply");
        let temp = Temp(dir.canonicalize().unwrap());
        temp.put("src/a.rs", "/* ν */ abc\r\n");
        temp.put("src/b.rs", "first\nsecond\n");
        temp
    }
    fn put(&self, file: &str, data: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
    fn invoke(&self, args: &[&str]) -> std::process::Output {
        std::process::Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .current_dir(&self.0)
            .env("CARGO_NET_OFFLINE", "true")
            .arg("borrowmap")
            .args(args)
            .output()
            .unwrap()
    }
    fn edit(&self, file: &str, from: &str, to: &str) -> Value {
        let src = self.read(file);
        let start = src.find(from).unwrap();
        json!({"file":file, "hash":apply::hash(src.as_bytes()), "before":from,
             "replacement":to, "start":start,"end":start+from.len()})
    }
    fn report(&self, mut fixes: Value) {
        self.put("Cargo.toml", "[package]\nname='test'\nversion='0.1.0'\n");
        let mut inputs =
            json!({"Cargo.toml":apply::hash(self.read("Cargo.toml").as_bytes()),"Cargo.lock":null});
        for fix in fixes.as_array_mut().unwrap() {
            fix["tier"] = json!("local");
            cargo_borrowmap::actions::annotate(fix, false);
            for edit in fix["edits"].as_array().unwrap() {
                inputs[edit["file"].as_str().unwrap()] = edit["hash"].clone();
            }
        }
        self.seal(&json!({
            "schema": 4, "version": 4, "workspace": self.0,
            "inputs": inputs, "cases": [{"fixes": fixes}]
        }));
    }
    fn seal(&self, report: &Value) {
        let bytes = serde_json::to_vec(report).unwrap();
        workspace::write_private(&self.0.join("target/borrowmap/latest.json"), &bytes).unwrap();
        apply::seal(&self.0, &bytes).unwrap();
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = apply::invalidate(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn sha256_known_answers() {
    // Includes the FIPS two-block padding case.
    assert_eq!(
        apply::hash(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        apply::hash(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        apply::hash(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        apply::hash(&vec![b'a'; 1_000_000]),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn scratch_restores_interrupted_changes_but_preserves_the_build_and_unchanged_files() {
    let root = Temp::new();
    let guard = workspace::lock(&root.0).unwrap();
    assert!(workspace::lock(&root.0).is_err());
    root.put(".git/config", "private");
    root.put("target/generated.rs", "build output");
    let scratch = workspace::sync(&root.0).unwrap();
    assert!(!scratch.join(".git").exists());
    assert!(!scratch.join("target/generated.rs").exists());
    let stable = scratch.join("src/a.rs");
    let old = fs::metadata(&stable).unwrap().modified().unwrap();
    fs::write(scratch.join("target/keep"), "warm").unwrap();
    fs::write(scratch.join("generated.rs"), "stale").unwrap();
    workspace::replace(&scratch, "src/b.rs", "interrupted!\n").unwrap();
    root.put("src/new.rs", "new");
    assert_eq!(scratch, workspace::sync(&root.0).unwrap());
    assert_eq!(fs::metadata(stable).unwrap().modified().unwrap(), old);
    assert_eq!(
        fs::read_to_string(scratch.join("src/b.rs")).unwrap(),
        root.read("src/b.rs")
    );
    assert_eq!(
        fs::read_to_string(scratch.join("target/keep")).unwrap(),
        "warm"
    );
    assert!(!scratch.join("generated.rs").exists());
    assert_eq!(
        fs::read_to_string(scratch.join("src/new.rs")).unwrap(),
        "new"
    );
    root.put("src/new.rs", "xyz"); // same length
    workspace::sync(&root.0).unwrap();
    assert_eq!(
        fs::read_to_string(scratch.join("src/new.rs")).unwrap(),
        "xyz"
    );
    fs::remove_file(root.0.join("src/new.rs")).unwrap();
    workspace::sync(&root.0).unwrap();
    assert!(!scratch.join("src/new.rs").exists());
    drop(guard);
    assert!(workspace::lock(&root.0).is_ok());
}

#[test]
fn exact_edit_only_once_across_files_including_utf8_and_crlf() {
    let root = Temp::new();
    let _guard = workspace::lock(&root.0).unwrap();
    let a = root.edit("src/a.rs", "ν", "hello");
    let a2 = root.edit("src/a.rs", "abc", "🦀");
    let b = root.edit("src/b.rs", "second", "changed");
    root.report(json!([
        {"number":1,"check":"partial","edits":[b]},
        {"number":2,"check":"ok","edits":[a,a2,b]},
        {"number":3,"check":"rejected","edits":[a]}
    ]));
    for n in [0, 1, 3, 4] {
        assert!(apply::run(&root.0, n).is_err());
    }
    apply::run(&root.0, 2).unwrap();
    assert_eq!(root.read("src/a.rs"), "/* hello */ 🦀\r\n");
    assert_eq!(root.read("src/b.rs"), "first\nchanged\n");
    assert!(apply::run(&root.0, 2).is_err());
}

#[test]
fn stale_or_untrusted_report_prevents_all_writes() {
    let root = Temp::new();
    let _guard = workspace::lock(&root.0).unwrap();
    let a = root.edit("src/a.rs", "abc", "xyz");
    let b = root.edit("src/b.rs", "second", "changed");
    let src = root.read("src/a.rs");
    let report = json!([{"number":1,"check":"ok","edits":[a,b]}]);
    root.report(report.clone());
    root.put("src/b.rs", "third\nsecond\n"); // unrelated edit, byte offsets and fragment still match
    assert!(apply::run(&root.0, 1).unwrap_err().contains("Stale"));
    assert_eq!(root.read("src/a.rs"), src);
    assert_eq!(fs::read_dir(root.0.join("src")).unwrap().count(), 2);
    root.put("src/b.rs", "first\nsecond\n");
    let path = "target/borrowmap/latest.json";
    root.put(path, &root.read(path).replace("xyz", "forged"));
    assert!(apply::run(&root.0, 1)
        .unwrap_err()
        .contains("Report changed"));
    root.report(report);
    apply::invalidate(&root.0).unwrap();
    assert!(apply::run(&root.0, 1).is_err());
    assert_eq!(root.read("src/a.rs"), src);
    assert_eq!(root.read("src/b.rs"), "first\nsecond\n");
}

#[test]
fn a_receipt_cannot_upgrade_an_obsolete_or_incomplete_analysis() {
    let root = Temp::new();
    fs::create_dir_all(root.0.join("target/borrowmap")).unwrap();
    let edit = root.edit("src/a.rs", "abc", "xyz");
    root.report(json!([{"number":1, "check":"ok", "edits":[edit]}]));
    let good: Value = serde_json::from_str(&root.read("target/borrowmap/latest.json")).unwrap();
    let before = root.read("src/a.rs");
    for (parent, key) in [
        ("", "schema"),
        ("", "version"),
        ("", "inputs"),
        ("/inputs", "Cargo.toml"),
        ("/inputs", "Cargo.lock"),
        ("/inputs", "src/a.rs"),
        ("/cases/0/fixes/0", "tier"),
    ] {
        let mut invalid = good.clone();
        let object = invalid
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap();
        assert!(object.remove(key).is_some());
        root.seal(&invalid);
        assert!(apply::run(&root.0, 1).is_err(), "{parent}/{key}");
    }
    let mut legacy = good.clone();
    legacy["schema"] = json!(3);
    legacy["version"] = json!(3);
    root.seal(&legacy);
    for args in [
        &["show", "1"][..],
        &["apply", "--dry-run", "1"],
        &["apply", "1"],
    ] {
        let result = root.invoke(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains("Run cargo borrowmap again"));
    }
    assert_eq!(root.read("src/a.rs"), before);
    root.seal(&good);
    apply::run(&root.0, 1).unwrap();
}

#[test]
fn invalid_offsets_overlapping_edits_and_repeated_choices() {
    let root = Temp::new();
    let _guard = workspace::lock(&root.0).unwrap();
    let a = root.edit("src/a.rs", "abc", "xyz");
    for key in ["start", "end", "before", "replacement", "hash"] {
        let mut bad = a.clone();
        bad[key] = Value::Null;
        root.report(json!([{"number":1,"check":"ok","edits":[bad]}]));
        assert!(apply::run(&root.0, 1).is_err());
    }
    let mut bad = a.clone();
    bad["start"] = json!(4); // Inside ν.
    root.report(json!([{"number":1,"check":"ok","edits":[bad]}]));
    assert!(apply::run(&root.0, 1).is_err());
    root.report(json!([{"number":1,"check":"ok","edits":[a,a]}]));
    assert!(apply::run(&root.0, 1).is_err());
    root.report(
        json!([{"number":1,"check":"ok","edits":[a]},{"number":1,"check":"ok","edits":[a]}]),
    );
    assert!(apply::run(&root.0, 1).is_err());
    assert_eq!(root.read("src/a.rs"), "/* ν */ abc\r\n");
}

#[test]
fn rejects_aliases_even_in_an_authenticated_report() {
    let root = Temp::new();
    let _guard = workspace::lock(&root.0).unwrap();
    let mut a = root.edit("src/a.rs", "abc", "xyz");
    let absolute = root.0.join("src/a.rs");
    for path in [
        absolute.to_str().unwrap(),
        "src/../src/a.rs",
        "./src/a.rs",
        "target/e.rs",
        ".git/hook.rs",
        "src/Cargo.toml",
    ] {
        a["file"] = json!(path);
        root.report(json!([{"number":1,"check":"ok","edits":[a]}]));
        assert!(apply::run(&root.0, 1).is_err());
    }
    assert_eq!(root.read("src/a.rs"), "/* ν */ abc\r\n");
}

#[cfg(unix)]
#[test]
fn no_writes_through_links_or_special_files() {
    use std::os::unix::fs::symlink;
    let root = Temp::new();
    let victim = Temp::new();
    symlink(&victim.0, root.0.join("target")).unwrap();
    assert!(workspace::lock(&root.0).is_err());
    fs::remove_file(root.0.join("target")).unwrap();
    let _guard = workspace::lock(&root.0).unwrap();
    let scratch = workspace::sync(&root.0).unwrap();
    symlink(victim.0.join("src"), scratch.join("alias")).unwrap();
    assert!(workspace::replace(&scratch, "alias/a.rs", "changed").is_err());
    fs::remove_file(scratch.join("src/b.rs")).unwrap();
    fs::hard_link(victim.0.join("src/b.rs"), scratch.join("src/b.rs")).unwrap();
    assert!(workspace::sync(&root.0).is_err());
    for name in ["src/alias.rs", "src/link.rs"] {
        if name == "src/alias.rs" {
            fs::hard_link(victim.0.join("src/a.rs"), root.0.join(name)).unwrap();
        } else {
            symlink(victim.0.join("src/a.rs"), root.0.join(name)).unwrap();
        }
        let edit = root.edit(name, "abc", "xyz");
        root.report(json!([{"number":1,"check":"ok","edits":[edit]}]));
        if name == "src/alias.rs" {
            apply::run(&root.0, 1).unwrap();
            assert_eq!(root.read(name), "/* ν */ xyz\r\n");
        } else {
            assert!(apply::run(&root.0, 1).is_err());
        }
    }
    assert_eq!(victim.read("src/a.rs"), "/* ν */ abc\r\n");
    assert_eq!(victim.read("src/b.rs"), "first\nsecond\n");
}

#[test]
fn cli_applies_the_last_accepted_patch_and_detects_a_stale_buffer() {
    let root = Temp::new();
    root.put(
        "Cargo.toml",
        "[package]\nname=\"temperature\"\nversion=\"0.0.0\"\nedition=\"2021\"\n",
    );
    let src = r#"
pub struct Names(pub Vec<String>);
pub fn lengths(names: &Names) -> Vec<usize> {
    let mut buffer = vec![];
    for name in names.0.into_iter() {
        buffer.push(name.len());
    }
    buffer
}
"#;
    root.put("src/lib.rs", src);
    let failed = root.invoke(&["--json"]);
    assert_eq!(
        failed.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&failed.stderr)
    );
    let report: Value = serde_json::from_slice(&failed.stdout).unwrap();
    let fix = &report["cases"][0]["fixes"][0];
    assert_eq!(fix["check"], "ok");
    let number = fix["number"].as_u64().unwrap().to_string();
    let edits = &fix["edits"];
    assert_eq!(edits[0]["hash"], apply::hash(src.as_bytes()));
    assert!(edits[0].get("original").is_none());
    let changed = format!("{src}// Incoming change\n");
    root.put("src/lib.rs", &changed);
    assert_eq!(root.invoke(&["apply", &number]).status.code(), Some(2));
    assert_eq!(root.read("src/lib.rs"), changed);
    root.put("src/lib.rs", src);
    let applied = root.invoke(&["apply", &number]);
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stderr)
    );
    assert_ne!(root.read("src/lib.rs"), src);
    assert_eq!(root.invoke(&["apply", &number]).status.code(), Some(2));
    assert_eq!(root.invoke(&["--json"]).status.code(), Some(0));
}

#[test]
fn tests_require_opt_in_and_respect_package_scope_and_features() {
    let root = Temp::new();
    root.put(
        "Cargo.toml",
        "[workspace]\nmembers=[\"web\",\"worker\"]\nresolver=\"2\"\n",
    );
    for package in ["web", "worker"] {
        root.put(
            &format!("{package}/Cargo.toml"),
            &format!("[package]\nname=\"{package}\"\nversion=\"0.0.0\"\nedition=\"2021\"\n[features]\nextra=[]\n"),
        );
        root.put(
            &format!("{package}/src/lib.rs"),
            r#"#[test]
fn proof() {
    std::fs::write("ran-test", "yes").unwrap();
    assert!(cfg!(feature = "extra"));
}"#,
        );
    }
    let scratch = root.0.join("target/borrowmap/scratch");
    let plain = root.invoke(&["--json"]);
    assert!(
        plain.status.success(),
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert!(!scratch.join("web/ran-test").exists());
    let scoped = root.invoke(&[
        "--json",
        "--tests",
        "--",
        "--workspace",
        "--exclude",
        "worker",
        "--features",
        "extra",
    ]);
    assert!(
        scoped.status.success(),
        "{}",
        String::from_utf8_lossy(&scoped.stderr)
    );
    let report: Value = serde_json::from_slice(&scoped.stdout).unwrap();
    assert_eq!(report["tests"]["summary"], "1 passed · 0 failed");
    assert!(scratch.join("web/ran-test").is_file());
    assert!(!scratch.join("worker/ran-test").exists());
    assert!(!root.0.join("web/ran-test").exists());
}

#[cfg(unix)]
#[test]
fn irrelevant_links_and_large_caches_do_not_block_real_cargo_inputs() {
    use std::os::unix::fs::symlink;
    let root = Temp::new();
    root.put("README.md", "docs");
    root.put("docs/spec.txt", "kept");
    root.put(
        "Cargo.toml",
        "[workspace]\nmembers=['dist/tool']\nresolver='2'\n",
    );
    root.put(
        "dist/tool/Cargo.toml",
        "[package]\nname='tool'\nversion='0.1.0'\nedition='2021'\n",
    );
    root.put(
        "dist/tool/src/main.rs",
        "fn main(){println!(\"{}\",include_str!(\"../../../docs/spec.txt\"));}",
    );
    symlink("README.md", root.0.join("README_LINK.md")).unwrap();
    symlink("missing", root.0.join("result")).unwrap();
    root.put("node_modules/bin/cache", "ignored");
    fs::File::options()
        .write(true)
        .open(root.0.join("node_modules/bin/cache"))
        .unwrap()
        .set_len(600 * 1024 * 1024)
        .unwrap();
    for i in 0..1_000 {
        symlink(".", root.0.join(format!("node_modules/loop-{i}"))).unwrap();
    }
    let meta = json!({"packages":[{"manifest_path": root.0.join("dist/tool/Cargo.toml")}]});
    {
        let _guard = workspace::lock(&root.0).unwrap();
        let start = std::time::Instant::now();
        let (scratch, _) = workspace::sync_project(&root.0, &meta).unwrap();
        let elapsed = start.elapsed();
        assert!(!scratch.join("node_modules").exists());
        assert!(scratch.join("dist/tool/src/main.rs").is_file());
        if std::env::var_os("BORROWMAP_PERF").is_some() {
            eprintln!("Mirror with 1,000 links and a 600 MiB sparse cache took {elapsed:?}");
            assert!(elapsed < std::time::Duration::from_millis(100));
        }
    }
    let out = root.invoke(&["--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let scratch = root.0.join("target/borrowmap/scratch");
    assert!(!scratch.join("node_modules").exists());
    assert!(!scratch.join("README_LINK.md").is_symlink());
    assert!(!scratch.join("result").is_symlink());
    assert!(scratch.join("docs/spec.txt").is_file());
    symlink("a.rs", root.0.join("src/linked.rs")).unwrap();
    assert!(workspace::sync(&root.0).is_err());
}

#[test]
fn apply_checks_member_manifests_lockfiles_and_related_sources() {
    let root = Temp::new();
    root.put("Cargo.toml", "[workspace]\nmembers=['dep']\nresolver='2'\n");
    root.put(
        "dep/Cargo.toml",
        "[package]\nname='dep'\nversion='0.1.0'\nedition='2021'\n",
    );
    root.put("dep/src/lib.rs", "fn oops(s:&String)->String{*s}");
    let out = root.invoke(&["--json"]);
    assert_eq!(out.status.code(), Some(1));
    let original = root.read("dep/src/lib.rs");
    for path in ["dep/Cargo.toml", "Cargo.toml", "src/b.rs"] {
        let before = root.read(path);
        root.put(path, &format!("{before}\n"));
        let err = root.invoke(&["apply", "1"]);
        assert!(
            String::from_utf8_lossy(&err.stderr).contains("Stale"),
            "{err:?}"
        );
        root.put(path, &before);
    }
    root.put("Cargo.lock", "# generated later\n");
    assert_eq!(root.invoke(&["apply", "1"]).status.code(), Some(2));
    assert_eq!(root.read("dep/src/lib.rs"), original);
}

#[test]
fn preview_is_offline_and_multiple_fixes_are_checked_together_before_commit() {
    let dir = Temp::new();
    dir.put(
        "Cargo.toml",
        "[package]\nname='multi'\nversion='0.1.0'\nedition='2021'\n",
    );
    let source = r#"
pub fn first(s:&mut String)->String{*s}
pub fn second(s:&mut String)->String{*s}
"#;
    dir.put("src/lib.rs", source);
    let read = || -> Value {
        let out = dir.invoke(&["--json", "--offline"]);
        assert_eq!(out.status.code(), Some(1));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let report = read();
    let a = report["cases"][0]["fixes"][0]["number"].to_string();
    let alt = report["cases"][0]["fixes"][1]["number"].to_string();
    let b = report["cases"][1]["fixes"][0]["number"].to_string();
    assert!(a != "null" && alt != "null" && b != "null", "{report}");
    let id = report["report_id"].as_str().unwrap();
    let mut output = None;
    for args in [
        vec!["show", &a],
        vec!["diff", &a],
        vec!["apply", "--dry-run", &a, "--report", id],
    ] {
        let res = std::process::Command::new(env!("CARGO_BIN_EXE_cargo-borrowmap"))
            .args(&args)
            .current_dir(dir.0.join("src"))
            .env("PATH", dir.0.join("no-programs"))
            .output()
            .unwrap();
        assert!(res.status.success(), "{res:?}");
        let text = String::from_utf8(res.stdout).unwrap();
        assert!(
            text.contains("--- a/src/lib.rs")
                && text.contains("+++ b/src/lib.rs")
                && text.contains("@@")
                && text.contains("Checked packages")
        );
        if let Some(ref expected) = output {
            assert_eq!(expected, &text);
        }
        output = Some(text);
    }
    let compare = dir.invoke(&["show", &a, &alt, "--report", id]);
    assert!(compare.status.success(), "{compare:?}");
    let rendered = String::from_utf8(compare.stdout).unwrap();
    assert_eq!(rendered.matches("--- a/src/lib.rs").count(), 2);
    assert!(rendered.contains("one alternative"));
    assert_eq!(dir.read("src/lib.rs"), source);
    for args in [
        vec!["apply", "--dry-run", &a, &alt],
        vec!["apply", &a, &a],
        vec!["apply", &a, &alt],
        vec!["apply", &a, "999"],
        vec!["apply", &a, "--report", "stale"],
    ] {
        assert_eq!(dir.invoke(&args).status.code(), Some(2));
        assert_eq!(dir.read("src/lib.rs"), source);
    }
    let report2 = read();
    assert_ne!(report["report_id"], report2["report_id"]);
    assert_eq!(
        dir.invoke(&["apply", &a, "--report", id]).status.code(),
        Some(2)
    );
    let out = dir.invoke(&["apply", &a, &b]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(dir.read("src/lib.rs").matches(".clone()").count(), 2);
    let viewed = dir.invoke(&["show", &b]);
    assert!(viewed.status.success(), "{viewed:?}");
    assert!(String::from_utf8_lossy(&viewed.stdout).contains("Applied"));
    assert_eq!(dir.invoke(&["apply", &b]).status.code(), Some(2));
    assert!(dir.invoke(&["--json", "--offline"]).status.success());
}

#[test]
fn identical_patch_for_two_diagnostics_is_applied_once() {
    let dir = Temp::new();
    dir.put(
        "Cargo.toml",
        "[package]\nname='shared'\nversion='0.1.0'\nedition='2021'\n",
    );
    dir.put(
        "src/lib.rs",
        r#"pub fn get(map:&mut std::collections::HashMap<String,usize>,key:String)->&mut usize{
    if let Some(x)=map.get_mut(&key){return x;}
    map.insert(key.clone(),0);
    map.get_mut(&key).unwrap()
}"#,
    );
    let out = dir.invoke(&["--json", "--offline"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["cases"].as_array().unwrap().len(), 2);
    for case in report["cases"].as_array().unwrap() {
        assert_eq!(case["fixes"][0]["number"], 1);
    }
    assert!(dir.invoke(&["apply", "1"]).status.success());
    assert_eq!(dir.read("src/lib.rs").matches(".entry(").count(), 1);
    assert!(dir.invoke(&["--offline"]).status.success());
}

#[test]
fn cargo_configuration_uses_one_portable_key_and_invalidates_on_change() {
    let root = Temp::new();
    let _guard = workspace::lock(&root.0).unwrap();
    root.put(".cargo/config.toml", "[build]\njobs=1\n");
    let (_, inputs) = workspace::sync_project(&root.0, &json!({})).unwrap();
    assert!(matches!(inputs.get(".cargo/config.toml"), Some(Some(_))));
    assert!(inputs.keys().all(|s| !s.contains('\\')));
    workspace::verify_inputs(&root.0, &inputs).unwrap();
    root.put(".cargo/config.toml", "[build]\njobs=2\n");
    assert!(workspace::verify_inputs(&root.0, &inputs).is_err());
    #[cfg(windows)]
    assert_eq!(workspace::report_path("dir\\sub\\lib.rs"), "dir/sub/lib.rs");
    #[cfg(unix)]
    assert_eq!(workspace::report_path("dir\\name.rs"), "dir\\name.rs");
}

fn applied_pair() -> Temp {
    let root = Temp::new();
    let guard = workspace::lock(&root.0).unwrap();
    let a = root.edit("src/a.rs", "ν", "hello");
    let a2 = root.edit("src/a.rs", "abc", "🦀");
    let b = root.edit("src/b.rs", "second", "changed");
    root.report(json!([{"number":1,"check":"ok","edits":[a,a2,b]}]));
    apply::run(&root.0, 1).unwrap();
    drop(guard);
    root
}

#[test]
fn undo_is_exact_single_use_and_preserves_outside_changes() {
    let dir = applied_pair();
    let record = dir.0.join("target/borrowmap/last-apply.json");
    let patch = dir.0.join("target/borrowmap/last-apply.patch");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&record, &patch] {
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
    assert!(fs::read_to_string(&patch)
        .unwrap()
        .contains("+/* hello */ 🦀"));
    dir.put("src/a.rs", "/* hello */ 🦀\r\n// unrelated\r\n");
    dir.put("src/b.rs", "new line\nfirst\nchanged\n");
    let preview = dir.invoke(&["undo", "--dry-run"]);
    assert!(preview.status.success(), "{preview:?}");
    let out = String::from_utf8(preview.stdout).unwrap();
    assert!(
        out.contains("+/* ν */ abc") && out.contains("-changed") && out.contains("+second"),
        "{out}"
    );
    assert!(record.is_file());
    assert_eq!(dir.read("src/b.rs"), "new line\nfirst\nchanged\n");
    let done = dir.invoke(&["undo"]);
    assert!(done.status.success(), "{done:?}");
    assert!(String::from_utf8_lossy(&done.stdout).contains("Your later edits are still there."));
    assert_eq!(dir.read("src/a.rs"), "/* ν */ abc\r\n// unrelated\r\n");
    assert_eq!(dir.read("src/b.rs"), "new line\nfirst\nsecond\n");
    assert!(!record.exists() && !patch.exists());
    assert_eq!(dir.invoke(&["undo"]).status.code(), Some(2));
    assert_eq!(dir.invoke(&["apply", "1"]).status.code(), Some(2));
}

#[test]
fn undo_detects_tampering_ambiguous_and_overlapping_edits_before_writing() {
    let dir = applied_pair();
    let record = "target/borrowmap/last-apply.json";
    let original = dir.read(record);
    dir.put(record, &original.replace("second", "forged"));
    assert_eq!(dir.invoke(&["undo"]).status.code(), Some(2));
    assert_eq!(dir.read("src/b.rs"), "first\nchanged\n");
    dir.put(record, &original);
    for b in [
        "first\nchanged again\n",
        "first\nchanged\nchanged\n",
        "first\n // changed\n",
    ] {
        dir.put("src/b.rs", b);
        for args in [&["undo"][..], &["undo", "--dry-run"]] {
            let out = dir.invoke(args);
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            let err = String::from_utf8_lossy(&out.stderr);
            for expected in [
                "last-apply.patch",
                "Saved reverse edit",
                "-changed",
                "+second",
            ] {
                assert!(err.contains(expected), "{err}");
            }
            assert_eq!(dir.read("src/a.rs"), "/* hello */ 🦀\r\n");
            assert_eq!(dir.read("src/b.rs"), b);
        }
    }
    fs::remove_file(dir.0.join("src/b.rs")).unwrap();
    assert_eq!(dir.invoke(&["undo"]).status.code(), Some(2));
    assert_eq!(dir.read("src/a.rs"), "/* hello */ 🦀\r\n");
    assert!(dir.invoke(&["undo", "--forget"]).status.success());
    assert_eq!(dir.read("src/a.rs"), "/* hello */ 🦀\r\n");
    assert!(!dir.0.join(record).exists());
}

#[test]
fn undo_survives_reanalysis_and_cannot_reactivate_an_old_selection() {
    let dir = Temp::new();
    dir.put(
        "Cargo.toml",
        "[package]\nname='greeting'\nversion='0.1.0'\nedition='2021'\n",
    );
    let src="fn log_name(name:String) {println!(\"{name}\");}\nfn main(){\n    let user=String::new();\n    log_name(user);\n    println!(\"{user}\");\n}\n";
    dir.put("src/main.rs", src);
    let r: Value = serde_json::from_slice(&dir.invoke(&["--json", "--offline"]).stdout).unwrap();
    let id = r["report_id"].as_str().unwrap();
    assert!(dir.invoke(&["apply", "1", "--report", id]).status.success());
    assert!(dir.read("src/main.rs").contains("log_name(&user)"));
    let out = dir.invoke(&["show", "1", "--report", id]);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("Applied"));
    assert!(!dir.0.join("target/borrowmap/index.html").exists());
    assert!(dir.invoke(&["report", "--html"]).status.success());
    assert!(dir
        .read("target/borrowmap/index.html")
        .contains("\"state\":\"applied\""));
    dir.put(
        "src/main.rs",
        &format!("{}// editor change\n", dir.read("src/main.rs")),
    );
    let next: Value = serde_json::from_slice(&dir.invoke(&["--json", "--offline"]).stdout).unwrap();
    let new_id = next["report_id"].as_str().unwrap();
    assert_ne!(id, new_id);
    assert_eq!(
        dir.invoke(&["undo", "--report", new_id]).status.code(),
        Some(2)
    );
    let out = dir.invoke(&["undo", "--report", id]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(dir.read("src/main.rs"), format!("{src}// editor change\n"));
    assert_eq!(
        dir.invoke(&["apply", "1", "--report", new_id])
            .status
            .code(),
        Some(2)
    );
    assert!(!dir.0.join("target/borrowmap/index.html").exists());
    assert!(dir.invoke(&["report", "--html"]).status.success());
    assert!(dir
        .read("target/borrowmap/index.html")
        .contains("\"state\":\"stale\""));
}

#[test]
fn read_only_and_aliased_recovery_destinations_never_partially_restore_sources() {
    let dir = applied_pair();
    let path = dir.0.join("src/b.rs");
    let original = fs::metadata(&path).unwrap().permissions();
    let mut ro = original.clone();
    ro.set_readonly(true);
    fs::set_permissions(&path, ro).unwrap();
    assert_eq!(dir.invoke(&["undo"]).status.code(), Some(2));
    assert_eq!(dir.read("src/a.rs"), "/* hello */ 🦀\r\n");
    fs::set_permissions(&path, original).unwrap();
    #[cfg(unix)]
    {
        fs::rename(&path, dir.0.join("src/other.rs")).unwrap();
        std::os::unix::fs::symlink("other.rs", &path).unwrap();
        assert_eq!(dir.invoke(&["undo"]).status.code(), Some(2));
        assert_eq!(dir.read("src/a.rs"), "/* hello */ 🦀\r\n");
        assert_eq!(dir.read("src/other.rs"), "first\nchanged\n");
    }
}

#[test]
fn an_unwritable_recovery_slot_prevents_source_edits() {
    let dir = Temp::new();
    let _guard = workspace::lock(&dir.0).unwrap();
    let e = dir.edit("src/b.rs", "second", "changed");
    dir.report(json!([{"number":1,"check":"ok","edits":[e]}]));
    let slot = dir.0.join("target/borrowmap/last-apply.json");
    fs::create_dir(&slot).unwrap();
    assert!(apply::run(&dir.0, 1).is_err());
    assert_eq!(dir.read("src/b.rs"), "first\nsecond\n");
    fs::remove_dir(&slot).unwrap();
    apply::run(&dir.0, 1).unwrap();
    assert_eq!(dir.read("src/b.rs"), "first\nchanged\n");
}

#[test]
fn show_can_inspect_an_advisory_diff_but_never_turn_it_into_an_apply() {
    let dir = Temp::new();
    dir.put(
        "Cargo.toml",
        "[package]\nname='review'\nversion='0.1.0'\nedition='2021'\n",
    );
    dir.put("src/lib.rs", "fn inspect(s:&mut String)->usize {s.len()}\n");
    let r: Value =
        serde_json::from_slice(&dir.invoke(&["audit", "--json", "--offline"]).stdout).unwrap();
    let id = r["report_id"].as_str().unwrap();
    let out = dir.invoke(&["show", "r1", "--report", id]);
    assert!(out.status.success(), "{out:?}");
    let rendered = String::from_utf8_lossy(&out.stdout);
    assert!(
        rendered.contains("review only") && rendered.contains("+fn inspect(s:&String)"),
        "{rendered}"
    );
    let refused = dir.invoke(&["apply", "r1", "--report", id]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("review-only"));
    assert_eq!(
        dir.invoke(&["show", "r1", "--report", "older"])
            .status
            .code(),
        Some(2)
    );
    assert!(dir.read("src/lib.rs").contains("&mut"));
}
