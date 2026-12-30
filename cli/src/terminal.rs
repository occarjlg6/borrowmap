//! Show scope and the first diagnostic while trials run. Once the results are
//! sealed, put tested options before the first diff and finish with commands.
use crate::Options;
use cargo_borrowmap::actions;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
mod tests_view;
use std::env;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

// Filenames, compiler diagnostics and source are all untrusted terminal data.
// Keep direction changes and escape characters visible instead of executing them.
pub fn clean(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\t' => out.push_str("    "),
            '\n' | '\r' => out.push(' '),
            '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => out.extend(c.escape_unicode()),
            _ if c.is_control() => out.extend(c.escape_unicode()),
            _ => out.push(c),
        }
    }
    out
}

fn text(v: &Value) -> String {
    clean(v.as_str().unwrap_or(""))
}

fn emit(s: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(s.as_bytes()).and_then(|_| out.flush());
}

fn interactive() -> bool {
    io::stdout().is_terminal()
        && env::var("TERM").as_deref() != Ok("dumb")
        && env::var_os("NO_COLOR").is_none()
}

fn style(code: &str, s: &str) -> String {
    if interactive() {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.into()
    }
}

fn file_uri(root: &Path, file: &str) -> Option<String> {
    let path = root.join(file);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let raw = path.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    let mut url = String::from("file://");
    if !raw.starts_with('/') {
        url.push('/');
    }
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b"/:._~-".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    Some(url)
}

fn link(root: &Path, file: &str, display: &str) -> String {
    let known = [
        "WT_SESSION",
        "VTE_VERSION",
        "TERM_PROGRAM",
        "KONSOLE_VERSION",
        "KITTY_WINDOW_ID",
    ]
    .iter()
    .any(|k| env::var_os(k).is_some());
    if interactive() && known {
        if let Some(url) = file_uri(root, file) {
            return format!("\x1b]8;;{url}\x1b\\{display}\x1b]8;;\x1b\\");
        }
    }
    display.to_owned()
}

pub(super) fn location(p: &Value) -> String {
    if p["file_only"] == true {
        return text(&p["file"]);
    }
    format!(
        "{}:{}:{}",
        text(&p["file"]),
        p["line"].as_u64().unwrap_or(1),
        p["col"].as_u64().unwrap_or(1)
    )
}

fn primary(case: &Value) -> &Value {
    let pins = list(&case["pins"]);
    pins.iter()
        .find(|p| p["macro_call"] == true)
        .or_else(|| pins.iter().find(|p| p["primary"] == true))
        .unwrap_or(&case["pins"][0])
}

fn code(case: &Value) -> String {
    if case["kind"] == "audit" {
        return match case["category"].as_str() {
            Some("private") => "private signature",
            Some("public") => "public API",
            _ => "copy",
        }
        .into();
    }
    let id = text(&case["code"]);
    if id.is_empty() {
        text(&case["kind"])
    } else {
        id
    }
}

pub(super) fn width() -> usize {
    env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .or_else(|| {
            io::stdout()
                .is_terminal()
                .then(|| terminal_size::terminal_size().map(|(w, _)| usize::from(w.0)))
                .flatten()
        })
        .unwrap_or(if io::stdout().is_terminal() { 80 } else { 108 })
        .clamp(36, 180)
}

// Wrap ordinary prose to terminal cells. Never feed untrusted control
// characters into a style sequence or mistake an emoji for one column.
fn wrap(s: &str, limit: usize) -> Vec<String> {
    let mut lines = vec![];
    let mut line = String::new();
    let mut used = 0;
    for word in s.split_whitespace() {
        if !line.is_empty() && used + word.width() + 1 > limit {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            used += 1;
        }
        for ch in word.chars() {
            let cells = ch.width().unwrap_or(0);
            if used + cells > limit && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(ch);
            used += cells;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

pub(super) fn cut(s: &str, limit: usize) -> String {
    if s.width() <= limit {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        used += ch.width().unwrap_or(0);
        if used >= limit {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn line(prefix: &str, s: &str, color: &str) {
    let n = prefix.width();
    let rest = " ".repeat(n);
    for (i, piece) in wrap(s, width().saturating_sub(n).max(4)).iter().enumerate() {
        let p = if i == 0 { prefix } else { &rest };
        let body = if color.is_empty() {
            piece.clone()
        } else {
            style(color, piece)
        };
        emit(&format!("{p}{body}\n"));
    }
}

fn joined(items: &Value) -> String {
    list(items).iter().map(text).collect::<Vec<_>>().join(", ")
}
fn packages(items: &Value) -> String {
    let names = joined(items);
    if names.width() > width() / 2 && list(items).len() > 1 {
        format!(
            "{} and {} more packages",
            cut(&text(&items[0]), 20),
            list(items).len() - 1
        )
    } else {
        names
    }
}

pub fn scope(selection: &Value, opt: &Options) {
    if let Some(profile) = &opt.profile {
        line(
            "",
            &format!(
                "Profile {} · {}",
                clean(profile),
                text(&selection["effective"])
            ),
            "1;36",
        );
    }
    let mut desc = format!(
        "Checking {} · {}",
        packages(&selection["selected"]),
        text(&selection["features"])
    );
    let omitted = list(&selection["omitted"]).len();
    if omitted != 0 {
        let n = list(&selection["selected"]).len();
        desc.push_str(&format!(" · {n} of {} members", n + omitted));
    }
    if !list(&selection["targets"]).is_empty() {
        desc.push_str(&format!(
            " · {}",
            list(&selection["targets"])
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    line("", &desc, "1");
    if opt.tests {
        let scope = if opt.unit_only {
            "unit only"
        } else {
            opt.test_scope.as_str()
        };
        line(
            "",
            &format!(
                "Tests · {scope} · {}s per command · baseline and each eligible fix",
                opt.timeout()
            ),
            "33",
        );
    }
}

pub fn test_policy(passes: usize, count: usize, protected: &BTreeSet<String>) {
    line("",&format!("Up to {passes} test pass{} across {count} package{}. Tests can change data and contact services.", if passes == 1 { "" } else { "es" }, if count == 1 {""} else {"s"}),"33");
    if !protected.is_empty() {
        line(
            "  ",
            &format!(
                "Excluded by workspace test policy · {}",
                protected
                    .iter()
                    .map(|p| clean(p))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "33",
        );
    }
}

fn external(path: &str) -> bool {
    path.starts_with("/rustc/")
        || Path::new(path).is_absolute()
        || path.contains("/.cargo/registry/")
}

fn span_label(p: &Value) -> String {
    let label = text(&p["label"]);
    if label.starts_with("move occurs because ") && label.contains("has type ") {
        let detail = label
            .trim_start_matches("move occurs because ")
            .split(", which")
            .next()
            .unwrap_or_default();
        return format!("{detail} · no Copy");
    }
    label
}

pub fn cause(root: &Path, case: &Value) {
    let audit = case["kind"] == "audit";
    let level = if audit { "audit" } else { "error" };
    let head = primary(case);
    let kind = if audit { "1;36" } else { "1;31" };
    emit("\n");
    line(
        "",
        &format!("{level}[{}] {}", code(case), text(&case["title"])),
        kind,
    );
    if let Some(note) = actions::cause(case) {
        line("  ", &clean(&note), "");
    }
    let pins = list(&case["pins"]);
    let mut files = vec![head["file"].as_str().unwrap_or("")];
    for file in pins.iter().filter_map(|p| p["file"].as_str()) {
        if !files.contains(&file) && !external(file) {
            files.push(file);
        }
    }
    for (i, file) in files.iter().enumerate() {
        let group = pins
            .iter()
            .filter(|p| p["file"] == *file)
            .collect::<Vec<_>>();
        let pos = if i == 0 { head } else { group[0] };
        let name = location(pos);
        if name.width() + 6 <= width() {
            emit(&format!(
                "  --> {}\n",
                link(root, file, &style("1;36", &name))
            ));
        } else {
            line("  --> ", &name, "1;36");
        }
        let mut shown = BTreeSet::new();
        for p in group {
            if p["file_only"] == true {
                continue;
            }
            let n = p["line"].as_u64().unwrap_or(0);
            let raw = p["text"].as_str().unwrap_or_default();
            if !shown.insert(n) {
                continue;
            }
            if raw.is_empty() {
                if external(file) {
                    line("      ", "External source unavailable.", "2");
                }
                continue;
            }
            let label = if audit || p["role"] == "signature" {
                String::new()
            } else {
                span_label(p)
            };
            let marker = if n == head["line"] && head["file"] == p["file"] {
                "›"
            } else {
                "│"
            };
            let gutter = format!(" {n:>3} {marker} ");
            let color = if marker == "›" { kind } else { "36" };
            let budget = width().saturating_sub(gutter.width());
            let mut raw_code = clean(raw.trim());
            if raw_code.width() > budget {
                let col = p["col"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
                let padding = raw.chars().take_while(|c| c.is_whitespace()).count();
                let skip = col.saturating_sub(padding + budget / 3);
                if skip > 0 {
                    raw_code = format!("…{}", raw_code.chars().skip(skip).collect::<String>());
                }
                raw_code = cut(&raw_code, budget);
            }
            let mut row = format!(
                "{}{}",
                style(color, &gutter),
                style(if marker == "›" { "1" } else { "0" }, &raw_code)
            );
            if !label.is_empty() && raw_code.width() + label.width() + 3 <= budget {
                row.push_str(&format!("   {}", style(color, &label)));
                emit(&format!("{row}\n"));
            } else {
                emit(&format!("{row}\n"));
                if !label.is_empty() {
                    line("       ", &label, color);
                }
            }
        }
    }
}

fn relation(case: &Value) {
    let lens = &case["lens"];
    if lens["argument"].is_string() {
        line(
            "  ↳ ",
            &format!(
                "{} ties its result to `{}`.",
                text(&lens["callee"]),
                text(&lens["argument"])
            ),
            "36",
        );
    }
    for p in list(&case["pins"]).iter().filter(|p| {
        (p["role"] == "signature" || p["callee"] == true) && !external(&text(&p["file"]))
    }) {
        line(
            "    ",
            &format!("{} · {}", location(p), text(&p["label"])),
            "36",
        );
    }
    let hint = &case["borrow_hint"];
    if hint.is_object() && case["fixes"][0]["kind"] != "Signature" {
        line(
            "  ↳ ",
            &format!(
                "Consider letting {} borrow {} as {} at {}:{}.",
                text(&hint["function"]),
                text(&hint["parameter"]),
                text(&hint["type"]),
                text(&hint["file"]),
                hint["line"]
            ),
            "36",
        );
    }
}

fn handle(f: &Value) -> String {
    f["number"]
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| text(&f["review_id"]))
}

fn diff(fix: &Value, compact: bool) -> String {
    let mut out = String::new();
    let lines = fix["patch"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .collect::<Vec<_>>();
    let mut changed = 0;
    for (i, s) in lines.iter().enumerate() {
        if compact && (changed >= 6 || i >= 15) {
            out.push_str(&format!(
                "     … {} more lines in show {}\n",
                lines.len() - i,
                handle(fix)
            ));
            break;
        }
        let color = if s.starts_with("--- ") || s.starts_with("+++ ") {
            "1"
        } else if s.starts_with('+') {
            changed += 1;
            "32"
        } else if s.starts_with('-') {
            changed += 1;
            "31"
        } else if s.starts_with("@@") {
            "36"
        } else {
            "0"
        };
        let row = clean(s);
        if compact {
            out.push_str("     ");
            let budget = width() - 5;
            if matches!(color, "31" | "32") && row.width() > budget {
                // Compact source previews must show the change even on
                // narrow terminals. Reserve room for the last expression.
                let mark = &row[..1];
                let preview = cut(&row[1..], 2 * (budget - 1));
                let mut split = 0;
                let mut cells = 0;
                let mut last_word = 0;
                for (idx, ch) in preview.char_indices() {
                    cells += ch.width().unwrap_or(0);
                    if cells > budget - 1 {
                        break;
                    }
                    if matches!(ch, '.' | ' ' | ',') && cells > budget / 2 {
                        last_word = idx;
                    }
                    split = idx + ch.len_utf8();
                }
                if last_word != 0 {
                    split = last_word;
                }
                out.push_str(&style(color, mark));
                out.push_str(&style(color, &preview[..split]));
                out.push_str("\n    ↪ ");
                out.push_str(&style(color, &cut(&preview[split..], budget - 1)));
            } else {
                out.push_str(&style(color, &cut(&row, budget)));
            }
        } else {
            out.push_str(&style(color, &row));
        }
        out.push('\n');
    }
    out
}

pub fn patch(value: &str) {
    emit(&diff(&serde_json::json!({"patch":value}), false));
}

fn scope_detail(f: &Value, full: bool) {
    if f["scope"].is_string() {
        let names = text(&f["scope"]);
        let desc = if !full && names.width() + 18 > width() {
            format!("Checked {} packages", names.split(", ").count())
        } else {
            format!("Checked packages  {names}")
        };
        line("  ", &desc, "2");
    }
    let cfg = list(&f["configuration_checks"]);
    if !cfg.is_empty() {
        if cfg.iter().all(|c| c["result"] == "passed") {
            line(
                "  ",
                "Default features also passed for affected packages.",
                "36",
            );
        }
        if full || !cfg.iter().all(|c| c["result"] == "passed") {
            for c in cfg {
                line(
                    "    ",
                    &format!("{} · {}", text(&c["command"]), text(&c["result"])),
                    "",
                );
            }
        }
    }
    for p in list(&f["newly_visible"]) {
        line(
            "  ",
            &format!(
                "Downstream {} in {} · {} · {}",
                text(&p["code"]),
                text(&p["package"]),
                location(&p["location"]),
                text(&p["title"])
            ),
            "33",
        );
    }
    for p in list(&f["components"]) {
        line("    + ", &text(&p["title"]), "");
    }
}

pub fn latest<'a>(report_id: &str, fixes: impl Iterator<Item = &'a Value>) {
    line(
        "",
        &format!(
            "Using the latest report {}. Pin a specific analysis with --report ID.",
            clean(report_id)
        ),
        "",
    );
    for f in fixes {
        let label = format!("  {} · ", handle(f));
        line(&label, &text(&f["title"]), "1");
        let files = list(&f["edits"])
            .iter()
            .filter_map(|e| e["file"].as_str())
            .collect::<BTreeSet<_>>();
        let count = list(&f["edits"]).len();
        let changes = if count == 1 { "change" } else { "changes" };
        line(
            "      ",
            &format!(
                "{count} {changes} · {}",
                clean(&files.into_iter().collect::<Vec<_>>().join(", "))
            ),
            "",
        );
    }
}

/// Keep each build's tests beside its own compiler result. An absent probe
/// in a completed build is different from a build that never finished.
pub(crate) fn configuration_lines(report: &Value, case: &Value) -> Vec<String> {
    let mut lines = vec![];
    let Some(rows) = case["matrix_evidence"].as_array() else {
        return lines;
    };
    for build in list(&report["matrix"]["rows"]) {
        let name = &build["name"];
        let mut found = false;
        for entry in rows.iter().filter(|e| &e["configuration"] == name) {
            found = true;
            let fields = [
                name,
                &entry["result"],
                &entry["review_id"],
                &entry["tests"],
                &entry["reason"],
            ];
            let values = fields
                .iter()
                .filter_map(|s| s.as_str())
                .map(clean)
                .collect::<Vec<_>>();
            lines.push(values.join(" · "));
        }
        if !found {
            let state = if build["status"] == "complete" {
                "No probe recorded".to_owned()
            } else {
                text(&build["status"])
            };
            lines.push(format!("{} · {state}", text(name)));
        }
    }
    lines
}

pub fn show_configurations(report: &Value, case: &Value, fix: &Value) {
    let lines = configuration_lines(report, case);
    if lines.is_empty() {
        return;
    }
    line("", "Evidence by build · same source location", "1");
    for detail in lines {
        line("  ", &detail, "");
    }
    if let Some(command) = list(&report["matrix"]["rows"])
        .iter()
        .find(|row| row["name"] == fix["configuration"])
        .and_then(|row| row["command"].as_str())
    {
        // Don't insert hard newlines into a command users may copy.
        emit(&format!("  Selected build · {}\n", clean(command)));
    }
}

pub fn show(f: &Value) {
    let heading = if f["number"].is_number() {
        handle(f)
    } else {
        format!("{} · review only", handle(f))
    };
    line("", &format!("{heading} · {}", text(&f["title"])), "1");
    line(
        "",
        &format!("{} · {}", text(&f["cost"]), text(&f["proof"])),
        "",
    );
    if f["summary_warning"].is_string() && f["advisory"].is_null() {
        line("  ", &text(&f["summary_warning"]), "33");
    }
    scope_detail(f, true);
    for item in list(&f["risks"]) {
        if !f["advisory"]
            .as_str()
            .or_else(|| f["summary_warning"].as_str())
            .zip(item.as_str())
            .is_some_and(|(message, risk)| message.contains(risk))
        {
            line("  ", &text(item), "33");
        }
    }
    if f["advisory"].is_string() {
        line("  ", &text(&f["advisory"]), "33");
    }
    // Rust can first report dead code once type checking succeeds. Preserve
    // the locations on request without attributing every lint to this edit.
    for w in list(&f["new_warnings"])
        .iter()
        .filter(|w| w["code"] == "dead_code")
    {
        line(
            "  ",
            &format!(
                "{}:{} · [dead_code] {}",
                text(&w["file"]),
                w["line"],
                text(&w["message"])
            ),
            "33",
        );
    }
    let t = &f["tests"];
    if t.is_object() {
        line(
            "  ",
            &format!("Tests · {} → {}", text(&t["before"]), text(&t["after"])),
            "",
        );
        tests_view::coverage(t, true);
        tests_view::problems(t, true);
    } else {
        line(
            "  ",
            if f["tests_verdict"] == "not-run" {
                "Tests were requested but did not run for this edit."
            } else {
                "Tests were not requested."
            },
            "",
        );
    }
    emit(&diff(f, false));
}

fn cmd(report: &Value, op: &str, id: &str) -> String {
    let token = text(&report["report_id"]);
    format!(
        "cargo borrowmap {op} {id} --report {token}{}",
        text(&report["selection"]["manifest_suffix"])
    )
}

fn short(case: &Value, report: &Value) {
    let choice = list(&case["fixes"]).iter().find(|f| f["check"] == "ok");
    let tail = if report["application"].is_object() {
        " | Read-only report".to_owned()
    } else if let Some(f) = choice {
        let label = match actions::permission(f) {
            "read-first" => "Review · ",
            "review-only" => "Review only · ",
            _ => "",
        };
        let op = if label.is_empty() { "apply" } else { "show" };
        let alt = if f["kind"] != "Signature" && case["borrow_hint"].is_object() {
            format!(
                "Consider borrowing in {} | ",
                text(&case["borrow_hint"]["function"])
            )
        } else {
            String::new()
        };
        let detail = if actions::permission(f) == "review-only" && case["guidance"].is_string() {
            text(&case["guidance"])
        } else {
            text(&f["cost"])
        };
        format!(
            " | {alt}{label}{} | {detail} | {}",
            text(&f["title"]),
            cmd(report, op, &handle(f))
        )
    } else if case["guidance"].is_string() {
        format!(" | {}", text(&case["guidance"]))
    } else {
        String::new()
    };
    emit(&format!(
        "{}: {} {}{tail}\n",
        location(primary(case)),
        code(case),
        text(&case["title"])
    ));
}

fn row(f: &Value, readonly: bool) {
    let id = handle(f);
    let status = match actions::permission(f) {
        _ if readonly => ("33", "Read only"),
        "review-only" => ("31", "Review only"),
        "read-first" => ("33", "Read first"),
        _ => ("32", "Can apply"),
    };
    let t = &f["tests"];
    let proof = text(&f["proof"]);
    let label = format!("  {id:>3}  ");
    line(
        &label,
        &format!("{} · {}", text(&f["title"]), status.1),
        status.0,
    );
    line("       ", &format!("{} · {proof}", text(&f["cost"])), "");
    if f["summary_warning"].is_string() && f["advisory"].is_null() && !actions::tests_block(t) {
        line("       ↳ ", &text(&f["summary_warning"]), "33");
    }
    if t.is_object() {
        tests_view::problems(t, false);
    }
    if f["advisory"].is_string() {
        line("       ", &text(&f["advisory"]), "33");
    }
}

fn diagnose(case: &Value, seen: &mut BTreeSet<String>, readonly: bool) {
    if let Some(why) = case["impact_reason"].as_str() {
        line("  ", &clean(why), "2");
    }
    let all = list(&case["fixes"]);
    let options = all
        .iter()
        .filter(|f| f["check"] == "ok")
        .collect::<Vec<_>>();
    if options.is_empty() {
        line(
            "  ",
            &format!("No verified fix · {} tried", all.len()),
            "33",
        );
        if let Some(hint) = case["guidance"].as_str() {
            line("  ", &clean(hint), "");
        }
        // Keep the reason for the best unresolved attempt available
        // without dumping every experimental compiler diagnostic.
        if let Some(f) = all
            .iter()
            .find(|f| f["check"] == "unverified" || f["new_errors"][0].is_object())
        {
            let problem = &f["new_errors"][0];
            let message = if problem.is_object() {
                format!(
                    "{} · {} · {}",
                    location(&problem["location"]),
                    text(&problem["code"]),
                    text(&problem["title"])
                )
            } else {
                text(&f["error"])
            };
            line(
                "  ",
                &format!("{} · {} {message}", text(&f["title"]), text(&f["proof"])),
                "2",
            );
        }
        return;
    }
    emit("\n");
    let mut top = None;
    for f in &options {
        if seen.insert(handle(f)) {
            top = top.or(Some(*f));
            row(f, readonly);
        } else {
            line(
                "  ",
                &format!("Also addressed by {} · {}", handle(f), text(&f["title"])),
                "",
            );
        }
    }
    if let Some(n) = case["omitted_candidates"].as_u64() {
        line(
            "  ",
            &format!("Skipped {n} additional candidates at the trial limit."),
            "2",
        );
    }
    if let Some(f) = top {
        emit("\n");
        // The row already prints an advisory verbatim. Test-only blockers
        // also need the next step for the first reviewable alternative.
        if !readonly
            && actions::permission(f) == "review-only"
            && f["advisory"].is_null()
            && case["guidance"].is_string()
        {
            line("  ", &text(&case["guidance"]), "33");
        }
        scope_detail(f, false);
        for risk in list(&f["risks"]) {
            line("  ", &text(risk), "33");
        }
        if f["tests"].is_object() {
            tests_view::coverage(&f["tests"], false);
        }
        emit(&diff(f, true));
    }
}

fn table(items: &[&Value], readonly: bool) {
    let mut groups = BTreeMap::new();
    for &case in items {
        groups
            .entry((text(&case["package"]), code(case)))
            .or_insert_with(Vec::new)
            .push(case);
    }
    for ((pkg, kind), cases) in groups {
        line("", &format!("{pkg} · {kind} · {}", cases.len()), "1");
        for case in cases {
            let best = list(&case["fixes"])
                .iter()
                .find(|f| f["check"] == "ok" && f["filter_match"] != false);
            let result = if let Some(f) = best {
                let tag = match actions::permission(f) {
                    _ if readonly => "read only",
                    "review-only" => "review only",
                    "read-first" => "read first",
                    _ => "can apply",
                };
                format!("{} {} · {tag}", handle(f), text(&f["title"]))
            } else {
                format!("manual · {}", text(&case["title"]))
            };
            line("  ", &format!("{} · {result}", location(primary(case))), "");
            if let Some(why) = case["impact_reason"].as_str() {
                line("    ", &clean(why), "2");
            }
            if !readonly
                && best.is_some_and(|f| actions::permission(f) == "review-only")
                && case["guidance"].is_string()
            {
                line("    ", &text(&case["guidance"]), "33");
            }
        }
    }
}

// Long manifest paths must survive copying. The generated shell quoting is
// part of the command, so never reflow its words as prose.
fn command(s: &str) {
    let space = if s.width() + 2 <= width() { "  " } else { "" };
    if io::stdout().is_terminal() && s.width() > width() {
        if let Some((head, tail)) = s.split_once(" --manifest-path ") {
            let more = if cfg!(windows) { "`" } else { "\\" };
            emit(&format!("{head} {more}\n  --manifest-path {tail}\n"));
            return;
        }
    }
    emit(&format!("{space}{}\n", style("36", s)));
}

fn next(report: &Value) {
    if report["application"].is_object() {
        return;
    }
    let mut ids = BTreeSet::new();
    let choices = list(&report["cases"])
        .iter()
        .flat_map(|c| list(&c["fixes"]))
        .filter(|f| f["filter_match"] != false && f["check"] == "ok" && ids.insert(handle(f)))
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return;
    }
    let first = choices[0];
    emit("\n");
    line("", "Next", "1");
    if actions::permission(first) == "can-apply" {
        command(&cmd(report, "apply", &handle(first)));
    } else {
        command(&cmd(report, "show", &handle(first)));
    }
    if let Some(other) = choices.iter().skip(1).find(|f| !f["number"].is_null()) {
        command(&cmd(report, "show", &handle(other)));
    }
    if let Some(held) = choices.iter().skip(1).find(|f| f["review_id"].is_string()) {
        command(&cmd(report, "show", &handle(held)));
    }
}

pub fn summary(root: &Path, report: &Value, opt: &Options, page: &Path) {
    let cases = list(&report["cases"]);
    let other = list(&report["other"]);
    let items = cases.iter().chain(other).collect::<Vec<_>>();
    if opt.short {
        for case in items {
            short(case, report);
        }
        return;
    }
    if let Some(rows) = report["matrix"]["rows"].as_array() {
        let m = &report["matrix"];
        line(
            "",
            &format!(
                "Configurations · {}/{} completed · {} omitted · {} Cargo checks · review only",
                m["completed"],
                rows.len(),
                m["omitted_count"],
                m["cargo_checks"]
            ),
            "1",
        );
        for row in rows {
            let status = text(&row["status"]);
            let result = if let Some(problem) = row["problem"].as_str() {
                clean(problem)
            } else {
                let mut detail = format!("{} findings", row["audit_counts"]["findings"]);
                if let Some(summary) = row["tests"]["summary"].as_str() {
                    detail.push_str(&format!(" · tests {}", clean(summary)));
                } else if m["verify_tests"] == true {
                    detail.push_str(" · no test evidence");
                }
                detail
            };
            line(
                "  ",
                &format!(
                    "{}  {status} · {result} · {}",
                    text(&row["name"]),
                    text(&row["command"])
                ),
                if status == "complete" { "" } else { "33" },
            );
        }
        if m["partial"] == true {
            line("","Partial comparison. Inspect the incomplete builds before relying on these findings.","33");
        }
    }
    let mut seen = BTreeSet::new();
    if opt.summary {
        table(&items, report["application"].is_object());
    } else {
        for (i, c) in cases.iter().enumerate() {
            if i > 0 || opt.audit {
                cause(root, c);
            }
            relation(c);
            diagnose(c, &mut seen, report["application"].is_object());
        }
        for c in other {
            cause(root, c);
        }
    }
    if opt.audit {
        let counts = &report["audit_counts"];
        let scope = if report["subset"].is_object() {
            "Full audit"
        } else {
            "Audit"
        };
        let found = counts["findings"].as_u64().unwrap_or(cases.len() as u64);
        line("",&format!("{scope} · {} sites examined · {found} findings · {} unconfirmed sites · {} other attempts",report["examined"],counts["unconfirmed"],counts["other"]),"1");
        if !list(&report["audit_gaps"]).is_empty() {
            line(
                "  ",
                "Inspect unconfirmed and unsuccessful sites with cargo borrowmap show --gaps.",
                "2",
            );
        }
        if report["audit_diff"].is_object() {
            line(
                "  ",
                &format!(
                    "Tracked changes only · {} untracked Rust files excluded",
                    report["audit_diff"]["untracked_rust"]
                ),
                "33",
            );
        }
    } else if items.is_empty() {
        line(
            "",
            "cargo check passed · no ownership errors in this selection",
            "1;32",
        );
    } else if items.len() > 1 || !other.is_empty() {
        line(
            "",
            &format!(
                "{} ownership · {} other compiler error{}",
                cases.len(),
                other.len(),
                if other.len() == 1 { "" } else { "s" }
            ),
            "1",
        );
        if !other.is_empty() {
            line(
                "  ",
                "Other compiler errors can hide ownership diagnostics. Fix those and check again.",
                "33",
            );
        }
    }
    let selection = &report["selection"];
    if !list(&selection["omitted"]).is_empty() {
        line(
            "  ",
            &format!(
                "Outside the selection · {}",
                packages(&selection["omitted"])
            ),
            "33",
        );
    }
    if !list(&selection["inactive_features"]).is_empty() {
        let names = list(&selection["inactive_features"]);
        let desc = if names.len() <= 4 {
            joined(&selection["inactive_features"])
        } else {
            format!("{} and {} more", text(&names[0]), names.len() - 1)
        };
        line("  ", &format!("Inactive features · {desc}"), "33");
    }
    if report["tests"].is_object() {
        let t = &report["tests"];
        tests_view::baseline(t);
        if cases.is_empty() || opt.summary {
            tests_view::coverage(t, true);
        }
        if report["ok"] == true && t["unsuccessful"] == true {
            line(
                "  ",
                "Tests failed or were incomplete. Exit 0 reflects the original cargo check.",
                "33",
            );
        }
    } else if !cases.is_empty() && report["matrix"]["verify_tests"] != true {
        line(
            "  ",
            "Tests were not requested. Add --verify-tests to execute them.",
            "2",
        );
    }
    if !list(&selection["hints"]).is_empty() {
        line("", "Other selections", "1");
        for hint in list(&selection["hints"]) {
            command(&text(hint));
        }
    }
    if let Some(bytes) = report["scratch_bytes"]
        .as_u64()
        .filter(|n| *n >= 1_000_000_000)
    {
        line(
            "  ",
            &format!(
                "Scratch · {}. Preview with cargo borrowmap clean --dry-run.",
                crate::storage::units(bytes)
            ),
            "33",
        );
    }
    next(report);
    if !opt.open && !opt.html {
        if report["application"]["state"] != "unavailable" {
            line(
                "Saved    ",
                &format!("{} · cargo borrowmap show", text(&report["report_id"])),
                "2",
            );
        }
        return;
    }
    let relative = if opt.html || opt.open || opt.manifest.is_some() {
        page
    } else {
        page.strip_prefix(root).unwrap_or(page)
    };
    let display = clean(&relative.to_string_lossy());
    if display.width() + 9 <= width() {
        emit(&format!(
            "\nReport   {}\n",
            link(root, &page.to_string_lossy(), &display)
        ));
    } else if !io::stdout().is_terminal() || opt.html {
        emit(&format!("\nReport   {display}\n"));
    } else {
        line("Report   ", &display, "2");
    }
}

/// A saved view never reads the project with Cargo.
pub fn saved(view: &crate::engine::Snapshot, opt: &Options) {
    let report = &view.report;
    let state = if report["application"].is_object() {
        " · read only"
    } else {
        ""
    };
    line(
        "",
        &format!(
            "Saved report {}{} · no checks ran",
            text(&report["report_id"]),
            state
        ),
        "1",
    );
    if let Some(reason) = &view.warning {
        line("", &clean(reason), "33");
    }
    if opt.gaps {
        let gaps = list(&report["audit_gaps"]);
        line(
            "",
            &format!("{} unconfirmed or unsuccessful audit sites", gaps.len()),
            "1",
        );
        for site in gaps {
            line(
                "  ",
                &format!(
                    "{}{}:{} · {} · {}",
                    site["configuration"]
                        .as_str()
                        .map(|s| format!("{} · ", clean(s)))
                        .unwrap_or_default(),
                    text(&site["file"]),
                    site["line"],
                    text(&site["title"]),
                    text(&site["reason"])
                ),
                "",
            );
        }
    } else {
        scope(&report["selection"], opt);
        let mut show = opt.clone();
        show.summary = true;
        show.audit = report["audit"] == true;
        summary(&view.root, report, &show, &view.page());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_text_and_urls_do_not_interpret_escape_sequences() {
        let src = "\x1b]8;;https://invalid.invalid\u{7}\nhi\u{202e}";
        let message = clean(src);
        assert!(message.contains("\\u{1b}"));
        assert!(!message.chars().any(|c| c.is_control() || c == '\u{202e}'));
        #[cfg(unix)]
        assert_eq!(
            file_uri(Path::new("/work"), "a #\x1b.rs").as_deref(),
            Some("file:///work/a%20%23%1B.rs")
        );
    }
}
