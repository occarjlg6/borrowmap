//! All compiler trials run under target/borrowmap/scratch. Holding lock()
//! serializes the whole sequence, including publishing or applying a report.
#[doc(hidden)]
pub mod scratch;
use crate::{apply::hash, list};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

type Result<T> = std::result::Result<T, String>;

/// A normal entry without symlink or reparse-point indirection.
pub fn direct(meta: &Metadata) -> bool {
    // Windows directory junctions can be reported as directories.
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

/// A direct regular file, with one directory entry on Unix.
pub fn ordinary(meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return false;
        }
    }
    direct(meta) && meta.is_file()
}

fn directory(meta: &Metadata) -> bool {
    direct(meta) && meta.is_dir()
}

fn info(path: &Path) -> Result<Option<Metadata>> {
    match path.symlink_metadata() {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot inspect {} ({e})", path.display())),
    }
}

/// Validate each component. A link pointing back into the workspace is still
/// an alias and must not be used to address a second file in a patch.
fn rust_path(root: &Path, file: &str) -> Option<PathBuf> {
    let path = Path::new(file);
    if path.extension()? != "rs"
        || file.starts_with('<')
        || file.contains(':')
        || file.chars().any(char::is_control)
        || !directory(&root.symlink_metadata().ok()?)
    {
        return None;
    }
    let mut dst = root.to_path_buf();
    let mut parts = path.components().peekable();
    while let Some(c) = parts.next() {
        let Component::Normal(name) = c else {
            return None;
        };
        if name.eq_ignore_ascii_case("target") || name.eq_ignore_ascii_case(".git") {
            return None;
        }
        #[cfg(windows)]
        if name.to_str()?.ends_with([' ', '.']) {
            return None;
        }
        dst.push(name);
        let m = dst.symlink_metadata().ok()?;
        if parts.peek().is_some() {
            if !directory(&m) {
                return None;
            }
        // Source reads can safely share an inode. Both scratch writes and
        // apply replace the directory entry, never truncate a linked inode.
        // Lock files, reports, scratch copies and receipts still require nlink=1.
        } else if !direct(&m) || !m.is_file() || m.len() > 2 * 1024 * 1024 {
            return None;
        }
    }
    #[cfg(unix)]
    if root.join(file).as_os_str() != dst.as_os_str() {
        return None;
    }
    Some(dst)
}

/// Use a single portable key for an input, whether Cargo, rustc, Git or
/// read_dir supplied it. A backslash is an ordinary filename byte on Unix.
pub fn report_path(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

pub fn source(root: &Path, file: &str) -> Option<String> {
    fs::read_to_string(rust_path(root, file)?).ok()
}

/// Atomically reserve a new directory. Never adopt an existing entry.
fn create_private_dir(path: &Path) -> io::Result<()> {
    let make = fs::DirBuilder::new();
    #[cfg(unix)]
    let make = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = make;
        builder.mode(0o700);
        builder
    };
    make.create(path)
}

pub fn private_dir(path: &Path) -> Result<()> {
    ensure_dir(path).map(|_| ())
}

fn ensure_dir(path: &Path) -> Result<bool> {
    match create_private_dir(path) {
        Ok(()) => Ok(true),
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && info(path)?.as_ref().is_some_and(directory) =>
        {
            Ok(false)
        }
        Err(e) => Err(format!("Expected directory {} ({e})", path.display())),
    }
}

/// Holds the cooperative workspace lock for the lifetime of one operation.
/// Closing just this handle may leave the lock active, e.g. while a child
/// spawned on another thread still has a duplicate before exec.
#[derive(Debug)]
#[must_use = "hold the guard for the entire BorrowMap operation"]
pub struct WorkspaceLock(File);

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn lock(root: &Path) -> Result<WorkspaceLock> {
    if !info(root)?.as_ref().is_some_and(directory) {
        return Err("Workspace root must be a real directory".into());
    }
    let target = root.join("target");
    let out = target.join("borrowmap");
    let made_target = ensure_dir(&target)?;
    let created = ensure_dir(&out)?;
    let guard = open_lock(root, true)?;
    if created {
        // Analysis still works without a writable user state directory.
        // In that case we never infer ownership of target from its name.
        scratch::purge::created(root, made_target);
    }
    Ok(guard)
}

/// Inspections and destructive operations must never recreate a vanished lock.
pub fn lock_existing(root: &Path) -> Result<WorkspaceLock> {
    if !scratch::present(root)? {
        return Err("Workspace storage changed. Try again.".into());
    }
    open_lock(root, false)
}

fn open_lock(root: &Path, create: bool) -> Result<WorkspaceLock> {
    let path = root.join("target/borrowmap/workspace.lock");
    if info(&path)?.is_some_and(|m| !ordinary(&m)) {
        return Err("Invalid workspace lock file".into());
    }
    let file = File::options()
        .read(true)
        .write(true)
        .truncate(false)
        .create(create)
        .open(&path)
        .map_err(|e| format!("Cannot open {} ({e})", path.display()))?;
    file.try_lock()
        .map_err(|e| format!("Another BorrowMap command may be running in this workspace ({e})"))?;
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !ordinary(&meta) || !scratch::locked_file(&file, &path, &meta)? {
        return Err("Workspace lock changed. Try again.".into());
    }
    Ok(WorkspaceLock(file))
}

#[cfg(all(test, unix))]
#[test]
fn workspace_lock_ends_with_the_operation_even_if_a_handle_survives() {
    let root = std::env::temp_dir().join(format!("borrowmap-lock-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let guard = lock(&root).unwrap();
    let duplicate = guard.0.try_clone().unwrap();
    assert!(lock(&root).is_err());
    drop(guard);
    let next = lock(&root).unwrap();
    drop(duplicate);
    assert!(lock(&root).is_err());
    drop(next);
    fs::remove_dir_all(&root).unwrap();
}

pub(crate) fn read_private(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let Some(meta) = info(path)?.filter(|m| ordinary(m) && m.len() <= limit) else {
        return Err("No usable analysis. Run cargo borrowmap again.".into());
    };
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !scratch::locked_file(&file, path, &meta)? {
        return Err("BorrowMap data changed while opening it.".into());
    }
    // Check the actual stream bound too. A writer can grow a file after
    // the metadata check, including during a scope or storage inspection.
    let mut data = Vec::with_capacity(meta.len().min(1024 * 1024) as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 != meta.len() || data.len() as u64 > limit {
        return Err("No usable analysis. Run cargo borrowmap again.".into());
    }
    Ok(data)
}

/// One staged file on the same filesystem as its destination. Never truncate
/// an existing path. A crash can leave an unused temporary file, so don't
/// rely on a unique process id alone.
pub(crate) struct Pending(PathBuf);
impl Pending {
    pub(crate) fn stage(
        path: &Path,
        bytes: &[u8],
        perms: Option<fs::Permissions>,
        durable: bool,
    ) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut open = File::options();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let (temp, mut f) = loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!(".borrowmap-{}-{next}.tmp", std::process::id());
            let tmp = path.with_file_name(name);
            match open.open(&tmp) {
                Ok(f) => break (Self(tmp), f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Cannot stage {} ({e})", path.display())),
            }
        };
        f.write_all(bytes).map_err(|e| e.to_string())?;
        if let Some(perms) = perms {
            f.set_permissions(perms).map_err(|e| e.to_string())?;
        }
        if durable {
            f.sync_all().map_err(|e| e.to_string())?;
        }
        Ok(temp)
    }

    pub(crate) fn commit(mut self, path: &Path) -> Result<()> {
        fs::rename(&self.0, path)
            .map_err(|e| format!("Cannot replace {} ({e})", path.display()))?;
        self.0.clear();
        Ok(())
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    if info(path)?.is_some_and(|m| !ordinary(&m)) {
        return Err(format!(
            "Refusing an aliased or special file at {}",
            path.display()
        ));
    }
    Pending::stage(path, bytes, None, false)?.commit(path)
}

pub(crate) fn destination(root: &Path, file: &str) -> Result<PathBuf> {
    rust_path(root, file)
        .ok_or_else(|| format!("Expected a regular Rust source inside the workspace: {file:?}"))
}

pub fn replace(root: &Path, file: &str, content: &str) -> Result<()> {
    let path = destination(root, file)?;
    let perms = fs::metadata(&path)
        .map_err(|e| e.to_string())?
        .permissions();
    Pending::stage(&path, content.as_bytes(), Some(perms), false)?.commit(&path)
}

fn equal_bytes(path: &Path, mut wanted: &[u8]) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let mut buf = [0; 16 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(wanted.is_empty());
        }
        let Some(tail) = wanted.strip_prefix(&buf[..n]) else {
            return Ok(false);
        };
        wanted = tail;
    }
}

fn remove_cache(path: &Path, m: &Metadata) -> Result<()> {
    // Deletion is confined to the managed scratch tree. remove_dir_all does
    // not follow interior symbolic links.
    let r = if m.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    r.map_err(|e| format!("Cannot refresh {} ({e})", path.display()))
}

/// Paths Cargo declared as inputs take precedence over directory heuristics.
/// Keep ordinary files outside packages too (e.g. include_str!("../docs/...")).
#[derive(Default)]
struct Mirror {
    important: BTreeSet<PathBuf>,
    ignored: BTreeSet<PathBuf>,
    remaining: u64,
    inputs: Inputs,
}

pub type Inputs = BTreeMap<String, Option<String>>;

fn cargo_input(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "rs")
        || matches!(
            path.file_name().and_then(|f| f.to_str()),
            Some("Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml")
        )
        || path.ends_with(".cargo/config")
        || path.ends_with(".cargo/config.toml")
}

mod inventory;
pub(crate) use inventory::scope_inputs;
pub use inventory::{inventory, Inventory};

fn cache_name(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|x| x.to_str()),
        Some(
            "node_modules"
                | ".venv"
                | "venv"
                | ".direnv"
                | ".nix-profile"
                | "__pycache__"
                | ".next"
                | ".cache"
                | "dist"
                | "out"
        )
    )
}

impl Mirror {
    fn new(root: &Path, meta: &Value) -> Self {
        let mut this = Self {
            remaining: 512 * 1024 * 1024,
            ..Self::default()
        };
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            ".cargo/config",
            ".cargo/config.toml",
            "rust-toolchain",
            "rust-toolchain.toml",
        ] {
            this.inputs.insert(file.to_owned(), None);
            this.important.insert(root.join(file));
        }
        for p in list(&meta["packages"]) {
            let paths = std::iter::once(&p["manifest_path"])
                .chain(list(&p["targets"]).iter().map(|t| &t["src_path"]))
                .chain(list(&p["dependencies"]).iter().map(|d| &d["path"]));
            for path in paths.filter_map(Value::as_str).map(Path::new) {
                this.important.insert(path.to_owned());
            }
        }
        // Git is optional. Ask it for ignored directories only, avoiding a walk
        // of the build cache. Never discard regular ignored source files.
        if root.join(".git").exists() {
            if let Ok(out) = std::process::Command::new("git")
                .current_dir(root)
                .args([
                    "ls-files",
                    "-z",
                    "--others",
                    "--ignored",
                    "--exclude-standard",
                    "--directory",
                    "--",
                    ".",
                    ":(exclude)target",
                ])
                .output()
            {
                if out.status.success() {
                    for d in out
                        .stdout
                        .split(|b| *b == 0)
                        .filter_map(|s| std::str::from_utf8(s).ok())
                        .filter_map(|s| s.strip_suffix('/'))
                    {
                        this.ignored.insert(root.join(d));
                    }
                }
            }
        }
        this
    }

    fn skip(&self, path: &Path) -> bool {
        (cache_name(path) || self.ignored.contains(path))
            && !self.important.iter().any(|p| p.starts_with(path))
    }

    fn mirror(&mut self, root: &Path, src: &Path, dest: &Path) -> Result<()> {
        let mut keep = BTreeSet::new();
        for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            if name.eq_ignore_ascii_case("target") || name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let from = entry.path();
            let to = dest.join(&name);
            let meta = from.symlink_metadata().map_err(|e| e.to_string())?;
            if !direct(&meta) || !(meta.is_dir() || meta.is_file()) {
                if cargo_input(&from) || self.important.iter().any(|p| p.starts_with(&from)) {
                    return Err(format!("Cargo input {} is a link or special file. Use a regular file for compiler trials.",from.display()));
                }
                // Never follow symlinks, including dangling links and junctions.
                continue;
            }
            if meta.is_dir() && self.skip(&from) {
                continue;
            }
            keep.insert(name);
            let mut previous = info(&to)?;
            if let Some(m) = &previous {
                if !directory(m) && !ordinary(m) {
                    return Err(format!("Unsafe entry in scratch copy: {}", to.display()));
                }
                if meta.is_dir() != m.is_dir() {
                    remove_cache(&to, m)?;
                    previous = None;
                }
            }
            if meta.is_dir() {
                if previous.is_none() {
                    private_dir(&to)?;
                }
                self.mirror(root, &from, &to)?;
            } else {
                self.remaining = self
                    .remaining
                    .checked_sub(meta.len())
                    .ok_or("Scratch copy exceeds 512 MiB.")?;
                let bytes =
                    fs::read(&from).map_err(|e| format!("Cannot read {} ({e})", from.display()))?;
                if cargo_input(&from) {
                    let key = from
                        .strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .ok_or("Non-UTF8 Rust input path")?;
                    self.inputs.insert(report_path(key), Some(hash(&bytes)));
                }
                if previous
                    .is_some_and(|m| meta.len() == m.len() && m.permissions() == meta.permissions())
                    && equal_bytes(&to, &bytes).map_err(|e| e.to_string())?
                {
                    continue;
                }
                Pending::stage(&to, &bytes, Some(meta.permissions()), false)?.commit(&to)?;
            }
        }
        // A prior trial, build script, or interrupted run may have created files
        // outside the build tree. They must not be visible on a subsequent check.
        for entry in fs::read_dir(dest).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if (root == src && entry.file_name() == "target") || keep.contains(&entry.file_name()) {
                continue;
            }
            let m = entry.metadata().map_err(|e| e.to_string())?;
            remove_cache(&entry.path(), &m)?;
        }
        Ok(())
    }
}

pub fn sync(root: &Path) -> Result<PathBuf> {
    sync_project(root, &Value::Null).map(|(p, _)| p)
}

pub fn sync_project(root: &Path, meta: &Value) -> Result<(PathBuf, Inputs)> {
    let dir = root.join("target/borrowmap");
    let scratch = dir.join("scratch");
    scratch::prepare(root)?;
    private_dir(&scratch.join("target"))?;
    let mut mirror = Mirror::new(root, meta);
    mirror.mirror(root, root, &scratch)?;
    Ok((scratch, mirror.inputs))
}

/// Independent Cargo tree for small, path-only reverse-consumer checks.
/// The ordinary mirror remains the fallback if this is too large.
pub fn consumer_copy(scratch: &Path, meta: &Value) -> Result<PathBuf> {
    let dir = scratch.join("target/workspace-trials");
    private_dir(&dir)?;
    private_dir(&dir.join("target"))?;
    let mut mirror = Mirror::new(scratch, meta);
    mirror.remaining = 8 * 1024 * 1024;
    mirror.mirror(scratch, scratch, &dir)?;
    Ok(dir)
}

/// Revalidate the exact source and resolution inputs copied into the trial.
/// Check ancestors without following a new directory alias. A previously
/// absent lockfile/config appearing after the check is also a change.
pub fn verify_inputs(root: &Path, inputs: &Inputs) -> Result<()> {
    for (name, expected) in inputs {
        let path = Path::new(name);
        let mut at = root.to_path_buf();
        let mut current = None;
        for c in path.components() {
            let Component::Normal(part) = c else {
                return Err("Invalid workspace input".into());
            };
            at.push(part);
            let Some(m) = info(&at)? else { break };
            if !direct(&m) || (!m.is_dir() && !m.is_file()) {
                return Err(format!("Stale analysis. Unsafe workspace input {name:?}."));
            }
            if m.is_file() {
                if at != root.join(path) || m.len() > 512 * 1024 * 1024 {
                    return Err(format!("Stale analysis. {name:?} changed."));
                }
                current = Some(hash(&fs::read(&at).map_err(|e| e.to_string())?));
            }
        }
        if current != *expected {
            return Err(format!(
                "Stale analysis. {name:?} changed. Run cargo borrowmap again."
            ));
        }
    }
    Ok(())
}
