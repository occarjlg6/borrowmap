//! Borrow Cargo's warm registry units by value, never by alias. A copy
//! lives only for the current trials. Cargo still checks its own fingerprints.
//! Different layouts, existing scratch entries and external targets fall
//! back to normal compilation without affecting the verification decision.
use cargo_borrowmap::{list, workspace};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Default)]
pub(super) struct Seeds(Vec<(PathBuf, PathBuf)>);

/// Only a complete, explicitly reported Cargo registry unit under
/// <profile>/build/<package>/<hash>/out is eligible. No workspace unit,
/// incremental tree, symlink, lock, user target or whole-cache clone.
fn units(stdout: &[u8], target: &Path) -> BTreeSet<PathBuf> {
    let mut result = BTreeSet::new();
    for line in stdout.split(|b| *b == b'\n') {
        let Ok(item) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let Some(id) = item["package_id"]
            .as_str()
            .filter(|s| s.starts_with("registry+"))
        else {
            continue;
        };
        let Some((package, _)) = id.rsplit_once('#').and_then(|(_, v)| v.split_once('@')) else {
            continue;
        };
        let dir = match item["reason"].as_str() {
            Some("compiler-artifact") => list(&item["filenames"])
                .first()
                .and_then(Value::as_str)
                .and_then(|p| Path::new(p).parent()),
            Some("build-script-executed") => item["out_dir"].as_str().map(Path::new),
            _ => None,
        };
        let Some(rel) = dir
            .filter(|d| d.ends_with("out"))
            .and_then(Path::parent)
            .and_then(|p| p.strip_prefix(target).ok())
        else {
            continue;
        };
        let parts = rel.components().collect::<Vec<_>>();
        if !(4..=5).contains(&parts.len())
            || !parts.iter().all(|c| matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let Some(hash) = rel.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if hash.len() != 16
            || !hash.bytes().all(|c| c.is_ascii_hexdigit())
            || !rel
                .parent()
                .is_some_and(|p| p.ends_with(Path::new("build").join(package)))
        {
            continue;
        }
        result.insert(rel.to_path_buf());
    }
    result
}

// Canonical Windows paths gain a verbatim prefix, which Cargo need not
// include. Check every directory in the path for junctions or symlinks
// instead of comparing prefixed and unprefixed strings.
fn same_directory(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && path.ancestors().all(|dir| {
            dir.symlink_metadata()
                .is_ok_and(|m| workspace::direct(&m) && m.is_dir())
        })
}

fn copy_contents(from: &Path, to: &Path, budget: &mut u64) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let dest = to.join(entry.file_name());
        let meta = source.symlink_metadata()?;
        if meta.is_dir() && same_directory(&source) {
            fs::create_dir(&dest)?;
            copy_contents(&source, &dest, budget)?;
        } else if meta.is_file() && workspace::direct(&meta) {
            *budget = budget
                .checked_sub(meta.len())
                .ok_or(io::ErrorKind::FileTooLarge)?;
            let mut input = File::open(&source)?;
            let mut output = File::options().create_new(true).write(true).open(&dest)?;
            if io::copy(&mut input, &mut output)? != meta.len()
                || input.metadata()?.modified()? != meta.modified()?
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // Preserve Cargo's own times on a byte-for-byte copy of the
            // registry unit only. Never backdate a workspace source or trial.
            output.set_modified(meta.modified()?)?;
            output.set_permissions(meta.permissions())?;
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

impl Seeds {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn seed(stdout: &[u8], target: &Path, scratch: &Path) -> Self {
        let mut seeds = Self::default();
        let dest = scratch.join("target");
        if !same_directory(target) || !same_directory(&dest) || target.starts_with(scratch) {
            return seeds;
        }
        let mut budget = 512 * 1024 * 1024;
        for rel in units(stdout, target) {
            let from = target.join(&rel);
            let to = dest.join(&rel);
            if !same_directory(&from) || to.symlink_metadata().is_ok() {
                continue;
            }
            let mut dir = dest.clone();
            if !rel.parent().unwrap().components().all(|part| {
                dir.push(part);
                workspace::private_dir(&dir).is_ok()
            }) {
                continue;
            }
            let tmp = dir.join(format!(".borrowmap-registry-{}", std::process::id()));
            if fs::create_dir(&tmp).is_err() {
                continue;
            }
            if copy_contents(&from, &tmp, &mut budget).is_ok() && fs::rename(&tmp, &to).is_ok() {
                seeds.0.push((dir, to));
            } else {
                let _ = fs::remove_dir_all(&tmp);
            }
        }
        seeds
    }
}
impl Drop for Seeds {
    fn drop(&mut self) {
        for (dir, path) in &self.0 {
            if same_directory(dir) && same_directory(path) {
                let _ = fs::remove_dir_all(path);
            }
        }
    }
}
