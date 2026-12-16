//! Report-time evidence is shared by every reader. An applicable number is
//! still only a candidate. apply::load authenticates the whole snapshot and
//! checks the live workspace again before constructing a plan.
use crate::list;
use serde_json::{json, Value};

pub fn tests_block(t: &Value) -> bool {
    t.is_object()
        && (t["new_failures"] != 0
            || t["incomplete"] != false
            || t["timed_out"] == true
            || !list(&t["lost_features"]).is_empty()
            || !list(&t["outside_selection"]).is_empty())
}

pub fn eligible(f: &Value) -> bool {
    f["check"] == "ok"
        && matches!(f["tier"].as_str(), Some("local" | "review"))
        && !list(&f["edits"]).is_empty()
        && !f["advisory"].is_string()
        && !tests_block(&f["tests"])
        && list(&f["unchecked_dependents"]).is_empty()
        && !list(&f["configuration_checks"])
            .iter()
            .any(|c| c["result"] == "regression")
}

pub fn permission(f: &Value) -> &'static str {
    if eligible(f) && f["number"].as_u64().is_some_and(|n| n > 0) {
        if f["tier"] == "review" {
            "read-first"
        } else {
            "can-apply"
        }
    } else if f["check"] == "ok" && f["review_id"].is_string() {
        "review-only"
    } else {
        "not-offered"
    }
}

pub fn label(f: &Value) -> &'static str {
    match permission(f) {
        "can-apply" => "Can apply",
        "read-first" => "Read first",
        "review-only" => "Review only",
        _ => "Not offered",
    }
}

pub fn test_verdict(t: &Value, requested: bool) -> &'static str {
    let any = |field: &str| !list(&t[field]).is_empty();
    if !requested {
        "not-requested"
    } else if !t.is_object() {
        "not-run"
    } else if t["timed_out"] == true {
        "timeout"
    } else if any("lost_features") {
        "feature-mismatch"
    } else if any("outside_selection") {
        "outside-scope"
    } else if t["new_failures"].as_u64().unwrap_or(0) > 0 {
        if t["uncompared_failures"].as_u64() == t["new_failures"].as_u64() {
            "failed-after"
        } else {
            "new-failure"
        }
    } else if t["incomplete"] != false {
        "incomplete"
    } else if any("after_failures") {
        "existing-failures"
    } else if any("after_skipped") {
        "skipped"
    } else if any("empty_edited") {
        "none-ran"
    } else if any("custom") {
        "custom-harness"
    } else if t["passed"].as_u64().unwrap_or(0) == 0 {
        "none-ran"
    } else if any("edited_tested_after_only") {
        "after-only"
    } else {
        "passed"
    }
}

pub fn test_label(t: &Value, requested: bool) -> String {
    let subject = |field: &str| match list(&t[field]) {
        [p] => p.as_str().unwrap_or("the edited package").to_owned(),
        packages => format!("{} edited packages", packages.len()),
    };
    let n = t["new_failures"].as_u64().unwrap_or_default();
    let passed = t["passed"].as_u64().unwrap_or_default();
    match test_verdict(t, requested) {
        "not-requested" => "Tests not requested".into(),
        "not-run" => "Tests not run".into(),
        "timeout" => "Tests timed out".into(),
        "feature-mismatch" => "Test feature mismatch".into(),
        "outside-scope" => "Edited package outside test scope".into(),
        "failed-after" => format!("{n} failed with this edit · no matching baseline"),
        "new-failure" if t["uncompared_failures"].as_u64().unwrap_or(0) > 0 => {
            format!("{n} failed with this edit · some have no baseline")
        }
        "new-failure" => format!("{n} new test failure{}", if n == 1 { "" } else { "s" }),
        "incomplete" => "Tests incomplete".into(),
        "existing-failures" => "Existing failures".into(),
        "skipped" => "Some tests skipped".into(),
        "custom-harness" => "Custom harness exited successfully · case counts unavailable".into(),
        "none-ran" if passed > 0 => format!("no tests ran in {}", subject("empty_edited")),
        "none-ran" => "No tests ran".into(),
        "after-only" => format!(
            "{} tested only after the edit",
            subject("edited_tested_after_only")
        ),
        _ if t["scope"] == "affected" => format!("{passed} affected tests passed"),
        _ if !list(&t["untested_dependents"]).is_empty() || !list(&t["notes"]).is_empty() => {
            format!("{passed} selected tests passed")
        }
        _ => format!("{passed} passed"),
    }
}

// Claim an exact reversal only for two complete statements. A multi-line
// string literal, comment, or another rearrangement gets the generator's risk.
fn swap(f: &Value) -> Option<String> {
    if f["kind"] != "EffectOrder" {
        return None;
    }
    let [e] = list(&f["edits"]) else { return None };
    let statements = |field: &str| {
        let block = syn::parse_str::<syn::Block>(&format!("{{{}}}", e[field].as_str()?)).ok()?;
        let [a, b] = block.stmts.as_slice() else {
            return None;
        };
        use syn::spanned::Spanned;
        let text = |s: &syn::Stmt| {
            let code = s.span().source_text()?;
            let display = code.trim().trim_end_matches(';');
            (!display.is_empty()
                && !display.contains(['\n', '\r'])
                && display.chars().count() <= 96)
                .then(|| display.to_string())
        };
        Some((text(a)?, text(b)?))
    };
    let (a, b) = statements("before")?;
    let (x, y) = statements("replacement")?;
    (a == y && b == x && a != b).then(|| format!("Runs {x} before {y}"))
}

fn warning(f: &Value) -> Option<String> {
    if let Some(advice) = f["advisory"].as_str() {
        return Some(advice.to_owned());
    }
    if tests_block(&f["tests"]) {
        return Some(test_label(&f["tests"], true));
    }
    if let Some(s) = swap(f) {
        return Some(s);
    }
    if f["tier"] == "review" || f["kind"] == "RemoveCopy" {
        return list(&f["risks"])
            .first()
            .and_then(Value::as_str)
            .or_else(|| f["dimensions"]["effects"].as_str())
            .map(str::to_owned);
    }
    None
}

fn span_name(pin: &Value) -> Option<String> {
    let start = pin["col"].as_u64()?.checked_sub(1)? as usize;
    let length = (pin["end_col"].as_u64()? as usize).checked_sub(start + 1)?;
    let value: String = pin["text"]
        .as_str()?
        .chars()
        .skip(start)
        .take(length)
        .collect();
    (value.len() <= 128 && syn::parse_str::<syn::Ident>(&value).is_ok()).then_some(value)
}

pub fn cause(c: &Value) -> Option<String> {
    if let (Some(callee), Some(arg)) =
        (c["lens"]["callee"].as_str(), c["lens"]["argument"].as_str())
    {
        return Some(format!("{callee} ties the returned reference to {arg}."));
    }
    if c["code"] != "E0382" {
        return None;
    }
    let pins = list(&c["pins"]);
    let at = pins.iter().find(|p| p["primary"] == true)?;
    let moved = pins.iter().find(|p| {
        p["file"] == at["file"]
            && p["label"] == "value moved here"
            && p["line"].as_u64() < at["line"].as_u64()
    })?;
    let var = span_name(moved)?;
    if span_name(at)? != var {
        return None;
    }
    let from = moved["line"].as_u64()?;
    let to = at["line"].as_u64()?;
    let source = moved["text"].as_str()?.trim();
    if let Some(call) = source.strip_suffix(&format!("({var});")) {
        if syn::parse_str::<syn::Ident>(call).is_ok() {
            return Some(format!(
                "{call} takes ownership of {var} on line {from}. Line {to} tries to use it again."
            ));
        }
    }
    Some(format!(
        "{var} moved on line {from}. Line {to} needs it again."
    ))
}

pub fn annotate(f: &mut Value, requested: bool) {
    let mut reasons = vec![];
    if f["check"] != "ok" {
        reasons.push("compiler");
    }
    if f["advisory"].is_string() {
        reasons.push("advisory");
    }
    if tests_block(&f["tests"]) {
        reasons.push("test-block");
    }
    if f["tier"] == "review" {
        reasons.push("review-tradeoffs");
    }
    if !requested {
        reasons.push("tests-not-requested");
    }
    if !list(&f["unchecked_dependents"]).is_empty() {
        reasons.push("unchecked-dependents");
    }
    f["permission"] = json!(permission(f));
    f["reasons"] = json!(reasons);
    f["summary_warning"] = json!(warning(f));
    f["tests_verdict"] = json!(test_verdict(&f["tests"], requested));
    f["tests_label"] = json!(test_label(&f["tests"], requested));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_swap_only() {
        let mut f = json!({"kind":"EffectOrder","edits":[{"before":"send(x);\nlog();","replacement":"log();\nsend(x);"}]});
        assert_eq!(swap(&f).as_deref(), Some("Runs log() before send(x)"));
        f["edits"][0]["replacement"] = json!("log();send(y);");
        assert!(swap(&f).is_none());
    }
    #[test]
    fn cannot_authorize_by_label() {
        let f =
            json!({"number":1,"permission":"can-apply","tier":"local","check":"ok","edits":[{}]});
        assert_eq!(permission(&f), "can-apply");
        for (field, invalid) in [
            ("advisory", json!("manual")),
            ("edits", json!([])),
            ("tests", json!({"incomplete":true})),
            ("tests", json!({"incomplete":false,"new_failures":1})),
            ("check", json!("partial")),
            ("tier", json!("blocked")),
            ("number", json!(0)),
            ("unchecked_dependents", json!(["bar"])),
        ] {
            let mut item = f.clone();
            item[field] = invalid;
            assert_eq!(permission(&item), "not-offered");
        }
    }
}
