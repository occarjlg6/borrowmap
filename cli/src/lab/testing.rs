//! Optional second judge. Run each selected package's tests in the same scratch
//! tree as the compiler check. Never interpret a build failure as a passing suite.
use super::{Candidate, Lab, Result};
use cargo_borrowmap::list;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

fn validate_scope(flags: &[String], selected: &[String], meta: &Value) -> Result<()> {
    // Cargo also accepts patterns and version-qualified package IDs. The
    // per-package runner must not turn a glob exclusion into a broader run.
    let ids = list(&meta["workspace_members"]);
    let members = list(&meta["packages"])
        .iter()
        .filter(|p| ids.contains(&p["id"]))
        .filter_map(|p| p["name"].as_str())
        .collect::<BTreeSet<_>>();
    for (i, flag) in flags.iter().enumerate() {
        let excluded = if flag == "--exclude" {
            flags.get(i + 1).map(String::as_str)
        } else {
            flag.strip_prefix("--exclude=")
        };
        if excluded.is_some_and(|s| !members.contains(s) || selected.iter().any(|p| p == s)) {
            return Err("Use exact workspace package names with --tests and --exclude.".into());
        }
    }
    if selected.is_empty() || selected.iter().any(|s| !members.contains(s.as_str())) {
        return Err("Use exact workspace package names with --tests and --package.".into());
    }
    Ok(())
}

fn test_args<'a>(flags: &'a [String], package: &'a str) -> Vec<&'a str> {
    let mut args = vec!["test", "--no-fail-fast", "-p", package];
    let mut it = flags.iter().map(String::as_str);
    while let Some(arg) = it.next() {
        // The driver resolved workspace membership and exclusions. Ask Cargo
        // about one package at a time so an unrelated failure cannot mask it.
        match arg {
            "-p" | "--package" | "--exclude" => {
                it.next();
            }
            "--workspace" | "--all" | "--keep-going" | "--quiet" | "-q" => {}
            s if s.starts_with("-p")
                || s.starts_with("--package=")
                || s.starts_with("--exclude=") => {}
            _ => args.push(arg),
        }
    }
    args
}

#[derive(Default)]
struct Suite {
    passing: BTreeSet<String>,
    failures: BTreeSet<String>,
    errors: Vec<String>,
    skipped: Vec<String>,
    ignored: usize,
}

impl Suite {
    fn record(&mut self, package: &str, text: &str, error: &str, ok: bool) {
        let mut results = Vec::new();
        let mut counts = BTreeMap::new();
        let mut totals = (0usize, 0usize);
        let mut summaries = 0;
        let mut capturing = false;
        let mut target = 0;
        for line in text.lines() {
            if line.starts_with("running ") && (line.ends_with(" tests") || line.ends_with(" test"))
            {
                target += 1;
                capturing = true;
            } else if line == "failures:" {
                capturing = false;
            } else if let Some(summary) = line.strip_prefix("test result: ") {
                capturing = false;
                if let Some((_, numbers)) = summary.split_once(". ") {
                    for field in numbers.split(';') {
                        let Some((n, kind)) = field.trim().split_once(' ') else {
                            continue;
                        };
                        let Ok(n) = n.parse::<usize>() else { continue };
                        match kind {
                            "passed" => {
                                summaries += 1;
                                totals.0 = totals.0.saturating_add(n);
                            }
                            "failed" => totals.1 = totals.1.saturating_add(n),
                            "ignored" => self.ignored = self.ignored.saturating_add(n),
                            _ => {}
                        }
                    }
                }
            } else if capturing {
                let Some((name, status)) = line
                    .strip_prefix("test ")
                    .and_then(|s| s.rsplit_once(" ... "))
                else {
                    continue;
                };
                if matches!(status, "ok" | "FAILED") {
                    results.push((target, name, status));
                    *counts.entry(name).or_insert(0usize) += 1;
                }
            }
        }
        let mut observed = (0, 0);
        for (target, name, status) in results {
            let id = if counts[name] > 1 {
                format!("{package}::{name} [target {target}]")
            } else {
                format!("{package}::{name}")
            };
            if status == "ok" {
                observed.0 += 1;
                self.passing.insert(id);
            } else {
                observed.1 += 1;
                self.failures.insert(id);
            }
        }
        if target == 0
            || summaries != target
            || totals != observed
            || ok != (observed.1 == 0)
            || (!ok
                && (error.contains("could not compile ")
                    || error.contains("didn't exit successfully")))
        {
            let reason = error
                .lines()
                .rev()
                .find(|line| line.starts_with("error"))
                .unwrap_or("incomplete test output");
            self.errors.push(format!(
                "{package}: {}",
                reason.chars().take(400).collect::<String>()
            ));
        }
    }

    fn finish(self) -> Value {
        let mut summary = format!(
            "{} passed · {} failed",
            self.passing.len(),
            self.failures.len()
        );
        if self.passing.is_empty() && self.failures.is_empty() {
            summary = if self.skipped.is_empty() && self.errors.is_empty() {
                "No tests ran · no behavioral coverage".into()
            } else {
                "No test results".into()
            };
        }
        if self.ignored > 0 {
            summary.push_str(&format!(" · {} ignored", self.ignored));
        }
        if !self.skipped.is_empty() {
            summary.push_str(&format!(" · skipped {}", self.skipped.join(", ")));
        }
        if !self.errors.is_empty() {
            summary.push_str(" · incomplete");
        }
        json!({"summary":summary,"passed":self.passing.len(),"passing":self.passing,
            "failures":self.failures,"skipped":self.skipped,"ignored":self.ignored,
            "errors":self.errors,"incomplete":!self.errors.is_empty(),
            "unsuccessful":!self.errors.is_empty() || !self.failures.is_empty() || !self.skipped.is_empty()})
    }
}

pub(super) fn run(
    ctx: &mut Lab<'_>,
    candidate: Option<&Candidate>,
    skipped: &BTreeSet<String>,
    selected: &[String],
) -> Result<Value> {
    validate_scope(&ctx.opt.flags, selected, ctx.meta)?;
    let mut suite = Suite::default();
    for package in selected.iter().collect::<BTreeSet<_>>() {
        if skipped.contains(package) {
            suite.skipped.push(package.clone());
            continue;
        }
        let args = test_args(&ctx.opt.flags, package);
        let now = Instant::now();
        let mut command = crate::cargo(ctx.cwd);
        command
            .args(&args)
            .env("CARGO_TARGET_DIR", ctx.scratch.join("target"));
        let out = crate::terminal::run_command(
            &mut command,
            &format!("Run tests in {package}"),
            ctx.opt.json || ctx.opt.short,
        )
        .map_err(|e| format!("Cannot run cargo test ({e})"))?;
        let ok = out.status.success();
        ctx.trace.push(json!({"command":format!("cargo {}",args.join(" ")),
            "purpose":candidate.map_or("Tests before edits".to_owned(),|c|format!("Test {}",c.title)),
            "ms":now.elapsed().as_millis(),"ok":ok}));
        suite.record(
            package,
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
            ok,
        );
    }
    Ok(suite.finish())
}

pub(super) fn delta(before: &Value, after: &Value) -> Value {
    let previous = list(&before["failures"]);
    let current = list(&after["failures"]);
    json!({"passed":after["passed"],"ignored":after["ignored"],"before":before["summary"],"after":after["summary"],
        "new_failures":current.iter().filter(|n|!previous.contains(n)).count(),
        "newly_passing":previous.iter().filter(|n|list(&after["passing"]).contains(n)).count(),
        "incomplete":before["incomplete"]==true || after["incomplete"]==true,
        "before_failures":previous,"after_failures":current,
        "before_skipped":before["skipped"],"after_skipped":after["skipped"],
        "errors":after["errors"]})
}

pub(super) fn label(delta: &Value) -> String {
    let n = delta["new_failures"].as_u64().unwrap_or(0);
    if n > 0 {
        format!("{n} new test failure{}", if n == 1 { "" } else { "s" })
    } else if delta["incomplete"] == true {
        "tests incomplete".into()
    } else if !list(&delta["after_failures"]).is_empty() {
        "existing failures".into()
    } else if delta["passed"] == 0 {
        "no tests ran".into()
    } else {
        "tests ok".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_harnesses_and_skip_captured_diagnostics() {
        let text="running 1 test\ntest smoke ... FAILED\nfailures:\ntest from_log ... ok\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured\n";
        let mut before = Suite::default();
        before.record("sample", &text.repeat(2), "error: test failed", false);
        let before = before.finish();
        assert_eq!(list(&before["failures"]).len(), 2);
        assert_eq!(before["passed"], 0);
        assert_eq!(before["incomplete"], false);
        let mut after = Suite::default();
        after.record(
            "sample",
            &text
                .repeat(2)
                .replacen("smoke ... FAILED", "smoke ... ok", 1)
                .replacen("0 passed; 1 failed", "1 passed; 0 failed", 1),
            "",
            false,
        );
        let results = delta(&before, &after.finish());
        assert_eq!(results["newly_passing"], 1);
        assert_eq!(results["new_failures"], 0);
    }
    #[test]
    fn unsupported_harness_or_compile_error_is_incomplete() {
        for (text, ok) in [
            ("", true),
            ("running 1 test\ntest name ... ok", false),
            (
                "running 0 tests\ntest result: ok. 0 passed; 0 failed\nrunning 1 test",
                true,
            ),
        ] {
            let mut tests = Suite::default();
            tests.record("pkg", text, "error: could not compile pkg", ok);
            assert_eq!(tests.finish()["incomplete"], true);
        }
    }
    #[test]
    fn never_broaden_an_exclusion() {
        let meta = json!({"packages":[{"name":"web","id":"a"},{"name":"worker","id":"b"},{"name":"dependency","id":"c"}],
            "workspace_members":["a","b"]});
        let selected = vec!["web".into()];
        let flags = vec!["--workspace".into(), "--exclude".into(), "worker".into()];
        assert!(validate_scope(&flags, &selected, &meta).is_ok());
        assert!(validate_scope(&flags, &["worker".into()], &meta).is_err());
        assert!(validate_scope(&["--exclude=wo*".into()], &selected, &meta).is_err());
        assert!(validate_scope(&[], &["dependency".into()], &meta).is_err());
        assert!(validate_scope(&[], &[], &meta).is_err());
    }
    #[test]
    fn retains_requested_features_and_targets() {
        let flags="--workspace --exclude ui -p server -pclient --offline --features tls --target abc --locked --quiet";
        let flags = flags
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        assert_eq!(
            test_args(&flags, "client"),
            [
                "test",
                "--no-fail-fast",
                "-p",
                "client",
                "--offline",
                "--features",
                "tls",
                "--target",
                "abc",
                "--locked"
            ]
        );
    }
}
