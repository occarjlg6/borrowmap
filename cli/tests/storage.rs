//! Exercise the public storage commands against real workspaces. Nothing in
//! these tests points cleanup at a developer's checkout or ordinary target.
mod support;
use cargo_borrowmap::workspace;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_cargo-borrowmap");
const SOURCE: &str = r#"fn log(s: String) {println!("{s}");}
fn main() {
    let user = String::from("Ada");
    log(user);
    println!("done: {user}");
}
"#;

struct Demo(PathBuf);
impl Demo {
    fn new() -> Self {
        let demo = Self(support::temp_dir("BorrowMap cache"));
        demo.put("Cargo.toml", "[workspace]\nmembers=['app']\nresolver='2'\n");
        demo.put(
            "app/Cargo.toml",
            "[package]\nname='app'\nversion='0.1.0'\nedition='2021'\n",
        );
        demo.put("app/src/main.rs", SOURCE);
        demo
    }
    fn put(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn scratch(&self) -> PathBuf {
        self.0.join("target/borrowmap/scratch")
    }
    fn cmd(&self) -> Command {
        let mut c = Command::new(BIN);
        c.current_dir(&self.0)
            .env("XDG_STATE_HOME", self.0.with_extension("state"))
            .env_remove("BORROWMAP_CACHE_MIB")
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_BUILD_DIR");
        c
    }
    fn run(&self, args: &[&str], code: i32) -> String {
        let out = self.cmd().args(args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(if code == 2 { out.stderr } else { out.stdout }).unwrap()
    }
    fn build(&self) -> Value {
        let r: Value =
            serde_json::from_str(&self.run(&["--json", "--html", "--offline"], 1)).unwrap();
        assert!(r["scratch_bytes"].as_u64().unwrap() > 0);
        r
    }
}
impl Drop for Demo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        let _ = fs::remove_dir_all(self.0.with_extension("state"));
    }
}

#[test]
fn preview_and_cleanup_survive_apply_and_keep_every_protected_file() {
    let root = Demo::new();
    assert!(root.run(&["cache", "status"], 0).contains("0 bytes"));
    assert!(root.run(&["clean", "--dry-run"], 0).contains("0 bytes"));
    assert!(!root.0.join("target").exists());
    let report = root.build();
    root.put("target/debug/keep", "ordinary Cargo build");
    root.put("target/borrowmap/extra", "other data");
    let protected = root.0.join("target/borrowmap");
    let saved =
        ["latest.json", "index.html", "extra"].map(|p| (p, fs::read(protected.join(p)).unwrap()));
    let count = report["scratch_bytes"].as_u64().unwrap();
    let expected = format!("{count} bytes");
    for args in [
        &["cache", "status"][..],
        &["clean", "--dry-run"],
        &["cache", "status", "--manifest-path", "app/Cargo.toml"],
    ] {
        let output = root.cmd().env("PATH", "").args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains(&expected));
    }
    assert!(root.scratch().exists());
    assert!(root.run(&["clean"], 0).contains(&expected));
    assert!(!root.scratch().exists());
    for (p, bytes) in saved {
        assert_eq!(fs::read(protected.join(p)).unwrap(), bytes);
    }
    assert!(root.run(&["clean"], 0).contains("Freed 0 bytes"));
    root.run(&["show", "1"], 0);
    root.run(
        &[
            "apply",
            "1",
            "--report",
            report["report_id"].as_str().unwrap(),
        ],
        0,
    );
    root.run(&["--offline", "--verify-tests", "--plain"], 0);
    assert!(root.scratch().exists());
    root.run(&["clean"], 0);
    root.run(&["undo"], 0);
    assert_eq!(
        fs::read_to_string(root.0.join("app/src/main.rs")).unwrap(),
        SOURCE
    );
    assert_eq!(
        fs::read_to_string(root.0.join("target/debug/keep")).unwrap(),
        "ordinary Cargo build"
    );
}

#[test]
fn budgets_cover_errors_matrices_and_repeated_checks() {
    let root = Demo::new();
    let r = root.build();
    let limited: Value =
        serde_json::from_str(&root.run(&["--json", "--offline", "--cache-mib=1"], 1)).unwrap();
    assert!(limited["scratch_bytes"].as_u64().unwrap() <= 1024 * 1024);
    let tiny: Value =
        serde_json::from_str(&root.run(&["--low-storage", "--json", "--offline"], 1)).unwrap();
    assert_eq!(tiny["scratch_bytes"], 0);
    assert_eq!(
        tiny["cases"][0]["fixes"][0]["patch"],
        r["cases"][0]["fixes"][0]["patch"]
    );
    assert!(!root.scratch().exists());
    root.run(&["apply", "1"], 0);
    let output = root
        .cmd()
        .env("BORROWMAP_CACHE_MIB", "0")
        .args(["audit", "--matrix", "--verify-tests", "--json", "--offline"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let m: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(m["matrix"]["partial"], false);
    assert_eq!(m["scratch_bytes"], 0);
    assert!(!root.scratch().exists());
    let out = root
        .cmd()
        .env("BORROWMAP_CACHE_MIB", "0")
        .args([
            "--verify-tests",
            "--cache-mib",
            "256",
            "--json",
            "--offline",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(root.scratch().exists());
    root.put("app/src/main.rs", "invalid rust");
    root.run(&["audit", "--offline", "--low-storage"], 2);
    assert!(!root.scratch().exists());
}

#[test]
fn refuse_an_unverified_tree_aliases_busy_locks_and_bad_arguments() {
    let root = Demo::new();
    let guard = workspace::lock(&root.0).unwrap();
    root.put("target/borrowmap/scratch/keep", "mine");
    assert!(root.run(&["clean"], 2).contains("running"));
    drop(guard);
    assert!(root.run(&["clean"], 2).contains("Unverified"));
    assert!(root.scratch().join("keep").exists());
    fs::remove_dir_all(root.scratch()).unwrap();
    root.build();
    for args in [
        &["clean", "../"][..],
        &["cache"],
        &["clean", "--json"],
        &["clean", "--", "--dry-run"],
        &["cache", "status", "clean"],
        &["--verify-tests", "clean"],
        &["clean", "--low-storage"],
        &[
            "clean",
            "--manifest-path",
            "Cargo.toml",
            "--manifest-path",
            "app/Cargo.toml",
        ],
        &["--cache-mib", "-1"],
        &["--cache-mib", "18446744073709551615"],
        &["--cache-mib", "23", "--low-storage"],
    ] {
        root.run(args, 2);
    }
    let lock = root.scratch().join("target/debug/.cargo-lock");
    let file = fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock)
        .unwrap();
    file.try_lock().unwrap();
    assert!(root.run(&["clean"], 2).contains("using the cache"));
    drop(file);
    let external = root.0.join("app/src/main.rs");
    let alias = root.scratch().join("extra");
    fs::hard_link(&external, &alias).unwrap();
    assert!(root.run(&["clean", "--dry-run"], 2).contains("hard link"));
    root.run(&["clean"], 2);
    assert!(alias.exists());
    fs::remove_file(alias).unwrap();
    #[cfg(unix)]
    {
        let link = root.scratch().join("target/redirect");
        std::os::unix::fs::symlink(root.0.join("app"), &link).unwrap();
        assert!(root.run(&["clean"], 2).contains("Unsafe link"));
        root.run(&["--low-storage", "--offline"], 2);
        assert!(link.is_symlink());
        fs::remove_file(link).unwrap();
    }
    let old = root.run(&["cache", "status"], 0);
    fs::hard_link(
        root.scratch().join("Cargo.toml"),
        root.scratch().join("inside"),
    )
    .unwrap();
    assert_eq!(
        old.lines().nth(1),
        root.run(&["cache", "status"], 0).lines().nth(1)
    );
    root.run(&["clean"], 0);
    assert_eq!(fs::read_to_string(external).unwrap(), SOURCE);
}

#[test]
fn explicit_cargo_configuration_cannot_redirect_trial_artifacts() {
    let root = Demo::new();
    root.put("app/build.rs", "fn main() {}\n");
    let other = root.0.join("not-borrowmap");
    let outside = serde_json::to_string(&other).unwrap();
    let mut command = root.cmd();
    let out = command
        .env("CARGO_TARGET_DIR", &other)
        .env("CARGO_BUILD_TARGET_DIR", &other)
        .env("CARGO_BUILD_BUILD_DIR", &other)
        .args(["--low-storage", "--offline", "--json", "--", "--config"])
        .arg(format!("build.build-dir={outside}"))
        .arg(format!("--config=build.target-dir={outside}"))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!other.exists());
    assert!(!root.scratch().exists());
    root.run(&["show", "1"], 0);
}

#[test]
fn migrate_a_receipted_preview_cache_but_never_downgrade_missing_ownership() {
    let root = Demo::new();
    let mut old = root.build();
    let dir = root.0.join("target/borrowmap");
    let marker = dir.join("scratch.id");
    fs::remove_file(&marker).unwrap();
    assert!(root.run(&["clean"], 2).contains("Unverified"));
    // Reconstruct the sealed pre-marker format. An unsealed mirror never
    // becomes eligible merely because its layout resembles the old one.
    let receipts = root.0.with_extension("state").join("borrowmap");
    let stamp = fs::read_dir(receipts)
        .unwrap()
        .flatten()
        .find(|f| f.path().extension().is_none())
        .unwrap()
        .path();
    old.as_object_mut().unwrap().remove("member_manifests");
    old["invocation"]
        .as_object_mut()
        .unwrap()
        .remove("cache_mib");
    let bytes = serde_json::to_vec(&old).unwrap();
    fs::write(dir.join("latest.json"), &bytes).unwrap();
    assert!(root.run(&["clean"], 2).contains("Unverified"));
    let holder = root.0.join("app/unknown");
    let check = root
        .cmd()
        .env("XDG_STATE_HOME", &holder)
        .args(["clean", "--dry-run"])
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(2));
    assert!(!holder.exists());
    fs::write(
        &stamp,
        format!("v4.2:{}", cargo_borrowmap::apply::hash(&bytes)),
    )
    .unwrap();
    root.run(&["clean", "--dry-run"], 0);
    assert!(!marker.exists());
    root.build();
    assert!(marker.exists());
    root.run(&["clean"], 0);
    assert!(!marker.exists());
    root.put("target/borrowmap/scratch/new-data", "mine");
    assert!(root.run(&["clean"], 2).contains("Unverified"));
    assert!(root.scratch().join("new-data").is_file());
}

/// Include ignored and empty directories so this catches leftovers that
/// would be invisible in a git diff. Keep state outside this inventory.
fn contents(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut entries = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let key = path.strip_prefix(root).unwrap().to_path_buf();
            let data = if entry.file_type().unwrap().is_dir() {
                pending.push(path);
                None
            } else {
                Some(fs::read(path).unwrap())
            };
            entries.insert(key, data);
        }
    }
    entries
}

#[test]
fn full_cleanup_restores_the_original_tree_and_never_launches_cargo() {
    for existing in [false, true] {
        let demo = Demo::new();
        demo.put(".gitignore", "target\n");
        if existing {
            fs::create_dir(demo.0.join("target")).unwrap();
        }
        let before = contents(&demo.0);
        demo.build();
        demo.run(&["report", "--html", "--filter", "error:E0382"], 0);
        demo.run(&["report", "--redacted", "--html"], 0);
        let all = contents(&demo.0);
        let preview = demo.run(
            &[
                "clean",
                "--dry-run",
                "--all",
                "--manifest-path",
                "app/Cargo.toml",
            ],
            0,
        );
        assert!(
            preview.contains("Would remove")
                && preview.contains("reports")
                && preview.contains("scratch")
        );
        assert_eq!(preview.contains("empty target/"), !existing);
        assert!(contents(&demo.0) == all);
        let cleaned = demo
            .cmd()
            .current_dir(demo.0.join("app/src"))
            .env("PATH", "")
            .args(["clean", "--all"])
            .output()
            .unwrap();
        assert!(cleaned.status.success(), "{cleaned:?}");
        assert_eq!(contents(&demo.0), before);
        assert!(demo.run(&["clean", "--all"], 0).contains("0 bytes"));
        assert_eq!(contents(&demo.0), before);
        demo.put("app/src/main.rs", "fn main() {}\n");
        let before_audit = contents(&demo.0);
        demo.run(&["audit", "--html", "--offline", "--plain"], 0);
        demo.run(&["clean", "--all"], 0);
        assert_eq!(contents(&demo.0), before_audit);
    }
}

#[test]
fn full_cleanup_requires_separate_undo_consent_and_preserves_edits_and_settings() {
    let demo = Demo::new();
    demo.put("target/debug/keep", "ordinary Cargo build");
    demo.build();
    demo.run(&["apply", "1"], 0);
    let prefs = demo
        .0
        .with_extension("state")
        .join("borrowmap/settings.views");
    fs::write(&prefs, "chosen by user").unwrap();
    let before = contents(&demo.0);
    let edited = fs::read_to_string(demo.0.join("app/src/main.rs")).unwrap();
    assert_ne!(edited, SOURCE);
    assert!(demo
        .run(&["clean", "--all", "--dry-run"], 0)
        .contains("undo history"));
    assert!(demo.run(&["clean", "--all"], 2).contains("--forget-undo"));
    for flags in [
        &["clean", "--forget-undo"][..],
        &["clean", "--all", "--forget-undo", "--dry-run"],
        &["clean", "--all", "--all"],
        &["cache", "status", "--all"],
        &["clean", "--all", "--forget-undo", "--forget-undo"],
    ] {
        demo.run(flags, 2);
    }
    assert!(contents(&demo.0) == before);
    demo.run(&["undo", "--dry-run"], 0);
    demo.run(&["clean", "--all", "--forget-undo"], 0);
    assert_eq!(
        fs::read_to_string(demo.0.join("app/src/main.rs")).unwrap(),
        edited
    );
    assert_eq!(
        fs::read_to_string(demo.0.join("target/debug/keep")).unwrap(),
        "ordinary Cargo build"
    );
    assert_eq!(fs::read_to_string(prefs).unwrap(), "chosen by user");
    assert!(!demo.0.join("target/borrowmap").exists());
    demo.run(&["undo"], 2);
}

#[test]
fn full_cleanup_refuses_unknown_files_and_aliases_before_removing_anything() {
    let demo = Demo::new();
    demo.build();
    let dir = demo.0.join("target/borrowmap");
    let page = fs::read(dir.join("index.html")).unwrap();
    demo.put("target/borrowmap/index.html", "personal notes");
    assert!(demo.run(&["clean", "--all"], 2).contains("index.html"));
    assert!(demo.scratch().is_dir());
    fs::write(dir.join("index.html"), page).unwrap();
    for unknown in ["extra", ".borrowmap-123-45.tmp", "filtered.html"] {
        fs::write(dir.join(unknown), "mine").unwrap();
        let before = contents(&demo.0);
        assert!(demo.run(&["clean", "--all"], 2).contains(unknown));
        assert!(contents(&demo.0) == before);
        fs::remove_file(dir.join(unknown)).unwrap();
    }
    let alias = demo.0.join("user-copy.html");
    fs::hard_link(dir.join("index.html"), &alias).unwrap();
    demo.run(&["clean", "--all"], 2);
    assert!(alias.is_file() && demo.scratch().is_dir());
    fs::remove_file(alias).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(demo.0.join("app"), dir.join("filtered.html")).unwrap();
        demo.run(&["clean", "--all"], 2);
        fs::remove_file(dir.join("filtered.html")).unwrap();
    }
    demo.run(&["clean", "--all"], 0);
    assert!(!dir.exists());
    demo.put("target/borrowmap/index.html", "mine");
    demo.run(&["clean", "--all"], 2);
    assert!(dir.join("index.html").is_file());
}

#[test]
fn full_cleanup_handles_interrupted_analysis_and_refuses_busy_workspaces() {
    let demo = Demo::new();
    demo.put("app/src/main.rs", "fn main() { ??? }\n");
    demo.run(&["audit", "--offline"], 2);
    let guard = workspace::lock(&demo.0).unwrap();
    assert!(demo.run(&["clean", "--all"], 2).contains("running"));
    drop(guard);
    let before = contents(&demo.0);
    let result =
        workspace::scratch::purge::clean(&demo.0, false, false, || Err("Cancelled".into()));
    assert!(matches!(result,Err(msg) if msg=="Cancelled"));
    assert!(contents(&demo.0) == before);
    demo.run(&["clean", "--all"], 0);
    assert!(!demo.0.join("target").exists());
}

#[test]
fn full_cleanup_keeps_locked_sources_and_unrelated_builds_byte_for_byte() {
    for existing in [false, true] {
        let demo = Demo::new();
        demo.put("app/src/main.rs", "fn main() { println!(\"Hello\"); }\n");
        demo.put(
            "Cargo.lock",
            "version = 3\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n",
        );
        if existing {
            demo.put("target/release/keep", "other build\n");
            demo.put("target/documentation/guide.html", "other tool\n");
        }
        let before = contents(&demo.0);
        let report: Value =
            serde_json::from_str(&demo.run(&["--offline", "--locked", "--html", "--json"], 0))
                .unwrap();
        assert_eq!(report["baseline"], "scratch");
        let full = contents(&demo.0);
        let preview = demo.run(&["clean", "--all", "--dry-run"], 0);
        assert_eq!(preview.contains("empty target/"), !existing);
        assert!(contents(&demo.0) == full);
        demo.run(&["clean", "--all"], 0);
        assert_eq!(contents(&demo.0), before);
    }
}

// Use a separate process to match the CLI's isolated user state directory
// without mutating the process environment shared with other tests.
#[test]
fn cancel_full_cleanup_after_preflight() {
    let demo = Demo::new();
    let state = demo.0.with_extension("state");
    if std::env::var_os("BM_STORAGE_TEST_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cancel_full_cleanup_after_preflight"])
            .env("XDG_STATE_HOME", state)
            .env("BM_STORAGE_TEST_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let output = demo
        .cmd()
        .env(
            "XDG_STATE_HOME",
            std::env::var_os("XDG_STATE_HOME").unwrap(),
        )
        .args(["--offline", "--html", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let full = contents(&demo.0);
    let calls = std::cell::Cell::new(0);
    let result = workspace::scratch::purge::clean(&demo.0, false, false, || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            Err("Cancelled".into())
        } else {
            Ok(())
        }
    });
    assert_eq!(result.err().as_deref(), Some("Cancelled"));
    assert!(contents(&demo.0) == full);
}
