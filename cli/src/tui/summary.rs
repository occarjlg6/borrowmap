//! Short labels for the guided view. Keep the report's evidence and
//! permissions intact. An accepted edit alone says nothing about intent.
use super::*;

pub(super) const PRIVATE_SIGNATURE: &str = "Private signature. A different method may be called, or unsafe code may require exclusive access. Review callers by hand.";

fn shared(c: &Value) -> bool {
    let title = string(&c["title"]);
    title.ends_with("without mut") || title.ends_with("Replace &mut self with &self")
}

pub(super) fn headline(c: &Value) -> String {
    let title = string(&c["title"]);
    if let (Some(call), Some(arg)) = (c["lens"]["callee"].as_str(), c["lens"]["argument"].as_str())
    {
        return clean(&format!("{call} ties its result to {arg}"));
    }
    if let Some(name) = title.strip_prefix("borrow of moved value: ") {
        return clean(&format!("{name} was already moved"));
    }
    if c["kind"] == "audit" {
        return match string(&c["category"]) {
            "copy" => "Can this code use the original value?".into(),
            "private" if shared(c) => "Does this function need exclusive access?".into(),
            "private" => "Review the private signature".into(),
            "public" => "Review the public signature".into(),
            _ => clean(title),
        };
    }
    clean(title)
}

pub(super) fn why(c: &Value) -> String {
    if let Some(reason) = c["impact_reason"].as_str() {
        return clean(reason);
    }
    if c["kind"] == "audit" {
        return match string(&c["category"]) {
            "copy" => "This build compiles without the call. Check who owns the value.".into(),
            "private" if shared(c) => {
                "A shared reference lets other readers borrow the same value.".into()
            }
            "private" => "Check callers before changing the lifetime requirements.".into(),
            "public" => "External callers were not checked.".into(),
            _ => String::new(),
        };
    }
    if c["lens"].is_object() {
        // The lifetime relationship is already in the headline.
        return String::new();
    }
    clean(string(&c["cause"]))
}

pub(super) fn title(c: &Value, v: &Value) -> String {
    let label = string(&v["title"]);
    let lens = &c["lens"];
    if let Some(call) = lens["callee"].as_str() {
        match (string(&v["kind"]), label) {
            ("Owned", "Own the result") => return clean(&format!("Copy the result of {call}")),
            ("Signature", "Loosen the signature") if lens["argument"].is_string() => {
                return clean(&format!(
                    "Untie the result from {}",
                    string(&lens["argument"])
                ));
            }
            ("EffectOrder", "Move the operation first") => {
                let first = string(&v["edits"][0]["replacement"]).trim_end_matches(';');
                if !first.is_empty() && first.len() <= 32 && !first.contains('\n') {
                    return clean(&format!("Run {first} first"));
                }
            }
            _ => {}
        }
    }
    if c["kind"] == "audit" {
        let function = string(&c["function"]);
        if let Some((name, "Borrow the argument without mut")) = label.split_once(" · ") {
            return clean(&format!("Let {name} take a shared reference"));
        }
        if v["kind"] == "RemoveCopy" && !function.is_empty() {
            if label == "Remove explicit .clone()" {
                if let Some(name) = string(&primary(c)["text"]).trim().strip_suffix(".clone()") {
                    if name.len() <= 48 && syn::parse_str::<syn::Ident>(name).is_ok() {
                        return clean(&format!("Use {name} directly in {function}"));
                    }
                }
            }
            return clean(&format!("{label} in {function}"));
        }
    }
    clean(label)
}

pub(super) fn tradeoff(v: &Value) -> String {
    if let Some(reason) = v["advisory"].as_str() {
        return match reason {
            PRIVATE_SIGNATURE =>
                "Private signature · check callers".into(),
            "Public signature. External callers were not checked. Review compatibility by hand." =>
                "Public API · external callers unchecked".into(),
            _ => clean(reason),
        };
    }
    match string(&v["cost"]) {
        "clone · may allocate" | "owned copy · may allocate"
            if v["dimensions"]["api"] == "No signature change" =>
        {
            "Keeps the signature · may allocate".into()
        }
        "remove explicit conversion · may still allocate" => "May still allocate".into(),
        "remove explicit clone" => "Check side effects and drop timing".into(),
        "order of effects changes" => "Changes the order of operations".into(),
        "signature change" => "Changes the signature".into(),
        cost if cost.starts_with("API of ") && cost.ends_with(" changes") => {
            format!("Public {} · check callers", clean(cost))
        }
        "" => clean(string(&v["summary_warning"])),
        other => clean(other),
    }
}

/// Keep qualification next to the count. Tests in other packages can pass
/// even if the edited package has no tests or could not compile before.
pub(super) fn outcome(v: &Value) -> String {
    if v.is_null() {
        return String::new();
    }
    match string(&v["check"]) {
        "partial" => return "New error".into(),
        "rejected" => return "Check failed".into(),
        "ok" => {}
        _ => return "Unverified".into(),
    }
    let tests = &v["tests"];
    let passed = tests["passed"].as_u64().unwrap_or_default();
    let failed = tests["new_failures"].as_u64().unwrap_or_default();
    match string(&v["tests_verdict"]) {
        "not-requested" => String::new(),
        "after-only" => format!("{passed} passed · after edit only"),
        "none-ran" if passed > 0 => match list(&tests["empty_edited"]) {
            [pkg] => format!("{passed} passed · none in {}", clean(string(pkg))),
            _ => format!("{passed} passed · gaps"),
        },
        "passed"
            if tests["scope"] != "affected"
                && list(&tests["untested_dependents"]).is_empty()
                && list(&tests["notes"]).is_empty() =>
        {
            let plural = if passed == 1 { "" } else { "s" };
            format!("{passed} test{plural} passed")
        }
        "failed-after" => format!("{failed} failed · no baseline"),
        "new-failure" if tests["uncompared_failures"].as_u64().unwrap_or(0) > 0 => {
            format!("{failed} failed · partial baseline")
        }
        "custom-harness" => "Harness exited OK".into(),
        "outside-scope" => "Outside test scope".into(),
        _ => clean(string(&v["tests_label"])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn name_only_a_simple_clone_receiver() {
        let mut c = json!({"kind":"audit","function":"render","pins":[{"text":"  bytes.clone()"}]});
        let v = json!({"kind":"RemoveCopy","title":"Remove explicit .clone()"});
        assert_eq!(title(&c, &v), "Use bytes directly in render");
        c["pins"][0]["text"] = json!("send(bytes).clone()");
        assert_eq!(title(&c, &v), "Remove explicit .clone() in render");
    }

    #[test]
    fn test_counts_preserve_coverage_limits() {
        let mut v = json!({"check":"ok","tests":{"passed":2,"new_failures":0,"incomplete":false}});
        let show = |v: &mut Value| {
            actions::annotate(v, true);
            outcome(v)
        };
        assert_eq!(show(&mut v), "2 tests passed");
        v["tests"]["edited_tested_after_only"] = json!(["lib"]);
        assert_eq!(show(&mut v), "2 passed · after edit only");
        v["tests"]["empty_edited"] = json!(["lib"]);
        assert_eq!(show(&mut v), "2 passed · none in lib");
        v["tests"]["new_failures"] = json!(1);
        v["tests"]["uncompared_failures"] = json!(1);
        assert_eq!(show(&mut v), "1 failed · no baseline");
        v["check"] = json!("rejected");
        assert_eq!(outcome(&v), "Check failed");
    }

    #[test]
    fn sanitize_report_text_and_preserve_project_warnings() {
        let c = json!({"lens":{"callee":"inspect","argument":"key\x1b"}});
        let v = json!({"kind":"Signature","title":"Loosen the signature","advisory":"Review caller state."});
        assert!(!title(&c, &v).contains('\x1b'));
        assert_eq!(tradeoff(&v), "Review caller state.");
    }
}
