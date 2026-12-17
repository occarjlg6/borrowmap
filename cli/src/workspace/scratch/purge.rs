//! Full checkout cleanup. Never use a report path as a deletion target.
//! An independent receipt in user state identifies the directories and
//! generated files. Verify the whole selection before unlinking anything.
use super::{directory, err, identity, inspect, present, Tree};
use crate::{
    apply,
    workspace::{self, Result},
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const OUTPUTS: &[&str] = &[
    "latest.json",
    "index.html",
    "redacted.html",
    "filtered.html",
    "last-apply.json",
    "last-apply.patch",
];

fn binding(root: &Path) -> Result<String> {
    let mut keys = String::new();
    for name in [
        "",
        "target",
        "target/borrowmap",
        "target/borrowmap/workspace.lock",
    ] {
        let path = root.join(name);
        let m = inspect(&path)?.ok_or("Storage changed. Try again.")?;
        let (id, _) = identity(&path, &m).map_err(err)?;
        keys.push_str(&format!("{id:?}.{:?}\n", m.created().ok()));
    }
    Ok(apply::hash(keys.as_bytes()))
}

fn initial(root: &Path, created_target: bool) -> Result<Value> {
    Ok(json!({"version":1,"identity":binding(root)?,"created_target":created_target,"files":{}}))
}

pub(in crate::workspace) fn created(root: &Path, made_target: bool) {
    // Capture provenance even if analysis is interrupted before publication.
    if let (Ok(path), Ok(info)) = (apply::receipt_path(root, true), initial(root, made_target)) {
        let _ =
            workspace::write_private(&path.with_extension("storage"), info.to_string().as_bytes());
    }
}

fn inventory(root: &Path, path: &Path) -> Result<Option<Value>> {
    if inspect(path)?.is_none() {
        return Ok(None);
    }
    let bytes = workspace::read_private(path, 4096)?;
    let inv: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid storage receipt.")?;
    if inv["version"] != 1 || !inv["files"].is_object() {
        return Err("Invalid storage receipt.".into());
    }
    Ok((inv["identity"] == binding(root)?).then_some(inv))
}

/// Include cleanup hashes in the same rollback boundary as the report,
/// exported HTML and undo. Never adopt an existing file by name.
pub(crate) fn record<'a>(
    root: &Path,
    edits: impl Iterator<Item = (&'a Path, Option<&'a [u8]>)>,
) -> Result<Option<(PathBuf, Vec<u8>)>> {
    let out = root.join("target/borrowmap");
    let mut changes = edits
        .filter_map(|(path, after)| {
            let name = path.file_name()?.to_str()?;
            (path.parent() == Some(out.as_path()) && OUTPUTS.contains(&name))
                .then_some((name, after))
        })
        .peekable();
    if changes.peek().is_none() {
        return Ok(None);
    }
    let Ok(receipt) = apply::receipt_path(root, false) else {
        return Ok(None);
    };
    let path = receipt.with_extension("storage");
    let mut info = match inventory(root, &path)? {
        Some(inv) => inv,
        None => initial(root, false)?,
    };
    let files = info["files"].as_object_mut().unwrap();
    for (name, after) in changes {
        if let Some(bytes) = after {
            files.insert(name.to_string(), Value::String(apply::hash(bytes)));
        } else {
            files.remove(name);
        }
    }
    Ok(Some((path, info.to_string().into_bytes())))
}

/// Previous preview builds already authenticated the JSON separately.
/// An old HTML page is eligible only if it can be reproduced exactly.
fn legacy(root: &Path) -> Result<Value> {
    let report = apply::snapshot(root, None).map_err(|_| {
        "Unverified target/borrowmap. Inspect it or run a fresh analysis. Nothing removed."
    })?;
    let out = root.join("target/borrowmap");
    let mut info = initial(root, false)?;
    info["files"]["latest.json"] = json!(apply::hash(&workspace::read_private(
        &out.join("latest.json"),
        64 << 20
    )?));
    if out.join("index.html").exists() {
        info["files"]["index.html"] = json!(apply::hash(crate::html::render(&report).as_bytes()));
    }
    if out.join("redacted.html").exists() {
        info["files"]["redacted.html"] =
            json!(apply::hash(crate::html::redacted(&report).as_bytes()));
    }
    Ok(info)
}

#[derive(Default)]
pub struct Cleanup {
    pub bytes: u64,
    pub scratch: bool,
    pub reports: bool,
    pub undo: bool,
    pub present: bool,
    pub target: bool,
}

fn regular(path: &Path, device: u64) -> Result<u64> {
    let m = inspect(path)?.ok_or("Missing BorrowMap file. Try again.")?;
    let (id, links) = identity(path, &m).map_err(err)?;
    if !workspace::ordinary(&m) || id.0 != device || links != 1 || m.permissions().readonly() {
        return Err(format!(
            "Unsafe entry at {}. Nothing removed.",
            path.display()
        ));
    }
    Ok(m.len())
}

fn verify(path: &Path, digest: &Value) -> Result<()> {
    let bytes = workspace::read_private(path, 128 << 20)?;
    if digest != &apply::hash(&bytes) {
        return Err(format!(
            "Unverified file at {}. Inspect it first.",
            path.display()
        ));
    }
    Ok(())
}

fn remove(path: &Path) -> Result<()> {
    fs::remove_file(path).map_err(|e| format!("Cleanup incomplete at {} ({e}).", path.display()))
}

/// With the workspace lock held, preflight the complete tree. The undo
/// switch must be explicit, including in noninteractive pipelines.
pub fn clean(
    root: &Path,
    preview: bool,
    forget: bool,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<Cleanup> {
    let target = root.join("target");
    let out = target.join("borrowmap");
    let lock = out.join("workspace.lock");
    checkpoint()?;
    if !present(root)? {
        if directory(&out)? {
            return Err(
                "Unverified target/borrowmap without a lock. Inspect it manually. Nothing removed."
                    .into(),
            );
        }
        return Ok(Cleanup::default());
    }
    let guard = workspace::lock_existing(root)?;
    let device = identity(root, &root.symlink_metadata().map_err(err)?)
        .map_err(err)?
        .0
         .0;
    for dir in [&target, &out] {
        let m = dir.symlink_metadata().map_err(err)?;
        if !workspace::directory(&m)
            || identity(dir, &m).map_err(err)?.0 .0 != device
            || m.permissions().readonly()
        {
            return Err(format!(
                "Unsafe storage directory at {}. Nothing removed.",
                dir.display()
            ));
        }
    }
    #[cfg(target_os = "linux")]
    if super::mounts(&target)?
        .iter()
        .any(|p| p == &target || p.starts_with(&out))
    {
        return Err("Mounted BorrowMap storage. Nothing removed.".into());
    }
    let receipt = apply::receipt_path(root, false).map_err(|_| {
        "No local storage receipt. Inspect target/borrowmap manually. Nothing removed."
    })?;
    let proof = receipt.with_extension("storage");
    let info = match inventory(root, &proof)? {
        Some(info) => info,
        None if inspect(&proof)?.is_none() => legacy(root)?,
        None => return Err("Storage directories or lock changed. Nothing removed.".into()),
    };
    let tree = Tree::scan(root)?;
    let mut result = Cleanup {
        present: true,
        bytes: tree.as_ref().map_or(0, |t| t.bytes),
        scratch: tree.is_some(),
        target: info["created_target"] == true && fs::read_dir(&target).map_err(err)?.count() == 1,
        ..Default::default()
    };
    let mut generated = Vec::new();
    for entry in fs::read_dir(&out).map_err(err)? {
        let entry = entry.map_err(err)?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or("Unknown filename in target/borrowmap. Nothing removed.")?;
        if name == "scratch" && tree.is_some() {
            continue;
        }
        let size = regular(&path, device)?;
        match name {
            "workspace.lock" if size == 0 => (),
            "scratch.id" if tree.as_ref().is_some_and(|t| t.stamped) => (),
            _ if OUTPUTS.contains(&name) => {
                verify(&path, &info["files"][name])?;
                if name.starts_with("last-apply.") {
                    result.undo = true;
                } else {
                    result.reports = true;
                }
                generated.push(name.to_owned());
            }
            _ => {
                return Err(format!(
                    "Unexpected file at {}. Move or inspect it first. Nothing removed.",
                    path.display()
                ))
            }
        }
        result.bytes = result.bytes.saturating_add(size);
    }
    if preview {
        return Ok(result);
    }
    if result.undo && !forget {
        return Err("Undo is available. To discard it and keep your edits, run cargo borrowmap clean --all --forget-undo. Nothing removed.".into());
    }
    if info["identity"] != binding(root)? {
        return Err("Storage changed. Nothing removed.".into());
    }
    checkpoint()?;
    if let Some(tree) = tree {
        tree.remove(root)?;
    }
    // Never use recursive removal for the parent directories. A late
    // arrival or concurrent replacement must survive even after preflight.
    generated.sort_by_key(|name| name.starts_with("last-apply."));
    for name in generated {
        let path = out.join(&name);
        regular(&path, device)?;
        verify(&path, &info["files"][&name])?;
        remove(&path)?;
    }
    // Remove only paired digests. Saved views and confirmations stay.
    for (path, name, prefix) in [
        (receipt.clone(), "latest.json", "v4.2:"),
        (receipt.with_extension("undo"), "last-apply.json", "undo1:"),
    ] {
        if let Some(hash) = info["files"][name].as_str() {
            if workspace::read_private(&path, 128)
                .is_ok_and(|bytes| bytes == format!("{prefix}{hash}").as_bytes())
            {
                remove(&path)?;
            }
        }
    }
    if info["identity"] != binding(root)? || fs::read_dir(&out).map_err(err)?.count() != 1 {
        return Err("Cleanup incomplete. Inspect remaining files in target/borrowmap.".into());
    }
    if inventory(root, &proof)?.as_ref() == Some(&info) {
        remove(&proof)?;
    }
    remove(&lock)?;
    drop(guard);
    fs::remove_dir(&out).map_err(|e| format!("Cleanup incomplete at target/borrowmap ({e})."))?;
    if result.target {
        match fs::remove_dir(&target) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => result.target = false,
            Err(e) => {
                return Err(format!(
                    "Could not remove the empty target directory ({e})."
                ))
            }
        }
    }
    Ok(result)
}
