//! Borrow Cargo's warm registry units by value, never by alias. A copy
//! from an in-place baseline lives only for the current trials. Cargo
//! still checks its own fingerprints on every path.
//! Different layouts, existing scratch entries and external targets fall
//! back to normal compilation without affecting the verification decision.
mod registry;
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
        Self::copy(units(stdout, target), target, scratch)
    }
    fn copy(units: BTreeSet<PathBuf>, target: &Path, scratch: &Path) -> Self {
        let mut seeds = Self::default();
        let dest = scratch.join("target");
        if !same_directory(target) || !same_directory(&dest) || target.starts_with(scratch) {
            return seeds;
        }
        let mut budget = 512 * 1024 * 1024;
        for rel in units {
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
pub(super) fn cold_start(
    run: &crate::runner::Run,
    root: &Path,
    scratch: &Path,
    target: &Path,
) -> usize {
    registry::cold_start(run, root, scratch, target).unwrap_or_default()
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

/// A failed incremental rustc invocation can leave a large unfinished
/// dependency graph. Repeated unsuccessful candidates accumulate these
/// even when a later patch succeeds. Keep the last successful caches.
/// Only the ordinary, private debug profile is recognized. Missing locks,
/// an unfamiliar layout or any contention leave cleanup to the compiler.
pub(super) fn trim_trials(root: &Path) {
    let target = root.join("target/borrowmap/scratch/target");
    for dir in [
        target.join("debug"),
        target.join("workspace-trials/target/debug"),
    ] {
        let inc = dir.join("incremental");
        if !same_directory(&inc) {
            continue;
        }
        let Some(_cargo) = exclusive(&dir.join(".cargo-lock")) else {
            continue;
        };
        let Some(_build) = exclusive(&dir.join(".cargo-build-lock")) else {
            continue;
        };
        for unit in subdirs(&inc) {
            for session in subdirs(&unit) {
                let Some(id) = session
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_suffix("-working"))
                    .filter(|id| {
                        id.starts_with("s-")
                            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    })
                else {
                    continue;
                };
                let part = session.join("dep-graph.part.bin");
                if !plain(&part) {
                    continue;
                }
                if let Some(_session) = exclusive(&unit.join(format!("{id}.lock"))) {
                    // Unlink precisely this temporary file. Leave the session
                    // directory, lock and all other files to rustc's own GC.
                    let _ = fs::remove_file(part);
                }
            }
        }
    }
}

/// Logical bytes in the scratch tree. Do not follow links or search
/// outside the mirror. Bound the work on unusually large or changing trees.
pub(super) fn scratch_bytes(path: &Path) -> Option<u64> {
    if !same_directory(path) {
        return None;
    }
    let mut pending = vec![path.to_owned()];
    let mut total = 0u64;
    let mut budget = 100_000usize;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).ok()? {
            budget = budget.checked_sub(1)?;
            let child = entry.ok()?;
            let meta = child.metadata().ok()?;
            if !workspace::direct(&meta) {
                continue;
            }
            if meta.is_dir() {
                pending.push(child.path());
            } else if meta.is_file() {
                total = total.checked_add(meta.len())?;
            }
        }
    }
    Some(total)
}

fn subdirs(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|path| {
            path.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && workspace::direct(&m))
        })
}

fn plain(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| workspace::ordinary(&m))
}

// A close can leave a lock active until the OS reclaims the last reference
// to the open file. In particular, a second pass on macOS may still see a
// busy file. Unlock explicitly before closing on every path out of a trial.
struct TrialLock(File);

impl Drop for TrialLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn exclusive(path: &Path) -> Option<TrialLock> {
    if !plain(path) {
        return None;
    }
    let file = File::options().read(true).write(true).open(path).ok()?;
    file.try_lock().ok()?;
    Some(TrialLock(file))
}

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unlocked_partial_graphs_in_the_private_build_are_discarded() {
        let root = support::temp_dir("trial-cache").canonicalize().unwrap();
        let profile = root.join("target/borrowmap/scratch/target/debug");
        let inc = profile.join("incremental/mine-123");
        let abandoned = inc.join("s-123-xyz-working");
        let success = inc.join("s-123-xyz-success");
        let own = root.join("target/debug/incremental/mine-123/s-123-xyz-working");
        for dir in [&abandoned, &success, &own] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("dep-graph.part.bin"), "tmp").unwrap();
        }
        let part = abandoned.join("dep-graph.part.bin");
        fs::write(abandoned.join("dep-graph.bin"), "final").unwrap();
        let locks = [
            profile.join(".cargo-lock"),
            profile.join(".cargo-build-lock"),
            inc.join("s-123-xyz.lock"),
        ];
        for lock in &locks {
            trim_trials(&root);
            assert!(part.exists(), "incomplete layout");
            File::create(lock).unwrap();
        }
        for path in inc.ancestors() {
            let meta = path.symlink_metadata().unwrap();
            assert!(
                meta.is_dir() && workspace::direct(&meta),
                "unexpected alias on {}",
                path.display()
            );
        }
        assert!(same_directory(&inc) && plain(&part));
        trim_trials(&root);
        assert!(!part.exists(), "idle graph was not trimmed");
        fs::write(&part, "next").unwrap();
        for lock in &locks {
            let _busy =
                exclusive(lock).unwrap_or_else(|| panic!("did not release {}", lock.display()));
            trim_trials(&root);
            assert!(part.exists(), "workspace in use");
        }
        trim_trials(&root);
        assert!(!part.exists(), "graph still present after releasing locks");
        assert_eq!(fs::read(abandoned.join("dep-graph.bin")).unwrap(), b"final");
        assert!(success.join("dep-graph.part.bin").is_file());
        assert!(own.join("dep-graph.part.bin").is_file());
        assert!(locks.iter().all(|p| p.is_file()));
        #[cfg(unix)]
        {
            fs::hard_link(own.join("dep-graph.part.bin"), &part).unwrap();
            trim_trials(&root);
            assert!(part.is_file());
            fs::remove_file(&part).unwrap();
            std::os::unix::fs::symlink(&own, inc.join("s-123-alt-working")).unwrap();
            File::create(inc.join("s-123-alt.lock")).unwrap();
            std::os::unix::fs::symlink(own.join("dep-graph.part.bin"), &part).unwrap();
            trim_trials(&root);
            assert!(part.is_symlink());
            assert!(own.join("dep-graph.part.bin").is_file());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
