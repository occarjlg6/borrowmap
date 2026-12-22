//! Single-use, workspace-bound recovery. The workspace holds only changed
//! lines and one forward patch. The trust anchor lives outside the project.
//! Never pass a source path or a diff to a shell, Git, or patch.
use super::*;
use serde_json::json;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

const RECORD: &str = "target/borrowmap/last-apply.json";
const PATCH: &str = "target/borrowmap/last-apply.patch";
const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Undo {
    Preview,
    Restore,
    Forget,
}

pub struct UndoResult {
    pub patch: String,
    pub files: Vec<String>,
    pub preserved: bool,
    pub numbers: String,
    pub report_id: String,
}

fn stamp_undo(bytes: &[u8]) -> Vec<u8> {
    format!("undo1:{}", hash(bytes)).into_bytes()
}

fn unique(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut hits = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .filter(|&i| {
            text[i..].strip_prefix(needle).is_some_and(|tail| {
                needle.ends_with('\n')
                    || tail.is_empty()
                    || tail.starts_with('\n')
                    || tail.starts_with("\r\n")
            })
        });
    let at = hits.next()?;
    hits.next().is_none().then_some(at)
}

fn neighbors(src: &str, r: Range<usize>) -> (String, String) {
    let before = src[..r.start]
        .lines()
        .next_back()
        .map(|line| hash(line.as_bytes()))
        .unwrap_or_default();
    let after = src[r.end..]
        .lines()
        .next()
        .map(|line| hash(line.as_bytes()))
        .unwrap_or_default();
    (before, after)
}

// Use whole changed lines as exact anchors, never the inserted "&" alone.
// Combine edits to the same line before calculating translated offsets.
fn hunks(before: &str, after: &str, edits: &[(Range<usize>, usize)]) -> Result<Vec<Value>> {
    let mut blocks = Vec::<(Range<usize>, isize)>::new();
    for (r, len) in edits {
        let start = before[..r.start].rfind('\n').map_or(0, |i| i + 1);
        let end = before[r.end..]
            .find('\n')
            .map_or(before.len(), |i| r.end + i + 1);
        let change = *len as isize - r.len() as isize;
        if let Some((span, delta)) = blocks
            .last_mut()
            .filter(|(s, _)| start < s.end || start == s.start)
        {
            span.end = span.end.max(end);
            *delta += change;
        } else {
            blocks.push((start..end, change));
        }
    }
    let mut shift = 0isize;
    let mut items = vec![];
    for (span, delta) in blocks {
        let start = span
            .start
            .checked_add_signed(shift)
            .ok_or("Invalid translated offset")?;
        shift += delta;
        let end = span
            .end
            .checked_add_signed(shift)
            .ok_or("Invalid translated offset")?;
        let piece = after.get(start..end).ok_or("Invalid undo range")?;
        let (left, right) = neighbors(after, start..end);
        items.push(json!({"start":start,"before":before[span],"after":piece,
            "unique":unique(after,piece)==Some(start),"left":left,"right":right}));
    }
    Ok(items)
}

pub(super) fn record(root: &Path, plan: &Plan, pending: &[Change<'_>]) -> Result<Vec<Update>> {
    let mut files = vec![];
    let mut patch = String::new();
    for change in pending {
        let mut edits = plan
            .edits()
            .filter(|e| e["file"] == change.file)
            .map(|e| {
                // Plan::validate has already checked each offset against this file.
                (
                    e["start"].as_u64().unwrap() as usize..e["end"].as_u64().unwrap() as usize,
                    e["replacement"].as_str().unwrap().len(),
                )
            })
            .collect::<Vec<_>>();
        edits.sort_by_key(|(r, _)| r.start);
        let before = &change.original;
        let after = &change.updated;
        patch.push_str(&crate::patch::unified(change.file, before, after, &edits));
        files.push(json!({"path":change.file,"before_hash":hash(before.as_bytes()),"after_hash":hash(after.as_bytes()),"hunks":hunks(before,after,&edits)?}));
    }
    let numbers = plan.choices().map(|f| &f["number"]).collect::<Vec<_>>();
    let applied = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let data = json!({"schema":1,"tool":env!("CARGO_PKG_VERSION"),"workspace":plan.report["workspace"],
        "report_id":plan.report["report_id"],"numbers":numbers,"timestamp":applied,"files":files});
    let bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT || patch.len() as u64 > LIMIT {
        return Err("The recovery record exceeds 64 MiB. No sources changed.".into());
    }
    let digest = stamp_undo(&bytes);
    let mut updates = vec![
        Update::new(root.join(RECORD), Some(bytes))?,
        Update::new(root.join(PATCH), Some(patch.into_bytes()))?,
        Update::new(receipt(root)?.with_extension("undo"), Some(digest))?,
    ];
    let mut report = plan.report.clone();
    report["application"] = json!({"state":"applied","numbers":numbers,"timestamp":applied});
    updates.extend(stage_report(root, &report, Some(receipt(root)?), false)?);
    Ok(updates)
}

fn read(root: &Path, token: Option<&str>) -> Result<Value> {
    let bytes = workspace::read_private(&root.join(RECORD), LIMIT)
        .map_err(|_| "There is no save to undo in this project.")?;
    let tag = workspace::read_private(&receipt(root)?.with_extension("undo"), 128)
        .map_err(|_| "No authenticated undo record for this workspace.")?;
    if stamp_undo(&bytes) != tag {
        return Err("The undo record changed. Nothing was undone.".into());
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if data["schema"] != 1
        // Authentication binds the record bytes. Compatibility is determined
        // by the recovery schema, independent of the installed patch release.
        || !data["tool"].is_string()
        || data["workspace"]
            .as_str()
            .and_then(|s| Path::new(s).canonicalize().ok())
            != Some(root.canonicalize().map_err(|e| e.to_string())?)
        || list(&data["files"]).is_empty()
    {
        return Err("Incompatible undo record or workspace. Nothing was undone.".into());
    }
    if token.is_some_and(|t| data["report_id"] != t) {
        return Err("That report does not match the last apply. Nothing was undone.".into());
    }
    Ok(data)
}

/// Show only the conflicting hunk from the authenticated record. The
/// adjacent patch file may be stale or missing and is never executed.
fn saved_change(hunk: &Value) -> String {
    let mut hint = String::from("\nSaved reverse edit for manual review");
    for (sign, key) in [('-', "after"), ('+', "before")] {
        let text = hunk[key].as_str().unwrap_or("");
        for (i, line) in text.lines().enumerate() {
            if i == 6 {
                hint.push_str("\n  …");
                break;
            }
            hint.push('\n');
            hint.push(sign);
            let mut chars = line.chars();
            hint.extend(chars.by_ref().take(128));
            if chars.next().is_some() {
                hint.push('…');
            }
        }
    }
    hint
}

fn reverse<'a>(
    root: &Path,
    entry: &'a Value,
    result: &mut UndoResult,
    write: bool,
) -> Result<Option<Change<'a>>> {
    let file = entry["path"].as_str().ok_or("Missing undo path")?;
    let path = workspace::destination(root, file)?;
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !workspace::ordinary(&meta) || meta.permissions().readonly() {
        return Err(format!(
            "Read-only or aliased file {file:?}. Nothing was undone."
        ));
    }
    let src = workspace::source(root, file).ok_or_else(|| format!("Could not read {file:?}"))?;
    let exact = entry["after_hash"] == hash(src.as_bytes());
    let conflict = || {
        format!("{file:?} changed on or near an applied line, or the match is ambiguous. Nothing was undone. Review {PATCH} manually.")
    };
    let mut ranges = vec![];
    let mut edits = vec![];
    let mut last = None;
    for h in list(&entry["hunks"]) {
        let conflict = || format!("{}{}", conflict(), saved_change(h));
        let after = h["after"].as_str().ok_or_else(conflict)?;
        let before = h["before"].as_str().ok_or_else(conflict)?;
        let at = if exact {
            h["start"].as_u64().ok_or_else(conflict)? as usize
        } else {
            if h["unique"] != true {
                return Err(conflict());
            }
            let i = unique(&src, after).ok_or_else(conflict)?;
            let (left, right) = neighbors(&src, i..i + after.len());
            if left != h["left"] && right != h["right"] {
                return Err(conflict());
            }
            i
        };
        let end = at.checked_add(after.len()).ok_or_else(conflict)?;
        if last.is_some_and(|l| at < l) || src.get(at..end) != Some(after) {
            return Err(conflict());
        }
        last = Some(end);
        ranges.push((at..end, before.len()));
        edits.push((at..end, before));
    }
    let mut restored = src.clone();
    for (range, replacement) in edits.into_iter().rev() {
        restored.replace_range(range, replacement);
    }
    if restored == src
        || restored.len() > 2 * 1024 * 1024
        || (exact && hash(restored.as_bytes()) != entry["before_hash"])
    {
        return Err(conflict());
    }
    result
        .patch
        .push_str(&crate::patch::unified(file, &src, &restored, &ranges));
    result.files.push(file.into());
    result.preserved |= !exact;
    if !write {
        return Ok(None);
    }
    let staged =
        workspace::Pending::stage(&path, restored.as_bytes(), Some(meta.permissions()), true)?;
    Ok(Some(Change {
        file,
        original: src,
        updated: restored,
        staged,
    }))
}

/// Preview is entirely read-only on sources. Replacing a report never
/// destroys the prior undo slot. Undo never reactivates a spent apply ID.
pub fn undo(root: &Path, token: Option<&str>, mode: Undo) -> Result<UndoResult> {
    let data = read(root, token)?;
    let mut result = UndoResult {
        patch: String::new(),
        files: vec![],
        preserved: false,
        report_id: data["report_id"].as_str().unwrap_or_default().to_owned(),
        numbers: list(&data["numbers"])
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    };
    let mut pending = vec![];
    if mode != Undo::Forget {
        for entry in list(&data["files"]) {
            if let Some(change) = reverse(root, entry, &mut result, mode == Undo::Restore)? {
                pending.push(change);
            }
        }
        if mode == Undo::Preview {
            return Ok(result);
        }
    }
    let mut updates = vec![
        Update::new(root.join(RECORD), None)?,
        Update::new(root.join(PATCH), None)?,
        Update::new(receipt(root)?.with_extension("undo"), None)?,
    ];
    if let Ok(mut report) = snapshot(root, None) {
        if report["report_id"] == data["report_id"] {
            report["application"]["state"] = json!(if mode == Undo::Forget {
                "forgotten"
            } else {
                "undone"
            });
            updates.extend(stage_report(root, &report, Some(receipt(root)?), false)?);
        } else if mode == Undo::Restore {
            // The newer analysis describes the pre-undo source.
            report["application"] = json!({"state":"stale","numbers":[]});
            updates.extend(stage_report(root, &report, Some(receipt(root)?), false)?);
        }
    } else if mode == Undo::Restore {
        // An older analysis need not authenticate under the new version.
        // Never let its old export look current after a successful recovery.
        for file in ["index.html", "filtered.html", "redacted.html"] {
            updates.push(Update::new(root.join("target/borrowmap").join(file), None)?);
        }
    }
    if data != read(root, token)? {
        return Err("The undo record changed. Nothing was undone.".into());
    }
    transaction::install(root, pending, updates)?;
    Ok(result)
}
