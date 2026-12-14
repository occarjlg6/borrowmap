//! All compiler trials run under target/borrowmap/scratch. Holding lock()
//! serializes the whole sequence, including publishing or applying a report.
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

type Result<T> = std::result::Result<T, String>;

fn direct(meta: &Metadata) -> bool {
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

fn ordinary(meta: &Metadata) -> bool {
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
        } else if !ordinary(&m) || m.len() > 2 * 1024 * 1024 {
            return None;
        }
    }
    #[cfg(unix)]
    if root.join(file).as_os_str() != dst.as_os_str() {
        return None;
    }
    Some(dst)
}

pub fn source(root: &Path, file: &str) -> Option<String> {
    fs::read_to_string(rust_path(root, file)?).ok()
}

pub fn private_dir(path: &Path) -> Result<()> {
    let mut make = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        make.mode(0o700);
    }
    match make.create(path) {
        Ok(()) => Ok(()),
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && info(path)?.as_ref().is_some_and(directory) =>
        {
            Ok(())
        }
        Err(e) => Err(format!("Expected directory {} ({e})", path.display())),
    }
}

pub fn lock(root: &Path) -> Result<File> {
    if !info(root)?.as_ref().is_some_and(directory) {
        return Err("Workspace root must be a real directory".into());
    }
    let target = root.join("target");
    let out = target.join("borrowmap");
    private_dir(&target)?;
    private_dir(&out)?;
    let path = out.join("workspace.lock");
    if info(&path)?.is_some_and(|m| !ordinary(&m)) {
        return Err("Invalid workspace lock file".into());
    }
    let file = File::options()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(&path)
        .map_err(|e| format!("Cannot open {} ({e})", path.display()))?;
    file.try_lock()
        .map_err(|e| format!("Another BorrowMap command may be running in this workspace ({e})"))?;
    Ok(file)
}

pub(crate) fn read_private(path: &Path, limit: u64) -> Result<Vec<u8>> {
    if !info(path)?.is_some_and(|m| ordinary(&m) && m.len() <= limit) {
        return Err("No usable analysis. Run cargo borrowmap again.".into());
    }
    fs::read(path).map_err(|e| e.to_string())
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
        .ok_or_else(|| format!("Expected an unaliased Rust source inside the workspace: {file:?}"))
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

fn mirror(src: &Path, dest: &Path, remaining: &mut u64, top: bool) -> Result<()> {
    let mut keep = BTreeSet::new();
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == "target" || name == ".git" {
            continue;
        }
        let from = entry.path();
        let to = dest.join(&name);
        keep.insert(name);
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        if !direct(&meta) || !(meta.is_dir() || meta.is_file()) {
            return Err(format!(
                "Cannot mirror link or special file {}",
                from.display()
            ));
        }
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
            mirror(&from, &to, remaining, false)?;
        } else {
            *remaining = remaining
                .checked_sub(meta.len())
                .ok_or("Scratch copy exceeds 512 MiB.")?;
            let bytes =
                fs::read(&from).map_err(|e| format!("Cannot read {} ({e})", from.display()))?;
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
        if (top && entry.file_name() == "target") || keep.contains(&entry.file_name()) {
            continue;
        }
        let m = entry.metadata().map_err(|e| e.to_string())?;
        remove_cache(&entry.path(), &m)?;
    }
    Ok(())
}

pub fn sync(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target/borrowmap");
    let scratch = dir.join("scratch");
    private_dir(&scratch)?;
    private_dir(&scratch.join("target"))?;
    mirror(root, &scratch, &mut (512 * 1024 * 1024), true)?;
    Ok(scratch)
}
