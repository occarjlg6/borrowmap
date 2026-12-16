//! Present changes in test outcomes ahead of baseline failures. Show the
//! original Cargo identity even when several binaries use the same test name.
use super::*;

fn kind(k: &str) -> &str {
    if k == "doc" {
        "doctest"
    } else {
        k
    }
}

fn details(label: &str, items: &[Value], full: bool, color: &str) {
    let n = if full {
        items.len()
    } else {
        items.len().min(3)
    };
    for e in &items[..n] {
        let label = if label == "NEW" && e["baseline_passed"] == false {
            "Failed after edit (no baseline)"
        } else {
            label
        };
        let target = if e["kind"] == "doc" {
            String::new()
        } else {
            format!("{} · ", text(&e["file"]))
        };
        line(
            "    ",
            &format!(
                "{label} {} · {} · {target}{}",
                kind(&text(&e["kind"])),
                text(&e["package"]),
                text(&e["name"])
            ),
            color,
        );
    }
    if n < items.len() {
        line(
            "    ",
            &format!("… {} more in the report", items.len() - n),
            "",
        );
    }
}

fn errors(items: &[Value], full: bool) {
    let mut seen = BTreeSet::new();
    for error in items {
        for piece in error
            .as_str()
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !full && seen.len() >= 3 {
                return;
            }
            if seen.insert(piece) {
                line("    ", &clean(piece), "31");
            }
        }
    }
}

pub(super) fn problems(t: &Value, full: bool) {
    details("NEW", list(&t["new_failure_details"]), full, "1;31");
    errors(list(&t["errors"]), full);
    if full {
        details(
            "Already failing",
            list(&t["existing_failure_details"]),
            true,
            "33",
        );
    }
}
pub(super) fn baseline(t: &Value) {
    line(
        "  ",
        &format!("Baseline tests · {}", text(&t["summary"])),
        "",
    );
    details("Already failing", list(&t["failure_details"]), false, "33");
    errors(list(&t["errors"]), false);
}

pub(super) fn coverage(t: &Value, full: bool) {
    let packages = list(&t["exercised"]);
    if !packages.is_empty()
        && (full || packages.len() > 1 || !list(&t["untested_dependents"]).is_empty())
    {
        let names = joined(&t["exercised"]);
        let desc = if !full && names.width() + 22 > width() {
            format!("Tests ran in {} packages", packages.len())
        } else {
            format!("Tested packages · {names}")
        };
        line("  ", &desc, "");
    }
    let mut kinds = vec![];
    for k in ["unit", "integration", "doc", "example", "bench", "custom"] {
        let counts = &t["by_kind"][k];
        let number =
            counts["passed"].as_u64().unwrap_or(0) + counts["failed"].as_u64().unwrap_or(0);
        if number > 0 {
            kinds.push(format!("{} {number}", kind(k)));
        }
    }
    if t["ignored"].as_u64().unwrap_or(0) > 0 {
        kinds.push(format!("ignored {}", t["ignored"]));
    }
    if !kinds.is_empty() {
        line("  ", &format!("Test cases · {}", kinds.join(" · ")), "");
    }
    for (field, label) in [
        ("edited_tested_after_only", "Tested only after the edit"),
        (
            "untested_dependents",
            "Affected packages without tests in this run",
        ),
        ("custom", "Custom harnesses · counts unavailable"),
    ] {
        if !list(&t[field]).is_empty() {
            line("  ", &format!("{label} · {}", joined(&t[field])), "33");
        }
    }
    for note in list(&t["notes"]) {
        line("  ", &text(note), "33");
    }
}
