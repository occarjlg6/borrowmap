//! Text streams in the order a developer reads it: source, checked changes,
//! then the command for the first choice. Short output is quickfix-compatible.
use serde_json::Value;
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

fn location(p: &Value) -> String {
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

fn width() -> usize {
    env::var("COLUMNS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(if io::stdout().is_terminal() { 88 } else { 108 })
        .clamp(48, 160)
}

fn role(p: &Value) -> &'static str {
    match p["role"].as_str().unwrap_or("") {
        "conflict" => "1;31",
        "signature" => "1;35",
        "move" | "origin" | "capture" => "1;36",
        _ => "1;33",
    }
}

fn source_line(n: usize, p: &Value, root: &Path, label: &str, left: usize) -> String {
    if p["file_only"] == true {
        return format!("  {label}\n");
    }
    let line = p["line"].as_u64().unwrap_or(1).max(1);
    let col = p["col"].as_u64().unwrap_or(1);
    let col_end = p["end_col"].as_u64().unwrap_or(col + 1);
    let raw = p["text"].as_str().unwrap_or("");
    let start = (col.saturating_sub(1) as usize).min(raw.chars().count());
    let len = if p["end_line"].as_u64().unwrap_or(line) > line {
        raw.len()
    } else {
        col_end.saturating_sub(col) as usize
    };
    let mut chars = raw.chars();
    let before = clean(&chars.by_ref().take(start).collect::<String>());
    let marked = clean(&chars.by_ref().take(len).collect::<String>());
    let after = clean(&chars.collect::<String>());
    let color = role(p);
    let pos = format!("{line:>left$}");
    let file = p["file"].as_str().unwrap_or_default();
    let num = link(root, file, &style("36", &pos));
    let msg = if label.is_empty() {
        String::new()
    } else {
        format!("({}) {label}", n + 1)
    };
    let mut out = format!(" {num} │ {before}{}{after}", style(color, &marked));
    let size = before.chars().count() + marked.chars().count() + after.chars().count();
    let at = (width() * 55 / 100).max(size + 2);
    if msg.is_empty() && interactive() {
        out.push('\n');
    } else if interactive() && left + at + msg.chars().count() + 4 <= width() {
        out.push_str(&format!(
            "{}{}\n",
            " ".repeat(at - size),
            style(color, &msg)
        ));
    } else {
        let marker = format!(
            "{}{}",
            " ".repeat(before.chars().count()),
            "^".repeat(marked.chars().count().max(1))
        );
        let gap = if msg.is_empty() {
            String::new()
        } else if left + marker.chars().count() + msg.chars().count() + 5 <= width() {
            " ".into()
        } else {
            format!("\n {:left$} │ ", "")
        };
        out.push_str(&format!(
            "\n {:left$} │ {}{gap}{}\n",
            "",
            style(color, &marker),
            style(color, &msg)
        ));
    }
    out
}

pub fn cause(root: &Path, case: &Value, short: bool) {
    if short {
        return;
    }
    let pins = list(&case["pins"]);
    let head = primary(case);
    let kind = if case["kind"] == "audit" {
        "audit"
    } else {
        "error"
    };
    let title = style(
        if kind == "audit" { "1;36" } else { "1;31" },
        &format!("{kind}[{}]:", code(case)),
    );
    let mut out = format!("\n{title} {}\n", style("1", &text(&case["title"])));
    let left = pins
        .iter()
        .map(|p| p["line"].to_string().len())
        .max()
        .unwrap_or(1)
        .max(2);
    let mut files = vec![head["file"].as_str().unwrap_or("")];
    for p in pins {
        if let Some(file) = p["file"].as_str() {
            if !files.contains(&file) {
                files.push(file);
            }
        }
    }
    for (i, file) in files.iter().enumerate() {
        let group = pins
            .iter()
            .enumerate()
            .filter(|(_, p)| p["file"] == *file)
            .collect::<Vec<_>>();
        let Some((_, first)) = group.first() else {
            continue;
        };
        let pos = if i == 0 { head } else { first };
        out.push_str(&format!(
            "  {} {}",
            style("36", "-->"),
            link(root, file, &style("1;36", &location(pos)))
        ));
        if i == 0 && !text(&case["function"]).is_empty() {
            out.push_str(&format!("   in fn {}", text(&case["function"])));
        }
        out.push('\n');
        for (n, p) in group {
            let label = if kind == "audit" && p["label"] == case["title"] {
                String::new()
            } else if p["role"] == "signature" && case["lens"]["argument"].is_string() {
                format!("return tied to `{}`", text(&case["lens"]["argument"]))
            } else {
                text(&p["label"])
            };
            out.push_str(&source_line(n, p, root, &label, left));
        }
    }
    if case["lens"]["argument"].is_string() && !pins.iter().any(|p| p["role"] == "signature") {
        out.push_str(&format!(
            "  = {} ties its result to `{}`\n",
            text(&case["lens"]["callee"]),
            text(&case["lens"]["argument"])
        ));
    }
    emit(&out);
}

fn wrap(text: &str, len: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        if lines.last().unwrap().chars().count() + 1 + word.chars().count() > len
            && !lines.last().unwrap().is_empty()
        {
            lines.push(String::new());
        }
        if !lines.last().unwrap().is_empty() {
            lines.last_mut().unwrap().push(' ');
        }
        for c in word.chars() {
            if lines.last().unwrap().chars().count() >= len {
                lines.push(String::new());
            }
            lines.last_mut().unwrap().push(c);
        }
    }
    lines
}

fn columns(id: &str, title: &str, cost: &str, proof: &str, heading: bool) -> String {
    let total = width();
    let len1 = total * 42 / 100;
    let len2 = total * 31 / 100;
    let len3 = total - len1 - len2 - 5;
    let a = wrap(title, len1 - 2);
    let b = wrap(cost, len2 - 2);
    let c = wrap(proof, len3);
    let mut out = String::new();
    for i in 0..a.len().max(b.len()).max(c.len()) {
        let val = |arr: &Vec<String>| arr.get(i).cloned().unwrap_or_default();
        let line = format!(
            " {:>3} {:len1$}{:len2$}{}",
            if i == 0 { id } else { "" },
            val(&a),
            val(&b),
            style(if heading { "1" } else { "32" }, &val(&c))
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

pub fn heading(short: bool) {
    if !short {
        emit(&format!(
            "\n{}",
            style(
                "1",
                &columns("#", "Checked changes", "Trade-off", "Verification", true)
            )
        ));
    }
}

pub fn section(tier: &str, short: bool) {
    if short {
        return;
    }
    let (color, label) = match tier {
        "local" => ("36", "Local changes"),
        "review" => ("33", "Review behavior or API changes carefully"),
        _ => ("31", "Review only · unavailable to apply"),
    };
    emit(&format!("  {}\n", style(color, label)));
}

fn diff(fix: &Value, compact: bool) -> String {
    let mut out = String::new();
    let mut changed = 0;
    let lines = fix["patch"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .collect::<Vec<_>>();
    for (i, line) in lines.iter().enumerate() {
        if compact && (changed >= 6 || i >= 15) {
            out.push_str(&format!(
                "     … {} more lines · cargo borrowmap show {}\n",
                lines.len() - i,
                fix["number"]
            ));
            break;
        }
        let color = if line.starts_with("--- ") || line.starts_with("+++ ") {
            "1"
        } else if line.starts_with('+') {
            changed += 1;
            "32"
        } else if line.starts_with('-') {
            changed += 1;
            "31"
        } else if line.starts_with("@@") {
            "36"
        } else {
            "0"
        };
        if compact {
            out.push_str("     ");
        }
        out.push_str(&style(color, &clean(line)));
        out.push('\n');
    }
    out
}

pub fn show(f: &Value) {
    let mut out = format!(
        "{} · {}\n{} · {}\nChecked packages  {}\n",
        f["number"],
        text(&f["title"]),
        text(&f["cost"]),
        text(&f["proof"]),
        text(&f["scope"])
    );
    for r in list(&f["risks"]) {
        out.push_str(&format!("  {}\n", text(r)));
    }
    if f["tests"].is_object() {
        out.push_str(&format!(
            "Tests  {} → {}\n",
            text(&f["tests"]["before"]),
            text(&f["tests"]["after"])
        ));
    } else {
        out.push_str("Tests were not requested.\n");
    }
    out.push_str(&diff(f, false));
    emit(&out);
}

pub fn fix(root: &Path, fix: &Value, short: bool, first_choice: bool) {
    if short || fix["check"] != "ok" {
        return;
    }
    let id = fix["number"]
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let mut out = if fix["number"].is_null() && fix["patch"] == "" {
        format!("  {} · {}\n", text(&fix["cost"]), text(&fix["proof"]))
    } else {
        columns(
            &id,
            &text(&fix["title"]),
            &text(&fix["cost"]),
            &text(&fix["proof"]),
            false,
        )
    };
    let first = &fix["edits"][0];
    if first["file"].is_string() {
        let at = link(
            root,
            first["file"].as_str().unwrap(),
            &style("36", &location(first)),
        );
        let scope = text(&fix["scope"]);
        out.push_str(&format!("     {at} · checked {scope}\n"));
    }
    if list(&fix["addresses"]).len() > 1 {
        out.push_str(&format!(
            "     One change addresses {} diagnostics.\n",
            list(&fix["addresses"]).len()
        ));
    }
    if fix["tier"] == "review" || first_choice {
        for risk in list(&fix["risks"]) {
            for line in wrap(&text(risk), width() - 5) {
                out.push_str(&format!("     {}\n", style("33", &line)));
            }
        }
    }
    if first_choice && !id.is_empty() {
        out.push_str(&diff(fix, true));
    }
    if id.is_empty() && fix["patch"] != "" {
        out.push_str(&format!("     {}\n", style("33", "Review only")));
    }
    if fix["tests"]["after"].is_string() {
        out.push_str(&format!(
            "     Tests  {} → {}\n",
            text(&fix["tests"]["before"]),
            text(&fix["tests"]["after"])
        ));
        let failures = list(&fix["tests"]["after_failures"]);
        if !failures.is_empty() {
            let names = failures.iter().map(text).collect::<Vec<_>>().join(", ");
            out.push_str(&format!("     {}\n", style("31", &names)));
        }
    }
    emit(&out);
}

pub fn finish(case: &Value, short: bool, token: &str) {
    let fixes = list(&case["fixes"]);
    let checked = fixes.iter().any(|f| f["check"] == "ok");
    let accepted = fixes
        .iter()
        .find(|f| f["check"] == "ok" && f["number"].is_u64());
    let command =
        accepted.map(|f| format!("cargo borrowmap apply {} --report {token}", f["number"]));
    if short {
        let tail = match (accepted, command) {
            (Some(f), Some(_)) if f["tier"] == "review" => format!(
                " | Review {} | cargo borrowmap show {} --report {token}",
                text(&f["cost"]),
                f["number"]
            ),
            (Some(f), Some(cmd)) => {
                format!(" | {} | {} | {cmd}", text(&f["title"]), text(&f["cost"]))
            }
            _ if checked => "| Review only".to_owned(),
            _ => text(&case["guidance"]),
        };
        let line = format!(
            "{}: {} {} {}",
            location(primary(case)),
            code(case),
            text(&case["title"]),
            tail
        );
        emit(&format!("{}\n", line.trim_end()));
        return;
    }
    let mut out = String::new();
    if case["lens"]["experiment"] == "accepted" {
        out.push_str(&format!(
            "  = rustc accepted removing the tie to `{}` for this check\n",
            text(&case["lens"]["argument"])
        ));
    }
    for f in fixes.iter().filter(|f| f["check"] != "ok") {
        let fresh = list(&f["new_errors"]);
        let msg = if fresh.is_empty() {
            f["error"]
                .as_str()
                .and_then(|message| message.lines().find(|line| !line.trim().is_empty()))
                .map(clean)
                .unwrap_or_else(|| text(&f["proof"]))
        } else {
            fresh
                .iter()
                .map(|e| {
                    format!(
                        "{} {} {}",
                        location(&e["location"]),
                        text(&e["code"]),
                        text(&e["title"])
                    )
                })
                .collect::<Vec<_>>()
                .join("\n    ")
        };
        out.push_str(&format!(
            "  {} · {}\n    {}\n",
            style("33", &text(&f["check"])),
            text(&f["title"]),
            msg
        ));
    }
    if let (Some(cmd), Some(choice)) = (command, accepted) {
        let n = &choice["number"];
        if choice["tier"] == "review" {
            out.push_str(&format!("\n  Review the trade-off before applying.\n  Inspect #{n}  cargo borrowmap show {n} --report {token}\n"));
        } else {
            out.push('\n');
            if let Some(other) = fixes
                .iter()
                .filter_map(|f| f["number"].as_u64())
                .find(|id| Some(*id) != n.as_u64())
            {
                out.push_str(&format!(
                    "  Inspect #{other}  cargo borrowmap show {other} --report {token}\n"
                ));
            }
            out.push_str(&format!("  Apply #{n}    {}\n", style("1;36", &cmd)));
        }
    } else {
        if case["kind"] != "audit" && !checked {
            out.push_str(&format!("  No local fix found · {} tried\n", fixes.len()));
        }
        if let Some(n) = case["omitted_candidates"].as_u64() {
            emit(&format!(
                "  Skipped {n} additional candidates at the six-candidate limit.\n"
            ));
        }
        if let Some(hint) = case["guidance"].as_str() {
            out.push_str(&format!("  {}\n", clean(hint)));
        }
    }
    emit(&out);
}

pub fn summary(root: &Path, report: &Value, short: bool, html: Option<&Path>) {
    let cases = list(&report["cases"]);
    let other = list(&report["other"]);
    for c in other {
        if short {
            emit(&format!(
                "{}: {} {}\n",
                location(primary(c)),
                code(c),
                text(&c["title"])
            ));
        } else {
            cause(root, c, false);
        }
    }
    if short {
        return;
    }
    if report["audit"] == true {
        let count = |category: &str| cases.iter().filter(|c| c["category"] == category).count();
        if count("copy") > 0 {
            emit("\n  Review behavior before applying. Removing a copy can change side effects.\n");
        }
        if count("public") > 0 {
            emit("  Review downstream callers before changing a public signature.\n");
        }
        emit(&format!(
            "\nAudit · {} examined · copies {} · private signatures {} · public API decisions {}\n",
            report["examined"].as_u64().unwrap_or_default(),
            count("copy"),
            count("private"),
            count("public")
        ));
    } else if cases.is_empty() && other.is_empty() {
        emit(if report["ok"] == true {
            "cargo check passed · no ownership errors\n"
        } else {
            "No ownership diagnostics available.\n"
        });
    } else if cases.len() > 1 || !other.is_empty() {
        emit(&format!(
            "\n{} ownership {} · {} other {}\n",
            cases.len(),
            if cases.len() == 1 { "error" } else { "errors" },
            other.len(),
            if other.len() == 1 { "error" } else { "errors" }
        ));
    }
    if !other.is_empty() {
        emit("  Resolve these compiler errors first. They can hide ownership diagnostics. Rerun cargo borrowmap after editing.\n");
    }
    if cases.len() > 1 && report["audit"] != true {
        let mut shown = std::collections::BTreeSet::new();
        for case in cases {
            let best = list(&case["fixes"])
                .iter()
                .find(|f| f["number"].is_number());
            let decision = match best {
                Some(f) if shown.insert(f["number"].as_u64().unwrap()) => {
                    format!("show {} · {}", f["number"], text(&f["title"]))
                }
                Some(f) => format!("same change as #{}", f["number"]),
                None => "manual review".into(),
            };
            emit(&format!(
                "  {} · {} · {decision}\n",
                code(case),
                location(primary(case))
            ));
        }
    }
    if !cases.is_empty() && !report["tests"].is_object() {
        emit("  Tests were not requested. Rerun with --verify-tests to run project tests.\n");
    } else if report["tests"].is_object() {
        emit(&format!(
            "  Baseline tests · {}\n",
            text(&report["tests"]["summary"])
        ));
    }
    if let Some(path) = html {
        let raw = path.to_string_lossy();
        emit(&format!("  Report  {}\n", link(root, &raw, &clean(&raw))));
    }
}

/// Keep non-interactive/JSON streams quiet. Delay the first status until
/// the user has spent 400 ms waiting, even across many short Cargo calls.
pub fn run_command(
    cmd: &mut std::process::Command,
    purpose: &str,
    quiet: bool,
) -> io::Result<std::process::Output> {
    use std::sync::{mpsc, OnceLock};
    use std::time::{Duration, Instant};
    static START: OnceLock<Instant> = OnceLock::new();
    if quiet || !io::stderr().is_terminal() || env::var("TERM").as_deref() == Ok("dumb") {
        return cmd.output();
    }
    let delay =
        Duration::from_millis(400).saturating_sub(START.get_or_init(Instant::now).elapsed());
    std::thread::scope(|scope| {
        let (done, wait) = mpsc::channel::<()>();
        scope.spawn(move || {
            if matches!(
                wait.recv_timeout(delay),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                let label = clean(purpose).chars().take(62).collect::<String>();
                eprint!("\r[borrowmap] {label}…");
                let _ = wait.recv();
                eprint!("\r\x1b[2K");
            }
        });
        let result = cmd.output();
        drop(done);
        result
    })
}

pub fn relation(case: &Value, short: bool) {
    if short {
        return;
    }
    if case["lens"].is_object() {
        let lens = &case["lens"];
        emit(&format!(
            "  = {} ties its result to `{}` · {}\n",
            text(&lens["callee"]),
            text(&lens["argument"]),
            text(&lens["basis"])
        ));
    }
    for p in list(&case["pins"])
        .iter()
        .filter(|p| p["role"] == "signature" || p["callee"] == true)
    {
        emit(&format!("  = {} · {}\n", location(p), text(&p["label"])));
        if !text(&p["text"]).is_empty() {
            emit(&format!("    {}\n", text(&p["text"]).trim()));
        }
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
