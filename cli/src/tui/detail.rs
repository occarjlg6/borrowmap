//! View text comes only from the selected snapshot. No source or command
//! strings from a snapshot are evaluated by the terminal.
use super::*;

pub(super) fn joined(v: &Value) -> String {
    list(v)
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn field(lines: &mut Vec<String>, label: &str, value: &Value) {
    let text = if value.is_array() {
        joined(value)
    } else {
        string(value).to_owned()
    };
    if !text.is_empty() {
        lines.push(format!("{label}  {text}"));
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
            out.push(format!("{} │ {}", pad(left, column), right));
        }
        rm.clear();
        add.clear();
    };
    for raw in string(&f["patch"]).lines() {
        let line = clean(raw);
        if line.starts_with("@@ ") || (line.starts_with("--- a/") && raw[6..].contains(".rs")) {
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
                old += 1;
            }
            Some(b'+') => {
                if split {
                    added.push(format!("+{new:>4} {text}"));
                } else {
                    out.push(format!("+     {new:>4} {text}"));
                }
                new += 1;
            }
            Some(b' ') => {
                flush(&mut out, &mut removed, &mut added);
                if split {
                    out.push(format!(
                        "{} │  {new:>4} {text}",
                        pad(&format!(" {old:>4} {text}"), column)
                    ));
                } else {
                    out.push(format!(" {old:>4} {new:>4} {text}"));
                }
                old += 1;
                new += 1;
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
    field(&mut out, "Why", &case["cause"]);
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
            if !label.is_empty() && !labels.contains(&label) {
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
        lines.extend(scope(r));
        return lines;
    }
    lines.push(format!("{} · {}", label(app, f), string(&f["title"])));
    lines.extend(warnings(f));
    lines.push("› Compiler".into());
    lines.push(proof(f));
    field(&mut lines, "Checked", &f["scope"]);
    field(&mut lines, "Files", &f["modified_files"]);
    if let Some(n) = f["remaining"].as_u64() {
        let basis = match string(&f["remaining_basis"]) {
            "baseline_outside_function" => "Baseline estimate outside the function",
            "checked_plus_unchecked_baseline" => "Observed plus baseline outside the selection",
            _ => "Other diagnostics observed",
        };
        lines.push(format!("{basis}  {n}"));
        if let Some(observed) = f["batch_remaining"].as_u64() {
            lines.push(format!(
                "Other diagnostics in the combined check  {observed}"
            ));
        }
    }
    if f["verified_solo"] == true {
        lines.push("Checked individually.".into());
    } else if let Some(n) = f["batch"].as_u64().filter(|n| *n > 1) {
        lines.push(format!(
            "Checked in a batch of {n}. Applying a selection rechecks it."
        ));
    }
    for (field_name, label) in [
        ("verified_dependents", "Consumers checked"),
        ("unchecked_dependents", "! Consumers not checked"),
        ("failed_dependents", "! Consumers failing"),
        ("error", "! Compiler detail"),
    ] {
        field(&mut lines, label, &f[field_name]);
    }
    for c in list(&f["configuration_checks"]) {
        lines.push(format!(
            "{} · {} features · {}",
            string(&c["package"]),
            string(&c["features"]),
            string(&c["result"])
        ));
    }
    if let Some(rows) = app.current()["matrix_evidence"].as_array() {
        lines.push("› Configurations · M opens all builds".into());
        for slice in rows {
            lines.push(format!(
                "{} · {} · {}",
                string(&slice["configuration"]),
                string(&slice["result"]),
                slice["tests"]
                    .as_str()
                    .unwrap_or_else(|| string(&slice["reason"]))
            ));
        }
    }
    lines.push("› Trade-offs".into());
    for (k, v) in [
        ("allocation", "Allocation"),
        ("effects", "Effects"),
        ("api", "API"),
        ("synchronization", "Sync"),
        ("panic", "Panic risk"),
    ] {
        field(&mut lines, v, &f["dimensions"][k]);
    }
    lines.extend(tests(&f["tests"]));
    field(&mut lines, "Next", &app.current()["guidance"]);
    lines
}

pub(super) fn tests(t: &Value) -> Vec<String> {
    let mut lines = vec!["› Test evidence".into()];
    if !t.is_object() {
        lines.push("No test evidence. Press t to review scope and request a test run.".into());
        return lines;
    }
    field(&mut lines, "Before", &t["before"]);
    field(&mut lines, "After", &t["after"]);
    field(&mut lines, "Baseline", &t["summary"]);
    lines.push("Passing tests do not establish that an edited line ran.".into());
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
        ("missing", "! Missing after edit"),
        ("lost_features", "! Missing features"),
        ("protected", "! Excluded by policy"),
        ("empty_edited", "! No tests ran in"),
        ("edited_tested_after_only", "! Tested only after edit"),
        ("after_skipped", "! Skipped after edit"),
        ("untested_dependents", "! Affected without tests"),
        ("exercised", "Tested packages"),
        ("outside_selection", "! Outside selection"),
    ] {
        field(&mut lines, label, &t[key]);
    }
    for n in list(&t["notes"]).iter().chain(list(&t["errors"])) {
        lines.extend(string(n).lines().map(|s| format!("! {s}")));
    }
    for target in list(&t["targets"]) {
        let outcome = if target["custom_unparsed"] == true {
            "custom · counts unavailable".into()
        } else {
            format!(
                "{} passed · {} failed · {} ignored",
                target["passed"], target["failed"], target["ignored"]
            )
        };
        lines.push(format!(
            "{} · {} · {}  {outcome}",
            string(&target["package"]),
            string(&target["kind"]),
            string(&target["file"])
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

pub(super) fn scope(r: &Value) -> Vec<String> {
    let s = &r["selection"];
    let mut out = vec![
        format!(
            "Report {} · rustc {}",
            string(&r["report_id"]),
            string(&r["by"]["version"])
        ),
        format!("Snapshot  {}   ·   Unix time {}", age(r), r["timestamp"]),
        format!("Workspace  {}", string(&r["workspace"])),
        state::scope_line(s),
    ];
    field(&mut out, "Reproduce", &r["invocation"]["plain"]);
    field(&mut out, "Checked", &s["effective"]);
    field(&mut out, "Selected", &s["selected"]);
    field(&mut out, "! Outside selection", &s["omitted"]);
    field(&mut out, "! Inactive features", &s["inactive_features"]);
    field(&mut out, "Git revision", &r["git"]["head"]);
    if r["git"]["dirty"] == true {
        out.push("! Tracked edits were present during analysis.".into());
    }
    if let Some(rev) = r["audit_diff"]["revision"].as_str() {
        out.push(format!(
            "Tracked changes since {rev} · {} untracked Rust files excluded",
            r["audit_diff"]["untracked_rust"]
        ));
    }
    if r["audit_counts"].is_object() {
        let c = &r["audit_counts"];
        out.push(format!(
            "Audit · {} examined · {} found · {} unconfirmed · {} other",
            c["sites"], c["findings"], c["unconfirmed"], c["other"]
        ));
    }
    for hint in list(&s["hints"]) {
        out.push(format!("Try  {}", string(hint)));
    }
    if r["matrix"].is_object() {
        let m = &r["matrix"];
        out.push(format!(
            "M opens all builds · {} completed · {} omitted · {} compiler checks",
            m["completed"], m["omitted_count"], m["cargo_checks"]
        ));
        if m["partial"] == true {
            out.push("! Some planned builds failed or stopped before completion.".into());
        }
        out.extend(list(&m["notes"]).iter().map(|v| string(v).into()));
        out.push(if m["verify_tests"] == true {
            "T opens test evidence for the selected build.".into()
        } else {
            "No tests requested. Press t to choose scope.".into()
        });
    } else if r["tests"].is_object() {
        out.push("T opens test targets and failures.".into());
        out.extend(tests(&r["tests"]));
    } else {
        out.push("Tests not requested. Press t to choose scope.".into());
    }
    out
}

pub(super) fn consent(o: &Options, app: &App) -> Vec<String> {
    let s = &app.report()["selection"];
    let mut rows = vec![
        if o.audit {
            "Start a fresh audit"
        } else {
            "Start a fresh compiler check"
        }
        .into(),
        o.plain_command(),
        "Cargo can run build scripts and procedural macros. Trust this workspace first.".into(),
    ];
    field(&mut rows, "Last selection", &s["selected"]);
    field(&mut rows, "Outside selection", &s["omitted"]);
    field(&mut rows, "Targets", &s["targets"]);
    if app.saved && app.report()["matrix"].is_object() {
        rows.push("! This saved comparison will be replaced by one build using the current defaults. M shows each command.".into());
    }
    if o.matrix {
        rows.push(format!("Up to {} configurations · {} checks total · {}s. Tests repeat per configuration when requested.",o.max_configs.unwrap_or(8),o.max_trials.unwrap_or(512),o.matrix_timeout.unwrap_or(180)));
    }
    if o.tests {
        rows.push("! Tests can change data and contact services.".into());
        rows.push(format!(
            "Scope  {}   ·   {}   ·   {}s per command",
            o.test_scope.as_str(),
            if o.unit_only {
                "unit only"
            } else {
                "selected targets + eligible doctests"
            },
            o.timeout()
        ));
        rows.push("BorrowMap can run a baseline and repeat tests for each eligible edit.".into());
        if o.test_scope == args::TestScope::Workspace {
            rows.push("! Includes other workspace members except explicit exclusions.".into());
        }
        rows.push("Workspace test policy applies. A pass can contain zero test cases.".into());
        field(
            &mut rows,
            "Previously excluded",
            &app.report()["tests"]["protected"],
        );
        rows.push("Tab changes test scope. Press i to toggle unit tests only.".into());
    } else {
        rows.push(
            "No project tests will be executed. Press t on the main screen to request them.".into(),
        );
    }
    if !app.marks.is_empty() {
        rows.push("! A successful run clears all marks and replaces the current report.".into());
    }
    rows
}
