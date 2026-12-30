//! Match Cargo's executable paths to its JSON artifacts. Do not assign a test
//! to a package by the order in which the scheduler happened to run it.
use super::*;
use std::path::Path;

#[derive(Clone, Debug)]
struct Target {
    package: String,
    kind: &'static str,
    name: String,
    file: String,
}

fn custom_harness(pkg: &Value, target: &Value) -> bool {
    // cargo metadata reports "test", but not the manifest's "harness" key.
    let Ok(toml) = std::fs::read_to_string(name(&pkg["manifest_path"])) else {
        return false;
    };
    let Ok(doc) = toml_edit::Document::parse(&toml) else {
        return false;
    };
    let off = |t: &toml_edit::Table| t.get("harness").and_then(|v| v.as_bool()) == Some(false);
    let kind = name(&target["kind"][0]);
    if matches!(kind, "bin" | "test" | "example" | "bench") {
        doc.get(kind)
            .and_then(|v| v.as_array_of_tables())
            .is_some_and(|tables| {
                tables.iter().any(|t| {
                    t.get("name").and_then(|v| v.as_str()) == target["name"].as_str() && off(t)
                })
            })
    } else {
        doc.get("lib").and_then(|v| v.as_table()).is_some_and(off)
    }
}

impl Target {
    fn new(root: &Path, pkg: &Value, t: &Value, doc: bool) -> Self {
        let path = Path::new(name(&t["src_path"]));
        let kind = if doc {
            "doc"
        } else if custom_harness(pkg, t) {
            "custom"
        } else {
            match name(&t["kind"][0]) {
                "test" => "integration",
                "bench" => "bench",
                "example" => "example",
                _ => "unit",
            }
        };
        Self {
            package: name(&pkg["name"]).to_string(),
            kind,
            name: name(&t["name"]).to_owned(),
            file: path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/"),
        }
    }

    fn result(&self, test: &str) -> Value {
        let id = format!(
            "{}::{test} [{} {} · {}]",
            self.package, self.kind, self.file, self.name
        );
        json!({"id":id,"name":test,"kind":self.kind,"package":self.package,"file":self.file,"target":self.name})
    }
}

#[derive(Default)]
struct Counts {
    passed: usize,
    failed: usize,
    ignored: usize,
}

impl Counts {
    fn json(&self) -> Value {
        json!({"passed":self.passed,"failed":self.failed,"ignored":self.ignored})
    }
}

/// A rustdoc invocation can contain several harnesses, e.g. merged tests
/// and separate compile_fail examples in Rust 2024. Verify every summary.
#[derive(Default)]
struct Harness {
    counts: Counts,
    running: Option<usize>,
    summaries: usize,
    results: Vec<(String, &'static str)>,
    capturing: bool,
    invalid: bool,
    aborted: bool,
}

impl Harness {
    fn line(&mut self, line: &str) {
        if let Some(n) = line
            .strip_prefix("running ")
            .and_then(|s| s.strip_suffix(" tests").or_else(|| s.strip_suffix(" test")))
            .and_then(|n| n.parse::<usize>().ok())
        {
            self.invalid |= self.running.replace(n).is_some();
            self.capturing = true;
        } else if line == "failures:" || line == "successes:" {
            self.capturing = false;
        } else if let Some(summary) = line.strip_prefix("test result: ") {
            self.capturing = false;
            self.summaries += 1;
            let fields: BTreeMap<_, _> = summary
                .split_once(". ")
                .into_iter()
                .flat_map(|(_, s)| s.split(';'))
                .filter_map(|s| s.trim().split_once(' '))
                .filter_map(|(n, k)| Some((k, n.parse::<usize>().ok()?)))
                .collect();
            let (Some(passed), Some(failed), Some(ignored)) = (
                fields.get("passed"),
                fields.get("failed"),
                fields.get("ignored"),
            ) else {
                self.invalid = true;
                return;
            };
            // Missing or unparsed status lines can never turn into success.
            let (Some(p), Some(f), Some(i)) = (
                self.counts.passed.checked_add(*passed),
                self.counts.failed.checked_add(*failed),
                self.counts.ignored.checked_add(*ignored),
            ) else {
                self.invalid = true;
                return;
            };
            self.counts = Counts {
                passed: p,
                failed: f,
                ignored: i,
            };
            self.invalid |= self.running.take()
                != passed
                    .checked_add(*failed)
                    .and_then(|n| n.checked_add(*ignored))
                || fields.get("filtered out").is_some_and(|n| *n != 0);
        } else if self.capturing {
            if let Some((test, s)) = line
                .strip_prefix("test ")
                .and_then(|s| s.rsplit_once(" ... "))
            {
                let status = match s {
                    "ok" => "ok",
                    "FAILED" => "failed",
                    _ if s == "ignored" || s.starts_with("ignored,") => "ignored",
                    _ => return,
                };
                self.results.push((test.to_owned(), status));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Suite {
    active_features: BTreeMap<String, BTreeSet<String>>,
    passing: BTreeSet<String>,
    failures: BTreeMap<String, Value>,
    ignored: BTreeSet<String>,
    kinds: BTreeMap<&'static str, Counts>,
    targets: Vec<Value>,
    custom: BTreeSet<String>,
    pub(super) errors: Vec<String>,
    pub(super) notes: Vec<String>,
    pub(super) skipped: BTreeSet<String>,
    pub(super) selected: BTreeSet<String>,
    pub(super) ran: BTreeSet<String>,
    pub(super) exercised: BTreeSet<String>,
    pub(super) timed_out: bool,
    pub(super) doc_requested: bool,
}

impl Suite {
    fn add(&mut self, t: Target, h: Harness) {
        self.ran.insert(t.package.clone());
        let kind = self.kinds.entry(t.kind).or_default();
        let mut totals = Counts::default();
        for (test, status) in h.results {
            let item = t.result(&test);
            let id = name(&item["id"]).to_owned();
            let unique = match status {
                "ok" => {
                    totals.passed += 1;
                    self.passing.insert(id)
                }
                "failed" => {
                    totals.failed += 1;
                    self.failures.insert(id, item).is_none()
                }
                _ => {
                    totals.ignored += 1;
                    self.ignored.insert(id)
                }
            };
            if !unique {
                self.errors
                    .push(format!("Ambiguous test identity in {} ({test})", t.file));
            }
        }
        let custom = t.kind == "custom" && h.summaries == 0 && h.running.is_none();
        if h.aborted {
            self.errors.push(format!(
                "Test target exited unsuccessfully without a complete result for {} ({})",
                t.package, t.file
            ));
        } else if custom {
            self.custom.insert(format!("{} · {}", t.package, t.file));
        }
        if !custom
            && (h.invalid
                || h.summaries == 0
                || h.running.is_some()
                || totals.passed != h.counts.passed
                || totals.failed != h.counts.failed
                || totals.ignored != h.counts.ignored)
        {
            self.errors.push(format!(
                "Incomplete test output for {} ({})",
                t.package, t.file
            ));
        }
        // A successful empty libtest target (or only ignored cases) is
        // not evidence that any case exercised this package.
        if (custom && !h.aborted) || totals.passed > 0 || totals.failed > 0 {
            self.exercised.insert(t.package.clone());
        }
        kind.passed += totals.passed;
        kind.failed += totals.failed;
        kind.ignored += totals.ignored;
        self.targets.push(json!({"package":t.package,"kind":t.kind,"target":t.name,"file":t.file,
            "passed":totals.passed,"failed":totals.failed,"ignored":totals.ignored,"custom_unparsed":custom}));
    }

    pub(super) fn record(
        &mut self,
        root: &Path,
        meta: &Value,
        members: &BTreeSet<String>,
        text: &str,
        ok: bool,
    ) {
        let start_failures = self.failures.len();
        let start_targets = self.targets.len();
        let mut active: Option<(Target, Harness)> = None;
        let mut executables = BTreeMap::new();
        let mut docs: BTreeMap<String, Vec<Target>> = BTreeMap::new();
        let pkgs = list(&meta["packages"])
            .iter()
            .filter(|p| members.contains(name(&p["name"])))
            .collect::<Vec<_>>();
        for pkg in &pkgs {
            for target in list(&pkg["targets"])
                .iter()
                .filter(|t| t["doctest"] == true)
            {
                docs.entry(name(&target["name"]).replace('-', "_"))
                    .or_default()
                    .push(Target::new(root, pkg, target, true));
            }
        }
        let mut build = None;
        let mut messages = vec![];
        let mut errors = vec![];
        for line in text.lines() {
            if build.is_none() && line.starts_with('{') {
                if let Ok(event) = serde_json::from_str::<Value>(line) {
                    match name(&event["reason"]) {
                        "compiler-artifact" => {
                            // Include dependencies, including members whose
                            // test executables are outside this selection.
                            if event["target"]["kind"][0] != "custom-build" {
                                if let Some(pkg) = list(&meta["packages"])
                                    .iter()
                                    .find(|p| p["id"] == event["package_id"])
                                {
                                    self.active_features
                                        .entry(name(&pkg["name"]).to_owned())
                                        .or_default()
                                        .extend(
                                            list(&event["features"])
                                                .iter()
                                                .map(|f| name(f).to_owned()),
                                        );
                                }
                            }
                            if let Some(base) = event["executable"]
                                .as_str()
                                .and_then(|p| Path::new(p).file_name())
                            {
                                if let Some(p) =
                                    pkgs.iter().find(|p| p["id"] == event["package_id"])
                                {
                                    executables.insert(
                                        base.to_string_lossy().into_owned(),
                                        Target::new(root, p, &event["target"], false),
                                    );
                                }
                            }
                        }
                        "compiler-message"
                            if event["message"]["level"] == "error"
                                && !cargo_borrowmap::closing(&event["message"]) =>
                        {
                            let m = &event["message"];
                            let loc = list(&m["spans"])
                                .iter()
                                .find(|s| s["is_primary"] == true)
                                .map_or_else(String::new, |s| {
                                    format!("{}:{} ", name(&s["file_name"]), s["line_start"])
                                });
                            messages.push(format!(
                                "{loc}{} {}",
                                name(&m["code"]["code"]),
                                name(&m["message"])
                            ));
                        }
                        "build-finished" => build = event["success"].as_bool(),
                        _ => {}
                    }
                    continue;
                }
            }
            if line.starts_with("error") {
                errors.push(line.chars().take(400).collect::<String>());
            }
            if build != Some(true) {
                continue;
            }
            // Cargo's human-readable progress headers share a single OS pipe
            // with libtest. Only trust names that match an actual artifact.
            let header = if let Some(s) = line.trim_start().strip_prefix("Running ") {
                if let Some(path) = s
                    .strip_suffix(')')
                    .and_then(|p| p.rsplit_once(" ("))
                    .map(|(_, p)| p)
                {
                    let file = path.rsplit(['\\', '/']).next().unwrap_or_default();
                    executables.get(file).cloned()
                } else {
                    None
                }
            } else if let Some(doc) = line.trim_start().strip_prefix("Doc-tests ") {
                match docs.get(&doc.trim().replace('-', "_")).map(Vec::as_slice) {
                    Some([t]) => Some(t.clone()),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(target) = header {
                if let Some((t, h)) = active.take() {
                    self.add(t, h)
                }
                active = Some((target, Harness::default()));
            } else if line.trim_start().starts_with("Doc-tests ")
                || (line.trim_start().starts_with("Running ") && line.ends_with(')'))
            {
                // In particular, never assign identically named doc targets
                // to whichever library happened to be seen last.
                self.errors.push(format!(
                    "Ambiguous Cargo test target · {}",
                    line.trim().chars().take(240).collect::<String>()
                ));
                if let Some((t, h)) = active.take() {
                    self.add(t, h)
                }
            } else if let Some((t, h)) = &mut active {
                // In a --no-fail-fast run an earlier libtest failure can
                // explain Cargo's final status while a second, harness=false
                // executable failed independently. Check the target footer.
                if !ok
                    && (line
                        .trim_start()
                        .starts_with("process didn't exit successfully")
                        || (t.kind == "custom"
                            && line.starts_with("error: test failed")
                            && h.counts.failed == 0))
                {
                    h.aborted = true;
                }
                h.line(line);
            }
        }
        if let Some((t, h)) = active.take() {
            self.add(t, h)
        }
        let failed = self.failures.len() > start_failures;
        if build != Some(true)
            || ok == failed
            || (!ok
                && errors.iter().any(|m| {
                    m.contains("didn't exit successfully")
                        || m.contains("could not compile")
                        || m.contains("process didn't exit")
                }))
        {
            if messages.is_empty() && errors.is_empty() {
                messages.push("Cargo did not finish the test run. Check the target selection and custom test harnesses.".to_owned());
            }
            self.errors
                .extend(messages.into_iter().chain(errors).take(6));
        } else if self.targets.len() == start_targets
            && text.lines().any(|l| {
                l.starts_with("running ")
                    || l.contains("test result:")
                    || l.trim_start().starts_with("Running ")
                    || l.trim_start().starts_with("Doc-tests ")
            })
        {
            self.errors
                .push("Could not match Cargo test targets to their compiler artifacts.".to_owned());
        }
    }

    pub(super) fn finish(self) -> Value {
        let mut summary = format!(
            "{} passed · {} failed",
            self.passing.len(),
            self.failures.len()
        );
        if self.passing.is_empty() && self.failures.is_empty() {
            summary = if !self.custom.is_empty() {
                "Custom harness ran · case counts unavailable".into()
            } else if self.skipped.is_empty() && self.errors.is_empty() {
                "No tests ran · no behavioral coverage".into()
            } else {
                "No test results".into()
            };
        }
        if !self.ignored.is_empty() {
            summary.push_str(&format!(" · {} ignored", self.ignored.len()));
        }
        if !self.skipped.is_empty() {
            summary.push_str(&format!(
                " · skipped {}",
                self.skipped.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if !self.errors.is_empty() {
            summary.push_str(" · incomplete")
        }
        let by_kind = ["unit", "integration", "doc", "custom", "example", "bench"]
            .into_iter()
            .map(|kind| {
                (
                    kind,
                    self.kinds
                        .get(kind)
                        .map(Counts::json)
                        .unwrap_or_else(|| Counts::default().json()),
                )
            })
            .collect::<BTreeMap<_, _>>();
        json!({"summary":summary,"active_features":self.active_features,"passed":self.passing.len(),"passing":self.passing,
            "failures":self.failures.keys().collect::<Vec<_>>(),"failure_details":self.failures.values().collect::<Vec<_>>(),
            "skipped":self.skipped,"ignored":self.ignored.len(),"ignored_tests":self.ignored,
            "by_kind":by_kind,"targets":self.targets,"custom":self.custom,
            "selected":self.selected,"ran":self.ran,"exercised":self.exercised,"notes":self.notes,"timed_out":self.timed_out,"doc_requested":self.doc_requested,
            "errors":self.errors,"incomplete":!self.errors.is_empty(),
            "unsuccessful":!self.errors.is_empty() || !self.failures.is_empty() || !self.skipped.is_empty()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn unit(file: &str) -> Target {
        Target {
            package: "sample".to_owned(),
            kind: "unit",
            name: file.to_owned(),
            file: file.to_owned(),
        }
    }
    fn harness(text: &str) -> Harness {
        let mut h = Harness::default();
        for line in text.lines() {
            h.line(line);
        }
        h
    }

    #[test]
    fn separate_harnesses_and_skip_captured_diagnostics() {
        let text="running 1 test\ntest smoke ... FAILED\nfailures:\ntest from_log ... ok\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured\n";
        let mut before = Suite::default();
        for name in ["src/lib.rs", "src/main.rs"] {
            before.add(unit(name), harness(text));
        }
        let b = before.finish();
        assert_eq!(list(&b["failures"]).len(), 2);
        assert_eq!(b["passed"], 0);
        assert_eq!(b["incomplete"], false);
    }

    #[test]
    fn malformed_or_truncated_harness_never_certifies_an_edit() {
        for text in [
            "",
            "running 1 test\ntest name ... ok",
            "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored\nrunning 1 test",
            "running 1 test\ntest name ... ok\ntest result: ok. 2 passed; 0 failed; 0 ignored",
        ] {
            let mut tests = Suite::default();
            tests.add(unit("lib"), harness(text));
            assert_eq!(tests.finish()["incomplete"], true);
        }
    }
}
