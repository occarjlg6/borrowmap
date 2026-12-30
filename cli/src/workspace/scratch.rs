//! Inspect exactly one private tree, without following a link. Never accept
//! a path from a report, command line, Cargo target override or marker.
pub mod purge;
use super::Result;
use crate::{apply, workspace};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::fs::{File, Metadata};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

type Id = (u64, u64);
#[cfg(unix)]
pub(crate) fn identity(_: &Path, m: &Metadata) -> io::Result<(Id, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok(((m.dev(), m.ino()), m.nlink()))
}
#[cfg(windows)]
pub(crate) fn identity(path: &Path, _: &Metadata) -> io::Result<(Id, u64)> {
    let h = winapi_util::Handle::from_path_any(path)?;
    let info = winapi_util::file::information(&h)?;
    Ok((
        (info.volume_serial_number(), info.file_index()),
        info.number_of_links(),
    ))
}
#[cfg(not(any(unix, windows)))]
pub(crate) fn identity(_: &Path, _: &Metadata) -> io::Result<(Id, u64)> {
    Err(io::Error::other(
        "Cache identity unavailable on this system",
    ))
}

pub(super) fn locked_file(file: &File, path: &Path, meta: &Metadata) -> Result<bool> {
    let (id, links) = identity(path, meta).map_err(err)?;
    #[cfg(windows)]
    let held = {
        let info = winapi_util::file::information(file).map_err(err)?;
        (info.volume_serial_number(), info.file_index())
    };
    #[cfg(not(windows))]
    let held = identity(path, &file.metadata().map_err(err)?)
        .map_err(err)?
        .0;
    Ok(links == 1 && held == id)
}

fn inspect(p: &Path) -> Result<Option<Metadata>> {
    match p.symlink_metadata() {
        Ok(m) if workspace::direct(&m) && (m.is_dir() || m.is_file()) => Ok(Some(m)),
        Ok(_) => Err(format!(
            "Unsafe link or special file in BorrowMap storage at {}",
            p.display()
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot inspect {} ({e})", p.display())),
    }
}

fn directory(path: &Path) -> Result<bool> {
    match inspect(path)? {
        None => Ok(false),
        Some(m) if m.is_dir() => Ok(true),
        _ => Err(format!("Expected directory at {}", path.display())),
    }
}

pub fn present(root: &Path) -> Result<bool> {
    let out = root.join("target/borrowmap");
    if !directory(root)? || !directory(&root.join("target"))? || !directory(&out)? {
        return Ok(false);
    }
    let lock = out.join("workspace.lock");
    match inspect(&lock)? {
        Some(m) if workspace::ordinary(&m) && identity(&lock, &m).map_err(err)?.1 == 1 => Ok(true),
        None if !directory(&out.join("scratch"))? => Ok(false),
        _ => Err("No safe BorrowMap lock for this cache. Nothing removed.".into()),
    }
}

fn err(e: io::Error) -> String {
    format!("Cannot verify BorrowMap storage ({e})")
}

fn marker(root: &Path, id: Id) -> Result<String> {
    let path = root.canonicalize().map_err(err)?;
    Ok(format!(
        "borrowmap-scratch-v1 {} {} {}\n",
        apply::hash(path.as_os_str().as_encoded_bytes()),
        id.0,
        id.1
    ))
}

fn owner(root: &Path, scratch: &Path, id: Id) -> Result<bool> {
    let stamp = root.join("target/borrowmap/scratch.id");
    let known = if let Some(m) = inspect(&stamp)? {
        if !workspace::ordinary(&m) || m.len() > 256 || identity(&stamp, &m).map_err(err)?.1 != 1 {
            false
        } else {
            fs::read(&stamp).map_err(err)? == marker(root, id)?.as_bytes()
        }
    } else {
        // Upgrade path for a 0.5.0 mirror. A project-supplied tree or JSON
        // alone is insufficient. Verify the separate local analysis receipt.
        if directory(&scratch.join("target"))?
            && inspect(&scratch.join("Cargo.toml"))?.is_some_and(|m| workspace::ordinary(&m))
            && inspect(&root.join("target/borrowmap/latest.json"))?
                .is_some_and(|m| workspace::ordinary(&m))
            && apply::snapshot(root, None).is_ok_and(|report| {
                report.get("member_manifests").is_none()
                    && report["invocation"].get("cache_mib").is_none()
            })
        {
            return Ok(false);
        }
        false
    };
    if !known {
        return Err("Unverified scratch directory. Inspect target/borrowmap/scratch manually. Nothing removed.".into());
    }
    Ok(true)
}

// Device boundaries catch ordinary mounts. Linux bind mounts on the same
// device also need to be excluded, including binds into a nested directory.
#[cfg(target_os = "linux")]
fn mounts(scratch: &Path) -> Result<BTreeSet<PathBuf>> {
    use std::os::unix::ffi::OsStringExt;
    let base = scratch.canonicalize().map_err(err)?;
    let mut paths = BTreeSet::new();
    for row in fs::read("/proc/self/mountinfo")
        .map_err(err)?
        .split(|c| *c == b'\n')
    {
        let Some(mut item) = row.split(|c| *c == b' ').nth(4) else {
            continue;
        };
        let mut bytes = Vec::new();
        while let Some((&ch, rest)) = item.split_first() {
            if ch == b'\\' && rest.len() >= 3 && rest[..3].iter().all(|v| matches!(v, b'0'..=b'7'))
            {
                bytes.push(((rest[0] - b'0') << 6) | ((rest[1] - b'0') << 3) | (rest[2] - b'0'));
                item = &rest[3..];
            } else {
                bytes.push(ch);
                item = rest;
            }
        }
        let point = PathBuf::from(std::ffi::OsString::from_vec(bytes));
        if let Ok(rel) = point.strip_prefix(&base) {
            paths.insert(scratch.join(rel));
        }
    }
    Ok(paths)
}

// New Cargo layouts store each test executable beside its fingerprint
// and dependency info. Only evict whole self-contained test units. Older
// or custom layouts fall back to eviction of the full private copy.
fn test_unit<'a>(scratch: &Path, p: &'a Path) -> Option<&'a Path> {
    let name = p.file_name()?.to_str()?;
    if !name.starts_with("test-")
        || !name.ends_with(".json")
        || !p.parent()?.ends_with("fingerprint")
    {
        return None;
    }
    let unit = p.parent()?.parent()?;
    let hash = unit.file_name()?.to_str()?;
    if hash.len() != 16 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let build = unit.parent()?.parent()?.strip_prefix(scratch).ok()?;
    (build == Path::new("target/debug/build") || build == Path::new("target/release/build"))
        .then_some(unit)
}

struct Tree {
    bytes: u64,
    token: u64,
    stamped: bool,
    id: Id,
    // Cooperate with an older, still-running Cargo child after interruption.
    _locks: Vec<(PathBuf, File)>,
    tests: BTreeSet<PathBuf>,
}

impl Tree {
    fn scan(root: &Path) -> Result<Option<Self>> {
        let scratch = root.join("target/borrowmap/scratch");
        if !present(root)? || !directory(&scratch)? {
            return Ok(None);
        }
        let id = identity(&scratch, &scratch.symlink_metadata().map_err(err)?)
            .map_err(err)?
            .0;
        let outer = root.join("target/borrowmap");
        let ((device, _), _) =
            identity(&outer, &outer.symlink_metadata().map_err(err)?).map_err(err)?;
        if id.0 != device {
            return Err("Scratch is a separate filesystem. Nothing removed.".into());
        }
        #[cfg(target_os = "linux")]
        if !mounts(&scratch)?.is_empty() {
            return Err("Mount inside scratch. Nothing removed.".into());
        }
        let stamped = owner(root, &scratch, id)?;
        let mut seen = BTreeMap::new();
        let mut locks = Vec::new();
        let mut tests = BTreeSet::new();
        let mut token = DefaultHasher::new();
        let mut stack = vec![scratch.clone()];
        let mut bytes = 0u64;
        let mut remaining = 1_000_000usize;
        while let Some(path) = stack.pop() {
            let m = inspect(&path)?.ok_or("Cache changed during inspection. Retry.")?;
            let (key, links) = identity(&path, &m).map_err(err)?;
            if key.0 != id.0 {
                return Err("Mount inside scratch. Nothing removed.".into());
            }
            (key, &path, m.len(), m.modified().ok(), links).hash(&mut token);
            if m.is_dir() {
                let mut children = vec![];
                for item in fs::read_dir(&path).map_err(err)? {
                    remaining = remaining
                        .checked_sub(1)
                        .ok_or("Cache has too many entries to verify safely.")?;
                    children.push(item.map_err(err)?.path());
                }
                children.sort_unstable();
                stack.extend(children);
            } else {
                if let Some(unit) = test_unit(&scratch, &path) {
                    tests.insert(unit.to_owned());
                }
                if path.ends_with(".cargo-lock") || path.ends_with(".cargo-build-lock") {
                    if links != 1 {
                        return Err("Aliased Cargo lock. Nothing removed.".into());
                    }
                    let f = File::options()
                        .read(true)
                        .write(true)
                        .open(&path)
                        .map_err(err)?;
                    f.try_lock()
                        .map_err(|_| "Cargo is using the cache. Retry after it exits.")?;
                    locks.push((path.clone(), f));
                }
                // Cargo hard-links some of its own artifacts. Count those
                // bytes once, and refuse links with any name outside scratch.
                if links != 1 {
                    let (wanted, total) = seen.entry(key).or_insert((links, 0u64));
                    if *wanted != links {
                        return Err("Cache link count changed. Retry.".into());
                    }
                    *total += 1;
                    if *total > 1 {
                        continue;
                    }
                }
                bytes = bytes.checked_add(m.len()).ok_or("Cache size overflow")?;
            }
        }
        if seen.values().any(|(expected, count)| expected != count) {
            return Err("External hard link in scratch. Nothing removed.".into());
        }
        Ok(Some(Self {
            bytes,
            token: token.finish(),
            stamped,
            id,
            _locks: locks,
            tests,
        }))
    }
    fn check(&self, root: &Path) -> Result<PathBuf> {
        let path = root.join("target/borrowmap/scratch");
        if present(root)?
            && directory(&path)?
            && identity(&path, &path.symlink_metadata().map_err(err)?)
                .map_err(err)?
                .0
                == self.id
            && owner(root, &path, self.id)? == self.stamped
        {
            return Ok(path);
        }
        Err("Cache changed. Inspect it again.".into())
    }
    fn remove(self, root: &Path) -> Result<()> {
        let path = self.check(root)?;
        // std's recursive remover does not follow interior symbolic links.
        // On Windows a lock handle can keep the parent directory alive.
        #[cfg(windows)]
        drop(self._locks);
        fs::remove_dir_all(&path)
            .map_err(|e| format!("Cache cleanup incomplete ({e}). Retry cargo borrowmap clean."))?;
        // An inode can be reused after removal. A subsequent, unrelated
        // directory at this path must not inherit the old marker.
        if self.stamped {
            fs::remove_file(root.join("target/borrowmap/scratch.id")).map_err(err)?;
        }
        Ok(())
    }
    fn trim_tests(&self, root: &Path) -> Result<bool> {
        self.check(root)?;
        for unit in &self.tests {
            if directory(unit)? {
                fs::remove_dir_all(unit).map_err(err)?;
            }
        }
        Ok(!self.tests.is_empty())
    }
    fn trim(&mut self, root: &Path) -> Result<()> {
        let target = self.check(root)?.join("target");
        // Evict reconstructible *whole* trees before giving up warm
        // dependencies. Never choose individual rustc fingerprint files.
        if directory(&target)? {
            for rel in [
                "workspace-trials",
                "debug/incremental",
                "release/incremental",
            ] {
                let path = target.join(rel);
                if directory(path.parent().unwrap())? && directory(&path)? {
                    // A nested Cargo target owns its own locks. On Windows,
                    // release just those handles before removing its tree.
                    #[cfg(windows)]
                    self._locks.retain(|(file, _)| !file.starts_with(&path));
                    fs::remove_dir_all(path).map_err(err)?;
                }
            }
        }
        Ok(())
    }
}

/// Called under the workspace lock before mirroring. Only mark an empty
/// directory we just created or a verified, pre-marker installation.
pub(super) fn prepare(root: &Path) -> Result<()> {
    let out = root.join("target/borrowmap");
    let scratch = out.join("scratch");
    let id = if let Some(tree) = Tree::scan(root)? {
        if tree.stamped {
            return Ok(());
        }
        tree.id
    } else {
        if !present(root)? {
            return Err("Missing workspace lock.".into());
        }
        workspace::create_private_dir(&scratch).map_err(err)?;
        // If a full disk or a permissions error prevents marking, do not
        // leave a new, unusable empty mirror blocking the next attempt.
        let result = (|| {
            let id = identity(&scratch, &scratch.symlink_metadata().map_err(err)?)
                .map_err(err)?
                .0;
            workspace::write_private(&out.join("scratch.id"), marker(root, id)?.as_bytes())
        })();
        if result.is_err() {
            let _ = fs::remove_dir(&scratch);
        }
        return result;
    };
    workspace::write_private(&out.join("scratch.id"), marker(root, id)?.as_bytes())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permit {
    pub bytes: u64,
    token: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Status,
    Preview,
    Clean,
    Confirm(Permit),
}

/// Read and optionally clean a verified mirror in one critical section.
/// Even a confirmed prompt must refer to the current inventory.
pub fn access(
    root: &Path,
    action: Action,
    checkpoint: impl FnOnce() -> Result<()>,
) -> Result<Option<Permit>> {
    // Never scan a newly arrived directory if there was no lock at
    // entry. Even a cold start in another terminal can race a cleanup.
    if !present(root)? {
        checkpoint()?;
        return if matches!(action, Action::Confirm(_)) {
            Err("Cache changed. Press K to inspect it again.".into())
        } else {
            Ok(None)
        };
    }
    let _guard = workspace::lock_existing(root)?;
    let tree = Tree::scan(root)?;
    let permit = tree.as_ref().map(|tree| Permit {
        bytes: tree.bytes,
        token: tree.token,
    });
    if let Action::Confirm(token) = action {
        if permit != Some(token) {
            return Err("Cache changed. Press K to inspect it again.".into());
        }
    }
    checkpoint()?;
    if let Some(tree) = tree.filter(|_| matches!(action, Action::Clean | Action::Confirm(_))) {
        tree.remove(root)?;
    }
    Ok(permit)
}

/// Apply the cap once, after all configurations and subprocesses have
/// finished. This also runs after a cancellation or a failed build.
pub fn finish(root: &Path, limit: u64) -> Result<(u64, u64)> {
    let Some(mut tree) = Tree::scan(root)? else {
        return Ok((0, 0));
    };
    let before = tree.bytes;
    if limit == 0 {
        tree.remove(root)?;
        return Ok((before, 0));
    }
    if before <= limit {
        return Ok((before, before));
    }
    tree.trim(root)?;
    drop(tree);
    let Some(tree) = Tree::scan(root)? else {
        return Err("Cache changed during cleanup.".into());
    };
    if tree.bytes <= limit {
        return Ok((before, tree.bytes));
    }
    if tree.trim_tests(root)? {
        drop(tree);
        let Some(tree) = Tree::scan(root)? else {
            return Err("Cache changed during cleanup.".into());
        };
        if tree.bytes <= limit {
            return Ok((before, tree.bytes));
        }
        tree.remove(root)?;
    } else {
        tree.remove(root)?;
    }
    Ok((before, 0))
}
