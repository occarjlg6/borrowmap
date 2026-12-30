#![doc = include_str!("../README.md")]

// Translate rustc's structured spans into navigable source evidence.
// Pin labels are hints. Preserve the compiler's words, even if a future
// release changes them beyond recognition.
use serde_json::{json, Value};
use std::path::Path;

pub mod actions;
pub mod apply;
pub mod html;
pub mod patch;
pub mod workspace;

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn kind(code: &str, title: &str) -> &'static str {
    match code {
        "E0382" | "E0505" | "E0507" | "E0508" | "E0509" => "move",
        "E0106" | "E0261" | "E0309" | "E0310" | "E0311" | "E0373" | "E0477" | "E0491" | "E0495"
        | "E0623" | "E0759" | "E0515" | "E0521" | "E0581" | "E0597" | "E0621" | "E0700"
        | "E0716" => "lifetime",
        "E0381" | "E0384" | "E0499" | "E0500" | "E0501" | "E0502" | "E0503" | "E0506" | "E0524"
        | "E0594" | "E0596" | "E0713" => "borrow",
        _ if title.contains("future cannot be sent between threads safely")
            || title.contains("cannot be sent between threads safely")
            || title.contains("cannot be shared between threads safely")
            || title.contains("future is not `Sync`")
            || title.contains("future is not `Send`") =>
        {
            "send"
        }
        _ if title.contains("lifetime may not live long enough")
            || title.contains("outlive")
            || title.contains("returned reference") =>
        {
            "lifetime"
        }
        _ => "other",
    }
}

fn role(primary: bool, label: &str) -> &'static str {
    if primary {
        "conflict"
    } else if label.contains("await occurs") {
        "await"
    } else if label.contains("required by") {
        "bound"
    } else if label.contains("not `Send`") || label.contains("not `Sync`") {
        "capture"
    } else if label.contains("later used")
        || label.contains("later captured")
        || label.contains("later stored")
        || label.contains("used later")
    {
        "last_use"
    } else if label.contains("dropped")
        || label.contains("freed")
        || label.contains("goes out of scope")
    {
        "scope_end"
    } else if label.contains("moved here") || label.contains("move occurs") {
        "move"
    } else if label.contains("borrow")
        || label.contains("declared here")
        || label.contains("lifetime")
        || label.contains("has type")
        || label.contains("defined here")
    {
        "origin"
    } else {
        "context"
    }
}

fn context(root: &Path, file: &str, line: usize) -> Vec<Value> {
    let Some(text) = workspace::source(root, file) else {
        return Vec::new();
    };
    excerpt(&text, line)
}

/// At most three lines of nearby context on either side. The report
/// remains usable offline without storing whole buffers for navigation.
pub fn excerpt(text: &str, line: usize) -> Vec<Value> {
    text.lines()
        .enumerate()
        .skip(line.saturating_sub(4))
        .take(3 + line.min(4))
        .map(|(i, s)| json!({"line": i + 1, "text": s}))
        .collect()
}

fn pin(root: &Path, span: &Value, primary: bool, fallback_label: &str) -> Value {
    let file = span["file_name"].as_str().unwrap_or_default();
    let line = span["line_start"].as_u64().unwrap_or(1);
    let col = span["column_start"].as_u64().unwrap_or(1).max(1);
    let label = span["label"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_label);
    json!({
        "role": role(primary, label), "file": file,"file_only":line==0,"line":line.max(1),"end_line":span["line_end"].as_u64().unwrap_or(line).max(1),
        "col":col, "end_col":span["column_end"].as_u64().unwrap_or(col).max(1), "label": label,
        "text": span["text"][0]["text"].as_str().unwrap_or_default(),
        "byte_start":span["byte_start"],"byte_end":span["byte_end"],"primary": primary, "context": context(root, file, line as usize),
    })
}

/// Use byte offsets for patches. rustc's columns count Unicode scalar values.
fn suggestions(root: &Path, message: &Value) -> Vec<Value> {
    list(&message["children"]).iter().filter_map(|child| {
        let spans = list(&child["spans"]);
        let applicability = spans.first()?["suggestion_applicability"].as_str()?;
        let edits = spans.iter().map(|s| {
            let file = s["file_name"].as_str()?;
            let src = workspace::source(root,file)?;
            let start = s["byte_start"].as_u64()? as usize;
            let end = s["byte_end"].as_u64()? as usize;
            let before = src.get(start..end)?;
            let replacement = s["suggested_replacement"].as_str()?;
            Some(json!({"file": file, "start": start, "end": end, "before": before, "replacement": replacement}))
        }).collect::<Option<Vec<_>>>()?;
        Some(json!({"title":child["message"], "applicability":applicability, "edits": edits}))
    }).collect()
}

/// Include a locally verifiable invocation when rustc points into the macro
/// definition. Keep the original expansion span as separate compiler evidence.
/// A proc macro can choose its spans, so this is never an edit by itself.
fn invocation<'a>(root: &Path, mut span: &'a Value) -> Option<&'a Value> {
    let mut local = None;
    while let Some(call) = span.get("expansion").and_then(|e| e.get("span")) {
        span = call;
        let (Some(file), Some(lo), Some(hi)) = (
            call["file_name"].as_str(),
            call["byte_start"].as_u64(),
            call["byte_end"].as_u64(),
        ) else {
            continue;
        };
        if let Some(text) = workspace::source(root, file) {
            if lo < hi
                && text
                    .get(lo as usize..hi as usize)
                    .is_some_and(|s| s.contains('!'))
            {
                local = Some(call);
            }
        }
    }
    local
}

/// A missing lifetime (E0106) in a return type, as opposed to one in a struct
/// field or another declaration. rustc has the same help for all functions.
pub fn returns_borrow(rendered: &str) -> bool {
    rendered.contains("return type contains a borrowed value")
}

/// Before 1.83, rustc closes a failed build with a count such as "aborting due
/// to previous error" and calls that an error too. It points nowhere and
/// says nothing that the errors before it did not say.
pub fn closing(message: &Value) -> bool {
    message["level"] == "error"
        && message["code"].is_null()
        && list(&message["spans"]).is_empty()
        && message["message"]
            .as_str()
            .is_some_and(|s| s.starts_with("aborting due to "))
}

/// Return one case per diagnostic with primary evidence. The main command
/// de-duplicates the same error emitted for multiple Cargo targets.
pub fn diagnostic(root: &Path, package: &str, message: &Value) -> Option<Value> {
    if message["level"] != "error" {
        return None;
    }
    let code = message["code"]["code"].as_str().unwrap_or_default();
    let title = message["message"].as_str()?;
    let kind = kind(code, title);
    let spans = list(&message["spans"]);
    let primary = spans
        .iter()
        .position(|s| s["is_primary"] == true)
        .unwrap_or(0);
    let expanded = spans.get(primary)?;
    let call = invocation(root, expanded);
    let head = expanded;
    let id = format!(
        "{}:{}:{}:{code}",
        head["file_name"].as_str()?,
        head["line_start"].as_u64().unwrap_or(1).max(1),
        head["column_start"].as_u64().unwrap_or(1).max(1)
    );
    let mut pins: Vec<_> = spans
        .iter()
        .enumerate()
        .map(|(i, span)| {
            pin(
                root,
                span,
                i == primary,
                if i == primary {
                    title
                } else {
                    "Related location"
                },
            )
        })
        .collect();
    if let Some(site) = call {
        // Keep the compiler's exact primary and id. A direct argument span
        // inside println! is already more precise than the invocation.
        let direct = expanded["file_name"] == site["file_name"]
            && (site["byte_start"].as_u64()..site["byte_end"].as_u64())
                .contains(&expanded["byte_start"].as_u64());
        if !direct {
            let explanation = pins[primary]["label"].as_str().unwrap_or(title);
            let mut caller = pin(
                root,
                site,
                false,
                &format!("In this macro call · {explanation}"),
            );
            caller["macro_call"] = json!(true);
            caller["role"] = json!("conflict");
            pins[primary]["role"] = json!("context");
            pins.push(caller);
        }
    }
    // In particular, Send's cause, suspension point and bound are nested
    // under notes. Suggestions are edits, not additional incident locations.
    for child in list(&message["children"]) {
        if child["level"] == "help" {
            continue;
        }
        for span in list(&child["spans"]) {
            let p = pin(
                root,
                span,
                false,
                child["message"].as_str().unwrap_or("Related location"),
            );
            if !pins
                .iter()
                .any(|q| q["file"] == p["file"] && q["line"] == p["line"] && q["col"] == p["col"])
            {
                pins.push(p);
            }
        }
    }
    // A single-site error such as E0596 may have no cause span. When the
    // compiler points to the exact binding to change, preserve that separate
    // location as a suggestion. Never call the edit an origin or last use.
    if pins.len() == 1 {
        for child in list(&message["children"])
            .iter()
            .filter(|n| n["level"] == "help")
        {
            for span in list(&child["spans"]) {
                let mut p = pin(
                    root,
                    span,
                    false,
                    child["message"].as_str().unwrap_or("Compiler suggestion"),
                );
                if p["file"] == pins[0]["file"]
                    && p["line"] == pins[0]["line"]
                    && p["col"] == pins[0]["col"]
                {
                    continue;
                }
                if p["text"].as_str().is_none_or(|s| s.trim().is_empty()) {
                    continue;
                }
                p["role"] = json!("suggestion");
                pins.push(p);
                break;
            }
            if pins.len() > 1 {
                break;
            }
        }
    }
    pins.sort_by_key(|p| {
        let order = match p["role"].as_str().unwrap_or("") {
            "origin" | "move" | "capture" => 0,
            "await" => 1,
            "bound" => 2,
            "conflict" => 1,
            "scope_end" => 2,
            "last_use" => 3,
            _ => 4,
        };
        (
            order,
            p["file"].as_str().unwrap_or_default().to_owned(),
            p["line"].as_u64(),
            p["col"].as_u64(),
        )
    });
    Some(
        json!({"id": id, "kind":kind, "package":package, "code":code,"title":title,
                "pins": pins,"rendered":message["rendered"],"fixes":[], "suggestions":suggestions(root,message)}),
    )
}

/// Convert Cargo's generated filenames before reporting or trying to read
/// the source. Never convert a generated span into an editable path.
pub fn normalize_paths(root: &Path, message: &mut Value) {
    let mut replacements = std::collections::BTreeMap::new();
    fn spans(root: &Path, v: &mut Value, map: &mut std::collections::BTreeMap<String, String>) {
        if let Some(raw) = v["file_name"].as_str() {
            let normalized = raw.replace('\\', "/");
            let path = Path::new(raw);
            let name = if let Some((_, tail)) = normalized
                .rsplit_once("/out/")
                .filter(|(p, _)| p.contains("/build/"))
            {
                format!("<OUT_DIR>/{tail}")
            } else if let Ok(rel) = path.strip_prefix(root) {
                workspace::report_path(&rel.to_string_lossy())
            } else if path.is_relative() {
                workspace::report_path(raw)
            } else {
                raw.to_owned()
            };
            if name != raw {
                map.insert(raw.to_owned(), name.clone());
                v["file_name"] = json!(name);
            }
        }
        if let Some(call) = v.get_mut("expansion").and_then(|e| e.get_mut("span")) {
            spans(root, call, map);
        }
        for key in ["spans", "children"] {
            if let Some(items) = v.get_mut(key).and_then(Value::as_array_mut) {
                for child in items {
                    spans(root, child, map);
                }
            }
        }
    }
    spans(root, message, &mut replacements);
    // Keep compiler prose and rendered snippets consistent with pins. Never
    // rewrite replacement text or rustc's source lines.
    for field in ["rendered", "message"] {
        if let Some(raw) = message[field].as_str() {
            let mut clean = raw.to_owned();
            for (from, to) in &replacements {
                clean = clean.replace(from, to);
            }
            if root.ends_with("target/borrowmap/scratch") {
                clean = clean.replace(root.to_string_lossy().as_ref(), ".");
            }
            if clean != raw {
                message[field] = json!(clean);
            }
        }
    }
}
