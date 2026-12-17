//! View text comes only from the selected snapshot. No source or command
//! strings from a snapshot are evaluated by the terminal.
mod context;
use super::*;

/// Private separators are inserted only after escaping variable data. A
/// literal vertical rule in Rust source must never split or hide a patch.
pub(super) const COLUMN: char = '\u{1d}';
pub(super) const SEP: char = '\u{1f}';
pub(super) const DIM: char = '\u{1e}';

pub(super) fn kv(label: &str, value: &str) -> String {
    let plain = clean;
    format!("{}{SEP}{}", plain(label), plain(value))
}
pub(super) fn dim(text: &str) -> String {
    format!("{DIM}{}", clean(text))
}
/// A quiet line under the value column of the previous labelled row.
fn hint(text: &str) -> String {
    format!("{SEP}{DIM}{text}")
}
fn section(lines: &mut Vec<String>, title: &str) {
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(format!("› {title}"));
}

pub(super) fn joined(v: &Value) -> String {
    list(v)
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A warning that names its subject, as one row that wraps under itself.
fn alert(lines: &mut Vec<String>, label: &str, value: &Value) {
    let text = if value.is_array() {
        joined(value)
    } else {
        string(value).to_owned()
    };
    if !text.is_empty() {
        lines.push(format!("! {label}: {text}"));
    }
}

fn field(lines: &mut Vec<String>, label: &str, value: &Value) {
    let text = if value.is_array() {
        joined(value)
    } else {
        string(value).to_owned()
    };
    if !text.is_empty() {
        lines.push(kv(label, &text));
    }
}

pub(super) fn label(app: &App, f: &Value) -> &'static str {
    if app.consumed.is_some() || app.report()["application"].is_object() {
        "Read only"
    } else {
        actions::label(f)
    }
}

pub(super) fn proof(f: &Value) -> String {
    let compiler = f["compiler_proof"].as_str().unwrap_or(string(&f["proof"]));
    format!("{compiler} · {}", string(&f["tests_label"]))
}

/// What the list should say under a choice. A clean compile with no test
/// request is the ordinary case and stays silent.
pub(super) fn remark(f: &Value) -> String {
    let compiler = f["compiler_proof"].as_str().unwrap_or(string(&f["proof"]));
    let tests = string(&f["tests_label"]);
    [compiler, tests]
        .into_iter()
        .filter(|s| !s.is_empty() && *s != "rustc ok" && *s != "Tests not requested")
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn warnings(f: &Value) -> Vec<String> {
    let mut notes = vec![];
    for risk in [&f["summary_warning"], &f["advisory"]]
        .into_iter()
        .chain(list(&f["risks"]))
    {
        if let Some(text) = risk.as_str() {
            let msg = format!("! {text}");
            if !notes.contains(&msg) {
                notes.push(msg);
            }
        }
    }
    notes
}

pub(super) fn patch(f: &Value, split: bool, width: usize) -> Vec<String> {
    patch_lines(string(&f["patch"]), split, width)
}

pub(super) fn displayed_patch(app: &App, width: usize) -> Vec<String> {
    let raw = string(&app.selected()["patch"]);
    let split = app.split && width >= 64;
    if app.context {
        patch_lines(&context::expand(app.current(), raw), split, width)
    } else {
        patch_lines(raw, split, width)
    }
}

fn patch_lines(raw: &str, split: bool, width: usize) -> Vec<String> {
    let mut out = vec![];
    let mut old = 0usize;
    let mut new = 0usize;
    let mut removed = Vec::new();
    let mut added = Vec::new();
    let column = width.saturating_sub(3) / 2;
    let flush = |out: &mut Vec<String>, rm: &mut Vec<String>, add: &mut Vec<String>| {
        for i in 0..rm.len().max(add.len()) {
            let left = rm.get(i).map_or("", String::as_str);
            let right = add.get(i).map_or("", String::as_str);
            draw::side_by_side(out, left, right, column, 6);
        }
        rm.clear();
        add.clear();
    };
    for raw in raw.lines() {
        let line = clean(raw);
        if line.starts_with("@@ ") || (line.starts_with("--- a/") && line[6..].contains(".rs")) {
            flush(&mut out, &mut removed, &mut added);
            if let Some(hunks) = line.strip_prefix("@@ ") {
                let mut both = hunks.split_whitespace().map(|n| {
                    n.trim_start_matches(['-', '+'])
                        .split(',')
                        .next()
                        .unwrap_or_default()
                        .parse::<usize>()
                        .unwrap_or(0)
                });
                old = both.next().unwrap_or(0);
                new = both.next().unwrap_or(0);
                out.push(format!("@@  −{old}  +{new}"));
            } else {
                out.push(format!("› {}", &line[6..]));
            }
            continue;
        }
        if line.starts_with("+++ b/") {
            continue;
        }
        let text = line.get(1..).unwrap_or_default();
        match line.as_bytes().first() {
            Some(b'-') => {
                if split {
                    removed.push(format!("-{old:>4} {text}"));
                } else {
                    out.push(format!("-{old:>4}      {text}"));
                }
                old = old.saturating_add(1);
            }
            Some(b'+') => {
                if split {
                    added.push(format!("+{new:>4} {text}"));
                } else {
                    out.push(format!("+     {new:>4} {text}"));
                }
                new = new.saturating_add(1);
            }
            Some(b' ') => {
                flush(&mut out, &mut removed, &mut added);
                if split {
                    draw::side_by_side(
                        &mut out,
                        &format!(" {old:>4} {text}"),
                        &format!(" {new:>4} {text}"),
                        column,
                        6,
                    );
                } else {
                    out.push(format!(" {old:>4} {new:>4} {text}"));
                }
                old = old.saturating_add(1);
                new = new.saturating_add(1);
            }
            _ => {
                flush(&mut out, &mut removed, &mut added);
                out.push(line);
            }
        }
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

pub(super) fn pad(s: &str, n: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    let display = cut(s, n);
    let extra = n.saturating_sub(display.width());
    format!("{display}{}", " ".repeat(extra))
}

pub(super) fn source(case: &Value, context: bool) -> Vec<String> {
    let mut out = vec![];
    let head = primary(case);
    let mut files = vec![string(&head["file"])];
    for p in list(&case["pins"]) {
        let file = string(&p["file"]);
        if !files.contains(&file) {
            files.push(file);
        }
    }
    for file in files {
        if file.is_empty() {
            continue;
        }
        out.push(format!("› {file}"));
        let mut lines = std::collections::BTreeMap::new();
        let mut roles = std::collections::BTreeMap::<u64, Vec<&str>>::new();
        for p in list(&case["pins"]).iter().filter(|p| p["file"] == file) {
            let Some(n) = p["line"].as_u64() else {
                continue;
            };
            if context {
                for l in list(&p["context"]) {
                    if let Some(i) = l["line"].as_u64() {
                        lines.insert(i, string(&l["text"]));
                    }
                }
            }
            lines.insert(n, string(&p["text"]));
            let label = string(&p["label"]);
            let labels = roles.entry(n).or_default();
            if !label.is_empty()
                && !(case["kind"] == "audit" && label == string(&case["title"]))
                && !labels.contains(&label)
            {
                labels.push(label);
            }
        }
        if lines.is_empty() {
            out.push("  Source unavailable in this report.".into());
        }
        let mut last = 0;
        for (n, text) in lines {
            if last != 0 && n > last + 1 && context {
                out.push("       ⋮".into());
            }
            last = n;
            let marker = if head["file"] == file && head["line"] == n {
                "▶"
            } else if roles.contains_key(&n) {
                "•"
            } else {
                " "
            };
            let text = if text.is_empty() && roles.contains_key(&n) {
                "[source unavailable]"
            } else {
                text
            };
            out.push(format!("{marker}{n:>4} │ {text}"));
            if let Some(labels) = roles.get(&n) {
                for label in labels {
                    out.push(format!("       ↳ {label}"));
                }
            }
        }
    }
    if out.is_empty() {
        out.push("No source was recorded.".into());
    }
    out
}

pub(super) fn evidence(app: &App) -> Vec<String> {
    let mut lines = vec![];
    let r = app.report();
    let f = app.selected();
    if f.is_null() {
        field(&mut lines, "Next", &app.current()["guidance"]);
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend(scope(r));
        return lines;
    }
    lines.push(format!("{} · {}", label(app, f), string(&f["title"])));
    lines.extend(warnings(f));
    section(&mut lines, "Compiler");
    lines.push(kv("Result", &proof(f)));
    field(&mut lines, "Checked", &f["scope"]);
    field(&mut lines, "Files", &f["modified_files"]);
    field(&mut lines, "Consumers", &f["verified_dependents"]);
    for c in list(&f["configuration_checks"]) {
        lines.push(kv(
            "Configuration",
            &format!(
                "{} · {} features · {}",
                string(&c["package"]),
                string(&c["features"]),
                string(&c["result"])
            ),
        ));
    }
    alert(
        &mut lines,
        "Consumers not checked",
        &f["unchecked_dependents"],
    );
    alert(&mut lines, "Consumers failing", &f["failed_dependents"]);
    alert(&mut lines, "Compiler detail", &f["error"]);
    if let Some(n) = f["remaining"].as_u64() {
        let basis = match string(&f["remaining_basis"]) {
            "baseline_outside_function" => "Baseline estimate outside the function",
            "checked_plus_unchecked_baseline" => "Observed plus baseline outside the selection",
            _ => "Other diagnostics observed",
        };
        lines.push(dim(&if n == 0 && basis.starts_with("Other") {
            "No other diagnostics observed.".to_owned()
        } else {
            format!("{basis}: {n}")
        }));
        if let Some(observed) = f["batch_remaining"].as_u64() {
            lines.push(dim(&format!(
                "Other diagnostics in the combined check: {observed}"
            )));
        }
    }
    if f["verified_solo"] == true {
        lines.push(dim("Checked individually."));
    } else if let Some(n) = f["batch"].as_u64().filter(|n| *n > 1) {
        lines.push(dim(&format!(
            "Checked in a batch of {n}. Applying a selection rechecks it."
        )));
    }
    field(&mut lines, "Priority", &app.current()["impact_reason"]);
    if let Some(rows) = app.current()["matrix_evidence"].as_array() {
        section(&mut lines, "Configurations · M opens all builds");
        for build in list(&app.report()["matrix"]["rows"]) {
            let id = string(&build["name"]);
            let Some(slice) = rows.iter().find(|row| row["configuration"] == id) else {
                let status = match string(&build["status"]) {
                    "complete" => "no probe recorded",
                    state => state,
                };
                lines.push(format!("{id} · {status}"));
                continue;
            };
            lines.push(format!(
                "{id} · {} · {}",
                string(&slice["result"]),
                slice["tests"]
                    .as_str()
                    .unwrap_or_else(|| string(&slice["reason"]))
            ));
        }
    }
    section(&mut lines, "Trade-offs");
    for (k, v) in [
        ("allocation", "Allocation"),
        ("effects", "Effects"),
        ("api", "API"),
        ("synchronization", "Sync"),
        ("panic", "Panic risk"),
    ] {
        field(&mut lines, v, &f["dimensions"][k]);
    }
    lines.push(String::new());
    lines.extend(tests(&f["tests"]));
    let mut next = vec![];
    field(&mut next, "Next", &app.current()["guidance"]);
    if !next.is_empty() {
        lines.push(String::new());
        lines.extend(next);
    }
    lines
}

/// A green compiler result is independent of test execution. Show the
/// strongest baseline qualification, including across matrix builds.
pub(super) fn test_warning(report: &Value) -> Option<&'static str> {
    std::iter::once(&report["tests"])
        .chain(list(&report["matrix"]["rows"]).iter().map(|r| &r["tests"]))
        .filter(|t| t.is_object())
        .filter_map(|t| {
            if !list(&t["failures"]).is_empty() {
                Some((0, "Tests failed"))
            } else if t["unsuccessful"] == true || t["incomplete"] == true {
                Some((1, "Tests incomplete"))
            } else if t["passed"] == 0 && list(&t["custom"]).is_empty() {
                Some((2, "No tests ran"))
            } else {
                None
            }
        })
        .min()
        .map(|(_, warning)| warning)
}

pub(super) fn tests(t: &Value) -> Vec<String> {
    let mut lines = vec!["› Test evidence".into()];
    if !t.is_object() {
        lines.push("No tests have run. Press t to choose a scope and run them.".into());
        return lines;
    }
    field(&mut lines, "Before", &t["before"]);
    field(&mut lines, "After", &t["after"]);
    field(&mut lines, "Baseline", &t["summary"]);
    field(&mut lines, "Tested packages", &t["exercised"]);
    for (key, label) in [
        ("new_failure_details", "! New failure"),
        ("existing_failure_details", "! Already failing"),
        ("failure_details", "! Baseline failure"),
    ] {
        for d in list(&t[key]) {
            let tag = if d["baseline_passed"] == false {
                "! Failure without baseline"
            } else {
                label
            };
            lines.push(format!(
                "{tag} · {} · {} · {} · {}",
                string(&d["package"]),
                string(&d["kind"]),
                string(&d["file"]),
                string(&d["name"])
            ));
        }
    }
    for (key, label) in [
        ("missing", "Missing after edit"),
        ("lost_features", "Missing features"),
        ("protected", "Excluded by policy"),
        ("empty_edited", "No tests ran in"),
        ("edited_tested_after_only", "Tested only after edit"),
        ("after_skipped", "Skipped after edit"),
        ("untested_dependents", "Affected without tests"),
        ("outside_selection", "Outside selection"),
    ] {
        alert(&mut lines, label, &t[key]);
    }
    for n in list(&t["notes"]).iter().chain(list(&t["errors"])) {
        lines.extend(string(n).lines().map(|s| format!("! {s}")));
    }
    lines.push(dim(
        "Passing tests do not establish that an edited line ran.",
    ));
    let targets = list(&t["targets"]);
    if !targets.is_empty() {
        lines.push(String::new());
    }
    for target in targets {
        let outcome = if target["custom_unparsed"] == true {
            "custom · counts unavailable".into()
        } else {
            format!(
                "{} passed · {} failed · {} ignored",
                target["passed"], target["failed"], target["ignored"]
            )
        };
        lines.push(kv(
            &format!(
                "{} · {}",
                string(&target["package"]),
                string(&target["kind"])
            ),
            &format!("{outcome}  ·  {}", string(&target["file"])),
        ));
    }
    lines
}

pub(super) fn age(r: &Value) -> String {
    let Some(at) = r["timestamp"].as_u64() else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    match now.saturating_sub(at) {
        0..=59 => "just now".to_owned(),
        d @ 60..=3599 => format!("{}m ago", d / 60),
        d @ 3600..=86399 => format!("{}h ago", d / 3600),
        d => format!("{}d ago", d / 86400),
    }
}

/// Why a passing check is still a partial answer. The result screen names
/// the first item and counts the rest. The details list every one.
pub(super) fn gaps(r: &Value, brief: bool) -> Vec<String> {
    let s = &r["selection"];
    let mut out = vec![];
    if brief {
        let some = |v: &Value, one: &str, many: &str| {
            let names = list(v);
            let shown = if names.len() <= 4 {
                joined(v)
            } else {
                format!("{} and {} more", string(&names[0]), names.len() - 1)
            };
            let noun = if names.len() == 1 { one } else { many };
            (!names.is_empty()).then(|| format!("{} {noun}: {shown}", names.len()))
        };
        let parts: Vec<String> = [
            some(&s["omitted"], "other package", "other packages"),
            some(
                &s["inactive_features"],
                "optional feature",
                "optional features",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !parts.is_empty() {
            out.push(kv("! Not checked", &parts.join(" · ")));
        }
    } else {
        field(&mut out, "! Outside selection", &s["omitted"]);
        field(&mut out, "! Inactive features", &s["inactive_features"]);
    }
    if r["git"]["dirty"] == true {
        out.push("! Tracked edits were present during analysis.".into());
    }
    out
}

pub(super) fn scope(r: &Value) -> Vec<String> {
    let s = &r["selection"];
    let mut out = vec!["› What ran".to_owned()];
    field(&mut out, "Packages", &s["selected"]);
    field(&mut out, "Features", &s["features"]);
    field(&mut out, "Targets", &s["targets"]);
    field(&mut out, "Profile", &s["profile"]);
    field(&mut out, "Checked", &s["effective"]);
    if r["matrix"].is_object() {
        let m = &r["matrix"];
        out.push(kv(
            "Builds",
            &format!(
                "{} completed · {} omitted · {} compiler checks · M opens all builds",
                m["completed"], m["omitted_count"], m["cargo_checks"]
            ),
        ));
        if m["partial"] == true {
            out.push("! Some planned builds failed or stopped before completion.".into());
        }
        out.extend(list(&m["notes"]).iter().map(|v| string(v).into()));
        out.push(kv(
            "Tests",
            if m["verify_tests"] == true {
                "T opens test evidence for the selected build."
            } else {
                "No tests requested. Press t to choose scope."
            },
        ));
    } else if r["tests"].is_object() {
        out.push(kv("Tests", "T opens test targets and failures."));
    } else {
        out.push(kv("Tests", "Tests not requested. Press t to choose scope."));
    }
    if let Some(rev) = r["audit_diff"]["revision"].as_str() {
        out.push(format!(
            "Tracked changes since {rev} · {} untracked Rust files excluded",
            r["audit_diff"]["untracked_rust"]
        ));
    }
    if r["audit_counts"].is_object() {
        let c = &r["audit_counts"];
        out.push(kv(
            "Audit",
            &format!(
                "{} examined · {} found · {} unconfirmed · {} other",
                c["sites"], c["findings"], c["unconfirmed"], c["other"]
            ),
        ));
    }
    let mut limits = gaps(r, false);
    for hint in list(&s["hints"]) {
        limits.push(kv("Try", string(hint)));
    }
    if !limits.is_empty() {
        section(&mut out, "Not covered");
        out.extend(limits);
    }
    section(&mut out, "Report");
    field(&mut out, "ID", &r["report_id"]);
    out.push(kv(
        "Saved",
        &format!("{} · Unix time {}", age(r), r["timestamp"]),
    ));
    if let Some(bytes) = r["scratch_bytes"].as_u64() {
        out.push(kv(
            "Scratch",
            &format!("{} at snapshot · K current storage", storage::units(bytes)),
        ));
    }
    field(&mut out, "! Cache", &r["scratch_warning"]);
    field(&mut out, "Workspace", &r["workspace"]);
    field(&mut out, "Git revision", &r["git"]["head"]);
    field(&mut out, "rustc", &r["by"]["version"]);
    field(&mut out, "Reproduce", &r["invocation"]["plain"]);
    if !r["matrix"].is_object() && r["tests"].is_object() {
        out.push(String::new());
        out.extend(tests(&r["tests"]));
    }
    out
}

/// Keep the risk and current settings visible on short screens. The keys that change a
/// setting are listed under the dialog.
pub(super) fn consent(o: &Options, app: &App) -> Vec<String> {
    let s = &app.report()["selection"];
    let risk = if o.tests {
        "! Tests can change data and contact services. Cargo can run build scripts and procedural macros."
    } else {
        "! Cargo can run build scripts and procedural macros. Only run trusted projects."
    };
    let mut rows = vec![risk.to_owned()];
    if app.saved {
        rows.push("! This starts a default selection in the current directory. Saved Cargo arguments are never executed.".into());
    }
    if app.saved && app.report()["matrix"].is_object() {
        rows.push("! This saved comparison will be replaced by one build using the current defaults. M shows each command.".into());
    }
    if !app.marks.is_empty() {
        rows.push("! A successful run clears all marks and replaces the current report.".into());
    }
    rows.push(String::new());
    if o.tests {
        let pick = |scope: args::TestScope| {
            format!(
                "{} {}",
                if o.test_scope == scope { "●" } else { "○" },
                scope.as_str()
            )
        };
        use args::TestScope::{Affected, Selected, Workspace};
        rows.push(kv(
            "Test scope",
            &format!(
                "{}   {}   {}",
                pick(Selected),
                pick(Affected),
                pick(Workspace)
            ),
        ));
        rows.push(match o.test_scope {
            Selected => hint("The packages this check selected."),
            Affected => {
                hint("Only crates a fix changes and the workspace crates that depend on them.")
            }
            Workspace => kv(
                "",
                "! Includes other workspace members except explicit exclusions.",
            ),
        });
        rows.push(kv(
            "Test kinds",
            if o.unit_only {
                "unit only"
            } else {
                "selected targets + eligible doctests"
            },
        ));
        rows.push(kv("Time limit", &format!("{}s per command", o.timeout())));
    } else {
        rows.push(kv(
            "Tests",
            "Off · press t on the main screen to include tests.",
        ));
    }
    field(
        &mut rows,
        if app.saved {
            "Last selection"
        } else {
            "Packages"
        },
        &s["selected"],
    );
    field(&mut rows, "Outside selection", &s["omitted"]);
    field(&mut rows, "Targets", &s["targets"]);
    if o.matrix {
        rows.push(kv(
            "Budget",
            &format!(
                "Up to {} configurations · {} checks total · {}s. Tests repeat per configuration when requested.",
                o.max_configs.unwrap_or(8),
                o.max_trials.unwrap_or(512),
                o.matrix_timeout.unwrap_or(180)
            ),
        ));
    }
    if o.tests {
        field(
            &mut rows,
            "Previously excluded",
            &app.report()["tests"]["protected"],
        );
    }
    rows.push(kv("Command", &o.plain_command()));
    rows.push(String::new());
    rows.push(dim(if o.tests {
        "Tests run before and after eligible edits, subject to project policy. A pass can include zero tests."
    } else if o.audit {
        "Try removing copies and loosening signatures in a build copy."
    } else {
        "Check the selected build and try fixes in a build copy."
    }));
    rows
}
