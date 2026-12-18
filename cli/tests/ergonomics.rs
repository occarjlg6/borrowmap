//! Public commands, including Cargo's real external-subcommand dispatch.
mod support;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_cargo-borrowmap");
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let project = Self(support::temp_dir("cli user's project"));
        project.put(
            "Cargo.toml",
            r#"[workspace]
resolver = "2"
members = ["api", "client"]
default-members = ["api"]
[workspace.metadata.borrowmap.profiles.ci]
args = ["--workspace", "-F", "api/sync"]
[workspace.metadata.borrowmap.profiles.invalid]
args = ["--verify-tests"]
"#,
        );
        for name in ["api", "client"] {
            project.put(&format!("{name}/Cargo.toml"),&format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2021'\n[features]\nsync=[]\n"));
            project.put(&format!("{name}/src/lib.rs"), "pub fn run() {}\n");
        }
        project.put(
            "api/src/lib.rs",
            r#"#[cfg(feature = "sync")]
pub fn run() {
    let v = String::new();
    handle(v);
    println!("{v}");
}
fn handle(v: String) {println!("{v}");}
"#,
        );
        project
    }
    fn put(&self, file: &str, body: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap()
    }
    fn invoke(&self) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.current_dir(&self.0)
            .env("XDG_STATE_HOME", self.0.with_extension("state"))
            .env("CARGO_NET_OFFLINE", "true")
            .env("NO_COLOR", "1")
            .env("COLUMNS", "120");
        cmd
    }
    fn run(&self, args: &[&str], status: i32) -> Output {
        let out = self.invoke().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(status), "{args:?} {out:?}");
        out
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        let _ = fs::remove_dir_all(self.0.with_extension("state"));
    }
}
fn text(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap()
}

#[test]
fn command_help_needs_no_manifest_and_matches_cargo_dispatch() {
    let root = support::temp_dir("help");
    let path = std::env::join_paths(
        std::iter::once(Path::new(BIN).parent().unwrap().to_owned())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |cmd: &str, args: &[&str]| {
        let out = Command::new(cmd)
            .current_dir(&root)
            .env("PATH", &path)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        text(out.stdout).replace("\r\n", "\n")
    };
    let top = run(BIN, &["--help"]);
    assert_eq!(top, run(BIN, &["help"]));
    assert_eq!(top, run("cargo", &["help", "borrowmap"]));
    for cmd in [
        "check",
        "show",
        "apply",
        "undo",
        "audit",
        "report",
        "completions",
        "cache",
        "clean",
    ] {
        assert_eq!(run(BIN, &[cmd, "-h"]), run(BIN, &["help", cmd]));
        assert_eq!(run(BIN, &["--help", cmd]), run(BIN, &["help", cmd]));
    }
    assert!(run(BIN, &["help", "tests"]).contains("doctests"));
    assert!(run(BIN, &["help", "tui"]).contains("Read first"));
    assert!(run(BIN, &["help", "filters"]).contains("same alternative"));
    for shell in ["zsh", "bash"] {
        let script = run("cargo", &["borrowmap", "completions", shell]);
        assert!(script.contains("_borrowmap_candidates"));
        assert_eq!(script, run(BIN, &["completions", shell]));
    }
    let profiles = run(BIN, &["help", "profiles"]);
    for line in [
        "[workspace.metadata.borrowmap.profiles.ci]",
        r#"bm-check = "borrowmap --profile ci --open --verify-tests""#,
    ] {
        assert!(profiles.contains(line));
        assert!(include_str!("../README.md").contains(line));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn completions_and_misplaced_report_do_not_start_analysis() {
    let p = Project::new();
    for args in [
        vec!["completions", "bad"],
        vec!["completions", "bash", "--open"],
    ] {
        assert!(p.run(&args, 2).stdout.is_empty());
    }
    for option in ["--report", "--report=abc"] {
        let message = text(p.run(&[option], 2).stderr);
        assert!(message.contains("--open") && message.contains("--report ID"));
        assert!(!message.contains("Did you mean"));
    }
    assert!(!p.0.join("target").exists());
}

#[cfg(unix)]
#[test]
fn shell_completion_respects_subcommand_context_and_preserves_cargo() {
    let p = Project::new();
    for (shell, script) in [
        (
            "bash",
            r#"
          previous() { COMPREPLY=(build); }
          complete -F previous cargo
          source ./completion
          source ./completion
          suggest() {
              COMP_WORDS=(cargo "$@")
              COMP_CWORD=$(($#))
              _borrowmap_bash
              echo "${COMPREPLY[*]}"
          }
          [[ $(suggest borrowmap --test-scope=af) == --test-scope=affected ]] || exit 15
          [[ $(suggest borrowmap un) == undo ]] || exit 1
          [[ $(suggest borrowmap apply --dr) == --dry-run ]] || exit 2
          [[ -z $(suggest borrowmap show --dr) ]] || exit 3
          [[ $(suggest borrowmap --verify-tests --test-scope af) == affected ]] || exit 4
          [[ $(suggest borrowmap --veri) == --verify-tests ]] || exit 5
          [[ $(suggest bu) == build ]] || exit 6
          [[ $(suggest borrowmap rep) == *report* ]] || exit 7
          [[ $(suggest borrowmap audit --tu) == *--tui* ]] || exit 8
          [[ $(suggest borrowmap report --red) == *--redacted* ]] || exit 9
          [[ $(suggest borrowmap show --fi) == *--filter* ]] || exit 10
          [[ $(suggest borrowmap show 1 --tu) != *--tui* ]] || exit 11
          [[ $(suggest borrowmap -p undo --veri) == *--verify-tests* ]] || exit 12
          [[ $(suggest borrowmap help fil) == *filters* ]] || exit 13
          [[ $(suggest borrowmap -- --tes) == *--tests* ]] || exit 14
          [[ $(suggest borrowmap cache st) == status ]] || exit 16
          [[ $(suggest borrowmap clean --dr) == --dry-run ]] || exit 17
          [[ $(suggest borrowmap audit --low) == --low-storage ]] || exit 18
        "#,
        ),
        (
            "zsh",
            r#"
          autoload -Uz compinit
          compinit -D
          previous() { echo build; }
          compdef previous cargo
          source ./completion
          source ./completion
          compadd() { shift; print -l -- "$@"; }
          suggest() {
              local -a words=(cargo "$@")
              local CURRENT=$#words PREFIX=${words[-1]}
              _borrowmap_cargo
          }
          [[ $(suggest borrowmap un) == *undo* ]] || exit 1
          [[ $(suggest borrowmap undo --fo) == *--forget* ]] || exit 2
          [[ $(suggest borrowmap apply --fo) != *--forget* ]] || exit 3
          [[ $(suggest borrowmap --verify-tests --test-scope af) == *affected* ]] || exit 4
          [[ $(suggest borrowmap --veri) == *--verify-tests* ]] || exit 5
          [[ $(suggest bu) == build ]] || exit 6
          [[ $(suggest borrowmap rep) == *report* ]] || exit 7
          [[ $(suggest borrowmap audit --tu) == *--tui* ]] || exit 8
          [[ $(suggest borrowmap report --red) == *--redacted* ]] || exit 9
          [[ $(suggest borrowmap show --fi) == *--filter* ]] || exit 10
          [[ $(suggest borrowmap show 1 --tu) != *--tui* ]] || exit 11
          [[ $(suggest borrowmap -p undo --veri) == *--verify-tests* ]] || exit 12
          [[ $(suggest borrowmap help fil) == *filters* ]] || exit 13
          [[ $(suggest borrowmap -- --tes) == *--tests* ]] || exit 14
          [[ $(suggest borrowmap cache st) == *status* ]] || exit 16
          [[ $(suggest borrowmap clean --dr) == *--dry-run* ]] || exit 17
          [[ $(suggest borrowmap audit --low) == *--low-storage* ]] || exit 18
        "#,
        ),
    ] {
        p.put(
            "completion",
            &text(p.run(&["completions", shell], 0).stdout),
        );
        let out = Command::new(shell)
            .current_dir(&p.0)
            .args(["-c", script])
            .output();
        if matches!(&out, Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            eprintln!("Skipping unavailable {shell}");
            continue;
        }
        let out = out.unwrap();
        assert!(out.status.success(), "{shell} {out:?}");
    }
}

#[test]
fn scope_profiles_summary_and_quiet_formats() {
    let p = Project::new();
    let clean = text(p.run(&[], 0).stdout);
    for s in [
        "Checking api",
        "1 of 2 members",
        "Outside the selection · client",
        "Inactive features · sync",
        "-F sync",
    ] {
        assert!(clean.contains(s), "{s} {clean}");
    }
    let summary = text(p.run(&["--profile", "ci", "--summary"], 1).stdout);
    for s in [
        "Profile ci · cargo check --workspace -F api/sync",
        "api · E0382",
        "api/src/lib.rs",
        "cargo borrowmap",
    ] {
        assert!(summary.contains(s), "{s} {summary}");
    }
    assert!(!summary.contains("--- a/"));
    let short = text(p.run(&["--profile=ci", "--format=short"], 1).stdout);
    assert_eq!(short.lines().count(), 1);
    assert!(short.contains("E0382"));
    let result: Value = serde_json::from_slice(
        &p.run(
            &[
                "--profile",
                "ci",
                "--no-default-features",
                "-pclient",
                "--json",
            ],
            0,
        )
        .stdout,
    )
    .unwrap();
    assert_eq!(result["invocation"]["tests"], false);
    assert_eq!(result["selection"]["selected"][0], "client");
    assert_eq!(result["selection"]["features"], "no default features");
    assert!(text(p.run(&["--profile", "absent"], 2).stderr).contains("Available profiles"));
    assert!(text(p.run(&["--profile", "invalid"], 2).stderr).contains("not allowed"));
    for (typo, expected) in [("aply", "apply"), ("--verfy-tests", "--verify-tests")] {
        assert!(text(p.run(&[typo], 2).stderr).contains(&format!("Did you mean {expected}?")));
    }
}

#[test]
fn withheld_edits_get_a_next_step_in_each_text_format() {
    let p = Project::new();
    p.put(
        "api/src/lib.rs",
        r#"
pub fn size(s:String) -> usize { let _saved=s; s.len() }
#[test] fn check_contract() { assert_eq!(size("ok".into()), 3); }
"#,
    );
    for format in [Some("--summary"), Some("--format=short"), None] {
        let mut args = vec!["--verify-tests"];
        args.extend(format);
        let output = text(p.run(&args, 1).stdout);
        assert!(
            output.contains("Review r1 manually."),
            "{format:?} {output}"
        );
        assert!(output.contains("check_contract"), "{format:?} {output}");
        assert!(
            !output.contains("cargo borrowmap apply "),
            "{format:?} {output}"
        );
        if format == Some("--format=short") {
            assert_eq!(output.lines().count(), 1);
            assert!(output.contains("show r1 --report"), "{output}");
        }
    }
}

#[test]
fn releases_distinguish_compiling_test_targets_from_running_tests() {
    let p = Project::new();
    p.put(
        "api/src/lib.rs",
        "#[test] fn fail(){panic!(\"should not run silently\");}\n",
    );
    let check = p.run(&["--json", "--", "--tests"], 0);
    let r: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert!(r["tests"].is_null());
    // Only the full-screen review runs tests unasked. A script gets none
    // unless it asks, with or without the opt-out spelled out.
    for flags in [vec!["--json"], vec!["--json", "--no-tests"]] {
        let quiet = p.run(&flags, 0);
        let r: Value = serde_json::from_slice(&quiet.stdout).unwrap();
        assert!(r["tests"].is_null(), "{flags:?}");
        assert_eq!(r["invocation"]["tests"], false, "{flags:?}");
    }
    let deprecated = p.run(&["--tests"], 0);
    assert!(text(deprecated.stderr).contains("deprecated"));
    let output = text(deprecated.stdout);
    assert!(
        output.contains("1 failed") && output.contains("Exit 0"),
        "{output}"
    );
}

#[cfg(unix)]
#[test]
fn suggested_commands_work_from_outside_and_launcher_failures_preserve_results() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    let outside = support::temp_dir("outside");
    let launcher = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let path = outside.join(launcher);
    fs::write(&path, "#!/bin/sh\nexit 3\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let env = std::env::join_paths(
        [outside.clone(), Path::new(BIN).parent().unwrap().to_owned()]
            .into_iter()
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |cmd: &mut Command| {
        cmd.current_dir(&outside)
            .env("PATH", &env)
            .env("CARGO_NET_OFFLINE", "true")
            .env("XDG_STATE_HOME", outside.join("state"))
            .env("COLUMNS", "120")
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    };
    let output = run(p
        .invoke()
        .args(["--open", "--profile", "ci", "--manifest-path"])
        .arg(p.0.join("Cargo.toml")));
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let message = text(output.stderr);
    assert!(
        message.contains("Open the saved report manually at") && message.contains(launcher),
        "{message}"
    );
    let screen = text(output.stdout);
    for op in ["show", "apply"] {
        let line = screen
            .lines()
            .map(str::trim)
            .find(|s| s.starts_with(&format!("cargo borrowmap {op} ")))
            .unwrap();
        assert!(line.contains("--manifest-path"));
        let out = run(Command::new("sh").args(["-c", line]));
        assert!(out.status.success(), "{out:?} {line}");
        if op == "apply" {
            let confirmation = text(out.stdout);
            let undo = confirmation
                .lines()
                .find_map(|s| s.strip_prefix("Undo with "))
                .unwrap();
            let out = run(Command::new("sh").args(["-c", undo]));
            assert!(out.status.success(), "{out:?}");
        }
    }
    fs::remove_dir_all(outside).unwrap();
}

#[test]
fn report_staging_error_keeps_prior_html_json_and_receipt() {
    let p = Project::new();
    p.run(&["--profile", "ci", "--html"], 1);
    let dir = p.0.join("target/borrowmap");
    let page = fs::read(dir.join("index.html")).unwrap();
    let data = fs::read(dir.join("latest.json")).unwrap();
    let snapshot: Value = serde_json::from_slice(&data).unwrap();
    let id = snapshot["report_id"].as_str().unwrap();
    // An editor or file sync utility got in the way after the two local
    // destinations became writable. No partial report may replace them.
    let state = p.0.with_extension("state").join("borrowmap");
    let receipt = fs::read_dir(&state)
        .unwrap()
        .flatten()
        .find(|f| f.path().extension().is_none())
        .unwrap()
        .path();
    let temp = state.join("held");
    fs::rename(&receipt, &temp).unwrap();
    fs::create_dir(&receipt).unwrap();
    p.run(&[], 2);
    assert_eq!(fs::read(dir.join("index.html")).unwrap(), page);
    assert_eq!(fs::read(dir.join("latest.json")).unwrap(), data);
    fs::remove_dir(&receipt).unwrap();
    fs::rename(temp, receipt).unwrap();
    p.run(&["show", "1", "--report", id], 0);
}

#[test]
fn no_external_state_directory_means_a_read_only_report() {
    let p = Project::new();
    let output = p
        .invoke()
        .env("XDG_STATE_HOME", p.0.join("no-receipts-here"))
        .args(["--profile", "ci"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let printed = text(output.stdout);
    assert!(text(output.stderr).contains("Read-only report"));
    assert!(printed.contains("Read only"));
    assert!(!printed.contains("cargo borrowmap apply") && !printed.contains("Can apply"));
    let report: Value =
        serde_json::from_slice(&fs::read(p.0.join("target/borrowmap/latest.json")).unwrap())
            .unwrap();
    assert_eq!(report["application"]["state"], "unavailable");
    assert!(!p.0.join("no-receipts-here").exists());
    p.run(&["apply", "1"], 2);
}

#[cfg(unix)]
#[test]
fn an_aliased_state_parent_does_not_create_workspace_inputs() {
    let p = Project::new();
    let link = p.0.with_extension("alias");
    std::os::unix::fs::symlink(&p.0, &link).unwrap();
    let output = p
        .invoke()
        .env("XDG_STATE_HOME", link.join("missing/state"))
        .output()
        .unwrap();
    fs::remove_file(link).unwrap();
    assert!(output.status.success());
    assert!(text(output.stderr).contains("Use a state directory outside"));
    assert!(!p.0.join("missing").exists());
}

#[test]
fn incompatible_or_misplaced_switches_do_not_touch_a_project() {
    let p = Project::new();
    for flags in [
        vec!["--tui"], // stdin and stdout are pipes
        vec!["--tui", "--plain"],
        vec!["--tui", "--html"],
        vec!["--tui", "--summary"],
        vec!["--plain", "--json"],
        vec!["--json", "--tui"],
        vec!["--dry-run"],
        vec!["--forget"],
        vec!["--filter", "abc"],
        vec!["--redacted"],
        vec!["show", "1", "--tui"],
        vec!["show", "--filter"],
        vec!["show", "--verify-tests"],
        vec!["show", "--no-tests"],
        vec!["report", "--open", "--html"],
        vec!["report", "--workspace"],
        vec!["report", "--verify-tests"],
        vec!["report", "--no-tests"],
        vec!["--no-tests", "--verify-tests"],
        vec!["--no-tests", "--unit-only"],
        vec!["--no-tests", "--test-scope", "affected"],
        vec!["--no-tests", "--test-timeout", "60"],
        vec!["audit", "--gaps"],
        vec!["apply", "1", "--plain"],
    ] {
        let out = p.run(&flags, 2);
        assert!(out.stdout.is_empty(), "{flags:?}");
        assert!(!text(out.stderr).contains('\x1b'));
        assert!(!p.0.join("target").exists(), "{flags:?}");
    }
}

#[test]
fn saved_views_are_offline_and_html_is_optional_and_replaced() {
    let p = Project::new();
    p.run(&["--profile", "ci", "--plain"], 1);
    let dir = p.0.join("target/borrowmap");
    let latest = dir.join("latest.json");
    let contents = fs::read(&latest).unwrap();
    let v: Value = serde_json::from_slice(&contents).unwrap();
    let id = v["report_id"].as_str().unwrap();
    let path = dir.join("index.html");
    let filtered = dir.join("filtered.html");
    let small = dir.join("redacted.html");
    assert!(!path.exists());
    let report = text(p.run(&["show", "--report", id], 0).stdout);
    assert!(report.contains("Saved report") && report.contains("no checks ran"));
    let selected = text(
        p.run(&["show", "--plain", "--filter", "error:E0382"], 0)
            .stdout,
    );
    assert!(
        selected.contains("Filtered") && selected.contains("E0382"),
        "{selected}"
    );
    let empty = text(
        p.run(&["show", "--plain", "--filter", "error:E0502"], 0)
            .stdout,
    );
    assert!(
        empty.contains("0 of 1") && !empty.contains("check passed"),
        "{empty}"
    );
    p.run(&["report", "--html"], 0);
    p.run(&["report", "--filter", "error:E0382", "--html"], 0);
    p.run(&["report", "--redacted", "--html"], 0);
    assert!(fs::read_to_string(&path).unwrap().contains(id));
    let subset = fs::read_to_string(&filtered).unwrap();
    assert!(subset.contains("\"matches\":1") && subset.contains("\"query\":\"error:E0382\""));
    let safe = fs::read_to_string(&small).unwrap();
    assert!(safe.contains("Redacted snapshot"));
    for secret in [
        id,
        "src/lib.rs",
        "client",
        "handle(",
        "<script",
        "cargo borrowmap",
        "api/sync",
    ] {
        assert!(!safe.contains(secret), "{secret}");
    }
    assert_eq!(contents, fs::read(&latest).unwrap());
    p.run(&["show", "--filter", "allocation:none"], 2);
    p.run(&["report", "--html", "--filter", "testz:passed"], 2);
    assert_eq!(subset, fs::read_to_string(&filtered).unwrap());
    p.run(&["apply", "1", "--report", id], 0);
    for file in [&path, &small, &filtered] {
        assert!(!file.exists(), "{file:?}");
    }
    p.run(&["report", "--html"], 0);
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("\"state\":\"applied\""));
    p.run(&["undo", "--report", id], 0);
    assert!(!path.exists());
    p.run(&["report", "--html"], 0);
    p.run(&["--plain"], 0);
    assert!(!path.exists());
    p.run(&["show", "--report", id], 2);
}

#[test]
fn new_cargo_inputs_block_apply_and_turn_previous_evidence_read_only() {
    let p = Project::new();
    p.run(&["--profile", "ci"], 1);
    let before = fs::read(p.0.join("api/src/lib.rs")).unwrap();
    p.put("api/src/bin/also_uses_run.rs", "fn main() { api::run() }");
    assert!(text(p.run(&["show"], 0).stdout).contains("read only"));
    assert!(text(p.run(&["apply", "1"], 2).stderr).contains("Stale analysis"));
    assert_eq!(fs::read(p.0.join("api/src/lib.rs")).unwrap(), before);
    fs::remove_file(p.0.join("api/src/bin/also_uses_run.rs")).unwrap();
    p.run(&["apply", "--dry-run", "1"], 0);
}
