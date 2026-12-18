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

/// Whether BorrowMap can make this change for the person. "By hand" is
/// the report's "Review only": the patch is shown, never written. A fix
/// that the tests stopped is no advice to follow by hand, and "Not offered"
/// would be untrue of a fix on screen. Both read "Cannot apply".
pub(super) fn label(app: &App, f: &Value) -> &'static str {
    if app.consumed.is_some() || app.report()["application"].is_object() {
        "Read only"
    } else if by_hand(f) {
        "By hand"
    } else {
        match actions::label(f) {
            "Review only" | "Not offered" => "Cannot apply",
            other => other,
        }
    }
}

/// A change that compiles and that the person may make on their own.
pub(super) fn by_hand(f: &Value) -> bool {
    f["permission"] == "review-only" && !actions::tests_block(&f["tests"])
}

/// Code that does not compile has no tests to run before a fix. That is
/// expected, and it is not a result to list.
fn unbuilt(t: &Value) -> bool {
    t["passed"] == 0 && !list(&t["skipped"]).is_empty() && list(&t["protected"]).is_empty()
}

/// The tests as they are, before any fix.
pub(super) fn before(t: &Value) -> String {
    if unbuilt(t) {
        "Could not run, because the code does not compile yet".into()
    } else {
        string(&t["summary"]).to_owned()
    }
}

pub(super) fn proof(f: &Value) -> String {
    let compiler = f["compiler_proof"].as_str().unwrap_or(string(&f["proof"]));
    format!("{compiler} · {}", string(&f["tests_label"]))
}

/// How loud a short verdict should be on screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tone {
    Good,
    Quiet,
    Warn,
    Bad,
}

pub(super) fn passes(n: u64) -> String {
    if n == 1 {
        "1 test passes".into()
    } else {
        format!("{n} tests pass")
    }
}

/// The compiler's answer for one fix, in two words when it is the usual one.
pub(super) fn compile_chip(f: &Value) -> (Tone, String) {
    let proof = f["compiler_proof"].as_str().unwrap_or(string(&f["proof"]));
    if f["check"] != "ok" {
        return (
            Tone::Warn,
            if proof.is_empty() {
                "not compiler checked".to_owned()
            } else {
                proof.to_owned()
            },
        );
    }
    if proof.is_empty() || proof.starts_with("rustc ok") {
        (Tone::Good, "✓ compiles".into())
    } else if proof.starts_with("resolved") {
        // Other errors are still there, so the project cannot build yet.
        // The explanation says how many are left.
        (Tone::Good, "✓ fixes this error".into())
    } else {
        (Tone::Quiet, proof.to_owned())
    }
}

/// An audit suggests changes. A check offers fixes.
pub(super) fn noun(report: &Value) -> &'static str {
    noun_of(report["audit"] == true)
}

/// A check offers fixes. An audit has nothing broken to fix, so it offers
/// changes.
pub(super) fn noun_of(audit: bool) -> &'static str {
    if audit {
        "change"
    } else {
        "fix"
    }
}

/// What the tests said about one fix, without the vocabulary of the report.
pub(super) fn test_chip(report: &Value, f: &Value) -> (Tone, String) {
    let t = &f["tests"];
    let passed = t["passed"].as_u64().unwrap_or_default();
    let failed = t["new_failures"].as_u64().unwrap_or_default();
    let label = || string(&f["tests_label"]).to_owned();
    match string(&f["tests_verdict"]) {
        "not-requested" => (Tone::Quiet, "tests off".into()),
        "not-run" if waits(f) => (Tone::Quiet, "not tested yet".into()),
        "not-run" => (Tone::Quiet, "not tested".into()),
        // Broken code has no tests to run first. Passing with the fix is
        // the whole result there, not a weaker one.
        "passed" | "after-only" => (Tone::Good, format!("✓ {}", passes(passed))),
        "new-failure" | "failed-after" => (
            Tone::Bad,
            format!(
                "✗ {failed} test{}",
                if failed == 1 { " fails" } else { "s fail" }
            ),
        ),
        "none-ran" if passed > 0 => (Tone::Warn, label()),
        "none-ran" if narrowed(report) => (Tone::Warn, "no tests ran".into()),
        "none-ran" => (Tone::Quiet, "no tests found".into()),
        "existing-failures" => (Tone::Warn, "tests already failing".into()),
        "timeout" => (Tone::Warn, "tests ran out of time".into()),
        "incomplete" => (Tone::Warn, "tests did not finish".into()),
        "skipped" => (Tone::Warn, "some tests skipped".into()),
        "custom-harness" => (Tone::Quiet, "custom test harness passed".into()),
        "" => (Tone::Quiet, String::new()),
        _ => (Tone::Warn, label()),
    }
}

/// Other errors still stop the build, so no test could run on this fix.
/// The tests run on the fix that clears the last error.
pub(super) fn waits(f: &Value) -> bool {
    f["check"] == "ok"
        && f["tests_verdict"] == "not-run"
        && !f["tests"].is_object()
        && !f["advisory"].is_string()
        && f["remaining"].as_u64().is_some_and(|n| n > 0)
}

/// The person asked for fewer tests than the default, so "none ran" may be
/// the choice and not the project.
pub(super) fn narrowed(report: &Value) -> bool {
    let run = &report["invocation"];
    run["unit_only"] == true
        || run["test_scope"].as_str().is_some_and(|s| s != "selected")
        || !list(&report["tests"]["protected"]).is_empty()
}

pub(super) fn warnings(f: &Value) -> Vec<String> {
    let mut notes = vec![];
    for risk in [&f["summary_warning"], &f["advisory"]]
        .into_iter()
        .chain(list(&f["risks"]))
    {
        // A summary can quote the risk that follows it. Say each thing once.
        if let Some(text) = risk.as_str().filter(|s| !s.is_empty()) {
            if !notes.iter().any(|seen: &String| seen.contains(text)) {
                notes.push(format!("! {text}"));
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

fn mark(tone: Tone) -> &'static str {
    match tone {
        Tone::Good => "✓ ",
        Tone::Bad => "✗ ",
        Tone::Warn => "! ",
        Tone::Quiet => "",
    }
}

/// What the tests said about one fix, as a sentence that stands on its own.
/// `inside` the Tests dialog the way to its options is one key, not two, and
/// a narrowed choice is already pointed out there.
pub(super) fn test_sentence(report: &Value, f: &Value, inside: bool) -> (Tone, String) {
    let t = &f["tests"];
    let it = noun(report);
    let passed = t["passed"].as_u64().unwrap_or_default();
    let n = t["new_failures"].as_u64().unwrap_or_default();
    let fail = if n == 1 {
        "1 test fails".to_owned()
    } else {
        format!("{n} tests fail")
    };
    let options = match (inside, narrowed(report)) {
        (false, _) => " Press t, then o, to choose which tests run.",
        (true, false) => " o shows the options.",
        (true, true) => "",
    };
    match string(&f["tests_verdict"]) {
        "not-requested" => (
            Tone::Quiet,
            "Not tested. Tests were off when this was checked.".into(),
        ),
        "not-run" if f["check"] != "ok" => (
            Tone::Quiet,
            format!("Not tested, because this {it} did not pass the compiler check."),
        ),
        "not-run" if f["advisory"].is_string() => (
            Tone::Quiet,
            format!("Not tested, because BorrowMap does not apply this {it} for you."),
        ),
        "not-run" if waits(f) => {
            let rest = f["remaining"].as_u64().unwrap_or_default();
            (
                Tone::Quiet,
                format!(
                    "Not tested yet. {} still {} the build, so your tests cannot run. They run on the fix that clears the last error.",
                    if rest == 1 {
                        "1 other error".to_owned()
                    } else {
                        format!("{rest} other errors")
                    },
                    if rest == 1 { "stops" } else { "stop" }
                ),
            )
        }
        "not-run" => (Tone::Quiet, format!("This {it} was not tested.")),
        "passed" if t["before"] == t["after"] => (
            Tone::Good,
            format!("{} with this {it}, the same as before it.", passes(passed)),
        ),
        "passed" => (Tone::Good, format!("{} with this {it}.", passes(passed))),
        "after-only" => (
            Tone::Good,
            format!(
                "{} with this {it}. The tests could not run before it, because the code did not compile.",
                passes(passed)
            ),
        ),
        "new-failure" if t["uncompared_failures"].as_u64().unwrap_or_default() == 0 => (
            Tone::Bad,
            format!("{fail} with this {it}, and passed before it."),
        ),
        "failed-after" if !list(&t["before_skipped"]).is_empty() => (
            Tone::Bad,
            format!(
                "{fail} with this {it}. The tests could not run before it, because the code did not compile."
            ),
        ),
        "failed-after" => (
            Tone::Bad,
            format!("{fail} with this {it}. There is no result from before it to compare."),
        ),
        "new-failure" => (
            Tone::Bad,
            format!("{fail} with this {it}. Some of them could not run before it."),
        ),
        "none-ran" if passed > 0 => (
            Tone::Warn,
            format!(
                "{} elsewhere, but no test ran in {}, which this {it} changes.",
                passes(passed),
                joined(&t["empty_edited"])
            ),
        ),
        "none-ran" if report["invocation"]["unit_only"] == true => (
            Tone::Warn,
            format!("No tests ran. Only unit tests were chosen and this code has none.{options}"),
        ),
        "none-ran" if narrowed(report) => (
            Tone::Warn,
            format!("No tests ran in the chosen packages.{options}"),
        ),
        "none-ran" => (
            Tone::Quiet,
            format!("No tests found, so only the compiler checked this {it}."),
        ),
        "existing-failures" => (
            Tone::Warn,
            format!("Some tests already fail without this {it}. It adds no new failure."),
        ),
        "timeout" => (
            Tone::Warn,
            format!(
                "The tests ran out of time ({}s for each command).{options}",
                report["invocation"]["test_timeout"].as_u64().unwrap_or(300)
            ),
        ),
        "incomplete" => (
            Tone::Warn,
            "The tests did not finish, so there is no result to compare.".into(),
        ),
        "feature-mismatch" => (
            Tone::Warn,
            "The tests were built without a feature that the compiler check used.".into(),
        ),
        "outside-scope" => (
            Tone::Warn,
            format!("This {it} touches a package that the chosen tests leave out.{options}"),
        ),
        "skipped" => (Tone::Warn, "Some tests were skipped.".into()),
        "custom-harness" => (
            Tone::Quiet,
            "A custom test harness passed. It reports no counts.".into(),
        ),
        _ => (Tone::Warn, format!("{}.", string(&f["tests_label"]))),
    }
}

fn place(c: &Value) -> String {
    let function = string(&c["function"]);
    let at = location(primary(c));
    if function.is_empty() {
        at
    } else {
        format!("{function} · {at}")
    }
}

/// The answer to "what is this, is it safe and what do I do". Every other
/// recorded detail follows only when the person asks for more.
pub(super) fn why(app: &App, more: bool) -> Vec<String> {
    let r = app.report();
    let c = app.current();
    let f = app.selected();
    let audit = c["kind"] == "audit";
    let mut lines = vec![];
    // The error itself is on the screen behind this answer. It leads only
    // when there is no fix to talk about, and follows on request otherwise.
    let problem = |lines: &mut Vec<String>| {
        section(lines, "The problem");
        lines.push(
            format!("{}  {}", string(&c["code"]), string(&c["title"]))
                .trim()
                .to_owned(),
        );
        lines.push(dim(&place(c)));
        if let Some(cause) = c["cause"].as_str().filter(|s| !s.is_empty()) {
            lines.push(cause.to_owned());
        }
    };
    if f.is_null() {
        problem(&mut lines);
        section(&mut lines, "What BorrowMap found");
        lines.push("No fix passed the compiler check, so there is nothing to apply.".into());
        if let Some(guidance) = c["guidance"].as_str().filter(|s| !s.is_empty()) {
            lines.push(guidance.to_owned());
        }
        section(&mut lines, "What to do");
        lines.push("Fix this one by hand. o shows the full compiler message.".into());
        if more {
            lines.push(String::new());
            lines.extend(scope(r));
        }
        return lines;
    }
    let choices = app.matches();
    let at = choices
        .iter()
        .position(|i| *i == app.cursor.fix)
        .unwrap_or(0);
    let others = if choices.len() > 1 {
        " ←→ shows the others."
    } else {
        ""
    };
    if audit {
        section(&mut lines, "The suggestion");
        let title = string(&c["title"]);
        lines.push(
            title
                .split_once(" · ")
                .map_or(title, |(_, action)| action)
                .to_owned(),
        );
        // A comparison of builds lists the same change once for each build.
        let kind = if f["configuration"].is_string() {
            "Build"
        } else {
            "Version"
        };
        lines.push(dim(&if choices.len() > 1 {
            format!(
                "{kind} {} of {} · {}.{others}",
                at + 1,
                choices.len(),
                place(c)
            )
        } else {
            place(c)
        }));
    } else {
        section(&mut lines, "This fix");
        lines.push(string(&f["title"]).to_owned());
        let code = string(&c["code"]);
        let target = format!(
            "{} at {}",
            if code.is_empty() { "the error" } else { code },
            location(primary(c))
        );
        lines.push(dim(&if choices.len() > 1 {
            format!("Fix {} of {} for {target}.{others}", at + 1, choices.len())
        } else {
            format!("The fix for {target}.")
        }));
    }
    section(&mut lines, "Is it safe?");
    lines.push(dim(
        "BorrowMap tried this change in a private copy of your project.",
    ));
    let (tone, proof) = compile_chip(f);
    // Several packages read as a list: "checkout, stock and worker build".
    let (scope_name, several) = match string(&f["scope"]).rsplit_once(", ") {
        Some((head, last)) => (format!("{head} and {last}"), true),
        None => (string(&f["scope"]).to_owned(), false),
    };
    // Working code still builds. Broken code builds for the first time.
    let builds = match (audit, several) {
        (true, true) => "still build",
        (true, false) => "still builds",
        (false, true) => "build",
        (false, false) => "builds",
    };
    let rest = f["remaining"].as_u64().unwrap_or_default();
    lines.push(match tone {
        Tone::Good if rest > 0 => kv(
            "✓ Compiler",
            &format!(
                "This error is gone with this change. {rest} other error{} left.",
                if rest == 1 { " is" } else { "s are" }
            ),
        ),
        Tone::Good if !scope_name.is_empty() => kv(
            "✓ Compiler",
            &format!("{scope_name} {builds} with this change."),
        ),
        Tone::Good => kv(
            "✓ Compiler",
            &format!("The project {builds} with this change."),
        ),
        Tone::Quiet => kv("✓ Compiler", &format!("{}.", proof.trim_end_matches('.'))),
        _ => kv(
            "✗ Compiler",
            format!("{}. {}", proof.trim_end_matches('.'), string(&f["error"])).trim(),
        ),
    });
    let (tone, sentence) = test_sentence(r, f, false);
    lines.push(kv(&format!("{}Tests", mark(tone)), &sentence));
    let manual = f["permission"] == "review-only";
    let blocked = actions::tests_block(&f["tests"]);
    // The Tests row already says what the tests found.
    let notes = warnings(f)
        .into_iter()
        .filter(|note| !blocked || note.strip_prefix("! ") != f["tests_label"].as_str())
        .collect::<Vec<_>>();
    for (n, note) in notes.iter().enumerate() {
        let text = note.strip_prefix("! ").unwrap_or(note);
        let label = if n == 0 && manual && !blocked {
            "! By hand"
        } else {
            "! Note"
        };
        lines.push(kv(label, text));
    }
    section(&mut lines, "What to do");
    let file = joined(&f["modified_files"]);
    if let Some(reason) = app.locked() {
        lines.push(reason.to_owned());
    } else if blocked {
        let other = if choices.len() > 1 {
            "Look at the other fixes with ←→, or press"
        } else {
            "Press"
        };
        lines.push(match string(&f["tests_verdict"]) {
            "new-failure" | "failed-after" => format!(
                "A test fails with this {}, so BorrowMap will not apply it. {other} t to see which test fails.",
                noun(r)
            ),
            "timeout" => format!(
                "The tests ran out of time, so BorrowMap cannot tell if this {} is safe and will not apply it. {other} t, then o, to run fewer tests.",
                noun(r)
            ),
            _ => format!(
                "The tests gave no clear answer, so BorrowMap cannot tell if this {} is safe and will not apply it. {other} t to see what happened.",
                noun(r)
            ),
        });
    } else {
        match string(&f["permission"]) {
            "can-apply" => lines.push(format!(
                "Press a to apply this {}. You see every edit first, and u undoes it.",
                noun(r)
            )),
            "read-first" => lines.push(format!(
                "Read the {} above. If that is fine for your code, press a. You confirm by typing its number.",
                if warnings(f).len() == 1 { "note" } else { "notes" }
            )),
            "review-only" if r["matrix"].is_object() => {
                lines.push(
                    "This result compares builds, so BorrowMap does not write the change from here."
                        .into(),
                );
                lines.push(
                    "M lists the builds, each with the command that audits it alone. That audit checks this change on its own."
                        .into(),
                );
                lines.push("y copies the patch, if you would rather make the change by hand.".into());
            }
            "review-only" => {
                lines.push("BorrowMap will not write this one for you, because of the note above.".into());
                lines.push(format!(
                    "If the change is right for your code, make it yourself in {}. y copies the patch.",
                    if file.is_empty() { "your editor" } else { &file }
                ));
                lines.push("Then press r to check again.".into());
            }
            _ => lines.push(
                "This attempt is not offered, so there is nothing to apply. Fix this one by hand."
                    .into(),
            ),
        }
    }
    if more {
        if !audit {
            problem(&mut lines);
        }
        lines.push(String::new());
        lines.extend(details(app));
    }
    lines
}

/// Everything recorded about the selected fix, for a person who wants it.
fn details(app: &App) -> Vec<String> {
    let mut lines = vec![];
    let f = app.selected();
    section(&mut lines, "Compiler check");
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
            _ => "Other errors observed",
        };
        lines.push(dim(&if n == 0 && basis.starts_with("Other") {
            "No other errors remain.".to_owned()
        } else {
            format!("{basis}: {n}")
        }));
        if let Some(observed) = f["batch_remaining"].as_u64() {
            lines.push(dim(&format!(
                "Other errors in the combined check: {observed}"
            )));
        }
    }
    if f["verified_solo"] == true {
        lines.push(dim("Checked on its own."));
    } else if let Some(n) = f["batch"].as_u64().filter(|n| *n > 1) {
        lines.push(dim(&format!(
            "Checked in a batch of {n}. Applying a selection rechecks it."
        )));
    }
    field(&mut lines, "Priority", &app.current()["impact_reason"]);
    let configurations = crate::terminal::configuration_lines(app.report(), app.current());
    if !configurations.is_empty() {
        section(&mut lines, "Configurations · M opens all builds");
        lines.extend(configurations);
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
    lines.extend(tests(&f["tests"], noun(app.report())));
    lines
}

/// The three steps of a run. Finished ones get a tick, the current one
/// stands out and the ones to come stay quiet.
pub(super) fn steps(audit: bool, tests: bool, at: u8, count: &str) -> Vec<String> {
    let names = if audit {
        [
            "Build your code as it is",
            "Try leaner versions in a private copy",
            "Run your tests on each one that compiles",
        ]
    } else {
        [
            "Check your code",
            "Try fixes in a private copy",
            "Run your tests on each fix that builds",
        ]
    };
    let mut rows = vec![];
    for (i, name) in names.into_iter().enumerate() {
        let n = i as u8 + 1;
        rows.push(if n == 3 && !tests {
            dim("  3  Tests are off · t turns them on")
        } else if n < at {
            kv(&format!("✓ {n}"), name)
        } else if n == at {
            format!("› {n}  {name}{count}")
        } else {
            dim(&format!("  {n}  {name}"))
        });
    }
    rows
}

/// A green compiler result is independent of test execution. Show the
/// strongest qualification of the tests as they are, including across matrix
/// builds. Three things are not problems to report: a project without tests,
/// a package that project policy leaves out, and code that could not be
/// tested before a fix because it did not compile.
pub(super) fn test_warning(report: &Value) -> Option<&'static str> {
    let narrow = narrowed(report) || report["matrix"].is_object();
    std::iter::once(&report["tests"])
        .chain(list(&report["matrix"]["rows"]).iter().map(|r| &r["tests"]))
        .filter(|t| t.is_object())
        .filter_map(|t| {
            let skipped = !list(&t["skipped"]).is_empty();
            if !list(&t["failures"]).is_empty() {
                Some((0, "Some tests fail"))
            } else if t["incomplete"] == true || t["timed_out"] == true {
                Some((1, "Tests did not finish"))
            } else if t["passed"] == 0 && list(&t["custom"]).is_empty() && narrow && !skipped {
                Some((2, "No tests ran"))
            } else {
                None
            }
        })
        .min()
        .map(|(_, warning)| warning)
}

/// The header's few words about tests, and whether they are a warning.
pub(super) fn tests_state(app: &App) -> (bool, String) {
    let r = app.report();
    // A narrower choice stays in view, so that "none ran" is no surprise.
    let name = |unit_only: bool| {
        if unit_only {
            "unit tests only"
        } else {
            "tests on"
        }
    };
    if let Some(next) = app.worker.as_ref().and_then(|w| w.analysis.as_ref()) {
        if app.fresh_run() {
            // The result on its way decides, not the one it replaces.
            let state = if next.tests {
                name(next.unit_only)
            } else {
                "tests off"
            };
            return (false, state.into());
        }
    }
    if let Some(warning) = test_warning(r) {
        return (true, warning.to_owned());
    }
    let on = if app.saved || r["matrix"].is_object() {
        r["invocation"]["tests"] == true || r["matrix"]["verify_tests"] == true
    } else {
        app.tests_on
    };
    if !on {
        return (false, "tests off".into());
    }
    let on = name(r["invocation"]["unit_only"] == true);
    let t = &r["tests"];
    if !t.is_object() {
        return (false, on.into());
    }
    let passed = t["passed"].as_u64().unwrap_or_default();
    if r["ok"] != true || !list(&t["skipped"]).is_empty() {
        // Code that does not compile yet has no result of its own. Each
        // fix carries the result of the tests that ran with it.
        (false, on.into())
    } else if passed > 0 {
        (false, format!("{on} · {}", passes(passed)))
    } else if list(&t["custom"]).is_empty() {
        (false, format!("{on} · none found"))
    } else {
        (false, on.into())
    }
}

/// Test counts in words. A target without tests says so instead of 0 · 0 · 0.
pub(super) fn counts(c: &Value) -> String {
    let n = |key: &str| c[key].as_u64().unwrap_or_default();
    let mut parts = vec![];
    if n("passed") > 0 {
        parts.push(format!("{} passed", n("passed")));
    }
    if n("failed") > 0 {
        parts.push(format!("{} failed", n("failed")));
    }
    if n("ignored") > 0 {
        parts.push(format!("{} ignored", n("ignored")));
    }
    if parts.is_empty() {
        "no tests".into()
    } else {
        parts.join(" · ")
    }
}

/// One row per kind of test, so that "none" is visibly about one kind and
/// not about the whole project.
fn kinds(t: &Value, unit_only: bool) -> Vec<String> {
    let mut rows = vec![];
    for (key, label, always) in [
        ("unit", "Unit tests", true),
        ("integration", "Integration tests", true),
        ("doc", "Doc tests", true),
        ("example", "Examples", false),
        ("bench", "Benchmarks", false),
    ] {
        let c = &t["by_kind"][key];
        let ran = ["passed", "failed", "ignored"]
            .iter()
            .any(|k| c[*k].as_u64().unwrap_or_default() > 0);
        let value = if ran {
            counts(c)
        } else if !always {
            continue;
        } else if unit_only && key != "unit" {
            "not run · only unit tests were chosen".into()
        } else if key == "doc" && t["doc_requested"] == false {
            "not run".into()
        } else {
            "none".into()
        };
        rows.push(kv(label, &value));
    }
    if !list(&t["custom"]).is_empty() {
        rows.push(kv("Custom harness", "ran · it reports no counts"));
    }
    rows
}

/// The few lines that name what went wrong, with the rest one key away.
fn test_problems(t: &Value, baseline: &Value, it: &str) -> Vec<String> {
    let mut rows = vec![];
    let mut seen = 0;
    for (side, key, label) in [
        (t, "new_failure_details", format!("✗ Fails with this {it}")),
        (
            t,
            "existing_failure_details",
            "! Already failing".to_owned(),
        ),
        (
            baseline,
            "failure_details",
            format!("! Fails without any {it}"),
        ),
    ] {
        for d in list(&side[key]) {
            seen += 1;
            if rows.len() < 4 {
                rows.push(kv(&label, string(&d["name"])));
            }
        }
    }
    if seen > rows.len() {
        rows.push(dim(&format!(
            "{} more. Enter lists every one.",
            seen - rows.len()
        )));
    }
    for (key, label) in [
        ("missing", format!("! Did not run with the {it}")),
        (
            "lost_features",
            "! Features missing in the test build".to_owned(),
        ),
        (
            "outside_selection",
            "! Changed package not tested".to_owned(),
        ),
        ("after_skipped", "! Skipped".to_owned()),
        (
            "untested_dependents",
            "! Affected, without tests".to_owned(),
        ),
        ("protected", "Left out by project policy".to_owned()),
    ] {
        let names = list(&t[key]);
        if let Some(first) = names.first() {
            let more = if names.len() > 1 {
                format!(" and {} more", names.len() - 1)
            } else {
                String::new()
            };
            rows.push(kv(&label, &format!("{}{more}", string(first))));
        }
    }
    for note in list(&t["errors"]).iter().take(2) {
        if let Some(text) = string(note).lines().find(|l| !l.trim().is_empty()) {
            rows.push(format!("! {}", text.trim()));
        }
    }
    rows
}

/// The one place for tests: whether they run, what they said about the
/// selected fix and what the project has. Settings stay behind `o`.
pub(super) fn tests_sheet(app: &App, o: &Options, options: bool) -> Vec<String> {
    if options {
        return test_options(app, o);
    }
    let r = app.report();
    let f = app.selected();
    let baseline = app.baseline_tests();
    let tested = r["invocation"]["tests"] == true || r["matrix"]["verify_tests"] == true;
    let mut lines = vec![];
    let watching = app.watch.is_some();
    let audit = if app.data.is_some() {
        r["audit"] == true
    } else {
        app.opt.audit
    };
    let it = noun_of(audit);
    // Working code builds with every change. Broken code builds only with
    // the fix for its last error, and no test can run before that.
    let runs = if audit {
        "BorrowMap runs your project's tests on every change that compiles, in a private copy."
    } else {
        "When a fix makes your project build, BorrowMap runs your tests on it, in a private copy."
    };
    match (app.tests_on, tested) {
        (true, true) => {
            lines.push("Tests are on.".to_owned());
            lines.push(dim(&format!("{runs} Your files are not touched.")));
        }
        (true, false) if watching => {
            lines.push("Tests are on, but Watch checks without them.".to_owned());
            lines.push(dim("Press r to check once with tests."));
        }
        (true, false) if app.data.is_none() => {
            lines.push("Tests are on.".to_owned());
            lines.push(dim(runs));
        }
        (true, false) => {
            lines.push("Tests are on, but this result was checked without them.".to_owned());
            lines.push(dim("Press r to check again with tests."));
        }
        (false, true) => {
            lines.push("Tests are off from the next check.".to_owned());
            lines.push(dim("The result on screen was still tested."));
        }
        (false, false) => {
            lines.push("Tests are off.".to_owned());
            lines.push(dim(&format!(
                "BorrowMap only checks that each {it} compiles. It does not run your tests.",
            )));
        }
    }
    if !app.tests_on {
        // Turning them on is the moment to say what a test can do.
        lines.push(String::new());
        lines.push(
            "t turns them on. Tests are your project's own code. They can change files and reach the network."
                .to_owned(),
        );
    }
    if tested && !f.is_null() {
        section(
            &mut lines,
            if r["audit"] == true {
                "This change"
            } else {
                "This fix"
            },
        );
        let (tone, sentence) = test_sentence(r, f, true);
        lines.push(format!("{}{sentence}", mark(tone)));
        lines.extend(test_problems(&f["tests"], baseline, it));
    } else if tested && baseline.is_object() {
        section(&mut lines, &format!("Without any {it}"));
        lines.push(before(baseline));
        lines.extend(test_problems(&Value::Null, baseline, it));
    } else if tested && app.data.is_some() {
        section(&mut lines, "This result");
        lines.push(format!(
            "No test ran, because there was no {it} to test. Tests run when BorrowMap has a {it} to try."
        ));
    }
    let shown = if f["tests"].is_object() {
        &f["tests"]
    } else {
        baseline
    };
    if shown.is_object() {
        section(&mut lines, "Your tests");
        lines.extend(kinds(shown, r["invocation"]["unit_only"] == true));
        if narrowed(r) {
            lines.push(dim(
                "Fewer tests than usual were chosen. o shows the options.",
            ));
        }
    }
    lines
}

/// Which tests run. Nothing here starts until the person presses y.
fn test_options(app: &App, o: &Options) -> Vec<String> {
    use args::TestScope::{Affected, Selected, Workspace};
    let pick = |on: bool, name: &str| format!("{} {name}", if on { "●" } else { "○" });
    let mut rows = vec![
        "Most projects never need these. They start with the next check.".to_owned(),
        String::new(),
    ];
    rows.push(kv(
        "Tab · Packages",
        &format!(
            "{}   {}   {}",
            pick(o.test_scope == Selected, "selected"),
            pick(o.test_scope == Affected, "affected"),
            pick(o.test_scope == Workspace, "workspace")
        ),
    ));
    rows.push(hint(match o.test_scope {
        Selected => "Test the packages that this check covers.",
        Affected => "Test only the packages an edit touches, and what depends on them.",
        Workspace => "Test every package in the workspace.",
    }));
    rows.push(kv(
        "i · Kinds",
        &format!(
            "{}   {}",
            pick(!o.unit_only, "all tests"),
            pick(o.unit_only, "unit tests only")
        ),
    ));
    rows.push(hint(if o.unit_only {
        "A project without unit tests then runs no tests."
    } else {
        "Unit tests, integration tests and doc tests."
    }));
    rows.push(kv(
        "Time limit",
        &format!("{}s for each test command", o.timeout()),
    ));
    field(
        &mut rows,
        "Left out by project policy",
        &app.report()["tests"]["protected"],
    );
    rows.push(String::new());
    rows.push(dim(
        "Tests are your project's own code. They can change files and reach the network.",
    ));
    rows
}

/// Every recorded detail of one test run, for a person who asks for it.
pub(super) fn tests(t: &Value, it: &str) -> Vec<String> {
    let mut lines = vec!["› Tests".into()];
    if !t.is_object() {
        lines.push("No tests ran for this. Press t to see why.".into());
        return lines;
    }
    if let Some(text) = t["before"].as_str() {
        lines.push(kv(
            &format!("Before the {it}"),
            if !list(&t["before_skipped"]).is_empty() && text.starts_with("No test results") {
                "Could not run, because the code did not compile"
            } else {
                text
            },
        ));
    }
    field(&mut lines, &format!("With the {it}"), &t["after"]);
    if t["summary"].is_string() {
        lines.push(kv(&format!("Without any {it}"), &before(t)));
    }
    field(&mut lines, "Tested packages", &t["exercised"]);
    for (key, label) in [
        ("new_failure_details", format!("✗ Fails with this {it}")),
        ("existing_failure_details", "! Already failing".to_owned()),
        ("failure_details", format!("! Fails without any {it}")),
    ] {
        for d in list(&t[key]) {
            let tag = if d["baseline_passed"] == false {
                format!("✗ Fails with this {it} · could not run before it")
            } else {
                label.clone()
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
        ("missing", format!("Did not run with the {it}")),
        (
            "lost_features",
            "Features missing in the test build".to_owned(),
        ),
        ("protected", "Left out by project policy".to_owned()),
        ("empty_edited", "No tests ran in".to_owned()),
        (
            "edited_tested_after_only",
            format!("Tested only with the {it}"),
        ),
        ("after_skipped", format!("Skipped with the {it}")),
        ("untested_dependents", "Affected, without tests".to_owned()),
        ("outside_selection", "Changed package not tested".to_owned()),
    ] {
        alert(&mut lines, &label, &t[key]);
    }
    for n in list(&t["notes"]).iter().chain(list(&t["errors"])) {
        lines.extend(string(n).lines().map(|s| format!("! {s}")));
    }
    lines.push(dim("Passing tests do not prove that the changed line ran."));
    let targets = list(&t["targets"]);
    if !targets.is_empty() {
        lines.push(String::new());
    }
    for target in targets {
        let outcome = if target["custom_unparsed"] == true {
            "custom harness · no counts".into()
        } else {
            counts(target)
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
        let how = if list(&s["hints"]).is_empty() {
            ""
        } else {
            " · i shows how to include them"
        };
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
            out.push(kv("! Not checked", &format!("{}{how}", parts.join(" · "))));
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
                "Ran in each build. t shows them for the selected build."
            } else {
                "Off for this comparison."
            },
        ));
    } else if r["tests"].is_object() {
        out.push(kv("Tests", &before(&r["tests"])));
    } else if r["invocation"]["tests"] == true {
        out.push(kv(
            "Tests",
            "On. None ran, because there was no fix to test.",
        ));
    } else {
        out.push(kv("Tests", "Off for this result. t turns them on."));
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
    if !r["matrix"].is_object() && r["tests"].is_object() && !unbuilt(&r["tests"]) {
        out.push(String::new());
        out.extend(tests(&r["tests"], noun(r)));
    }
    out
}

/// What starting this run does, in the order a person asks: what is it,
/// what do I lose, what will it look at. The header and `i` carry the rest.
pub(super) fn consent(o: &Options, app: &App) -> Vec<String> {
    let s = &app.report()["selection"];
    let switch = o.audit != app.opt.audit;
    let mut rows = vec![];
    rows.push(
        if o.audit {
            "Audit looks at code that already compiles. It finds copies you do not need and signatures that are stricter than needed."
        } else {
            "Check finds borrow and ownership errors and tries fixes for them."
        }
        .to_owned(),
    );
    rows.push(dim(
        "Every change is tried in a private copy of your project. Your files are not touched.",
    ));
    let mut notes = vec![];
    if app.saved {
        notes.push("! This starts a fresh run in the current directory with the default selection. Nothing saved in the report is executed.");
    }
    if app.saved && app.report()["matrix"].is_object() {
        notes.push("! The saved comparison of builds is replaced by one build.");
    }
    if !app.marks.is_empty() {
        notes.push("! Your marks are cleared and the result on screen is replaced.");
    } else if !app.saved && switch && !app.hits.is_empty() {
        notes.push("! The result on screen is replaced.");
    }
    if !notes.is_empty() {
        rows.push(String::new());
        rows.extend(notes.into_iter().map(str::to_owned));
    }
    rows.push(String::new());
    field(
        &mut rows,
        if app.saved {
            "Last selection"
        } else {
            "Packages"
        },
        &s["selected"],
    );
    field(&mut rows, "Not included", &s["omitted"]);
    rows.push(kv(
        "Tests",
        if !o.tests {
            "Off · t on the main screen turns them on"
        } else if o.audit {
            "On · your tests run on every change that compiles"
        } else {
            "On · your tests run on each fix that builds"
        },
    ));
    if o.matrix {
        rows.push(kv(
            "Budget",
            &format!(
                "Up to {} configurations · {} checks total · {}s",
                o.max_configs.unwrap_or(8),
                o.max_trials.unwrap_or(512),
                o.matrix_timeout.unwrap_or(180)
            ),
        ));
    }
    rows.push(String::new());
    rows.push(
        if o.tests {
            "This builds the project and runs its tests, as cargo test does. Only use it on code you trust."
        } else {
            "This builds the project, as cargo check does. Only use it on code you trust."
        }
        .to_owned(),
    );
    rows
}
