//! User-local confirmation receipts. They suppress a specific prompt after
//! an explicit action. They do not contain a command or grant edit permission.
use super::{hash, receipt_path, workspace, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Check,
    Audit,
    Watch,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Check, Self::Audit, Self::Watch];
    pub fn label(self) -> &'static str {
        match self {
            Self::Check => "Switch to Check",
            Self::Audit => "Switch to Audit",
            Self::Watch => "Start Watch",
        }
    }

    fn file(self, root: &Path, create: bool) -> Result<PathBuf> {
        let path = receipt_path(root, create)?.with_extension(match self {
            Self::Check => "allow-check",
            Self::Audit => "allow-audit",
            Self::Watch => "allow-watch",
        });
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = path.parent().ok_or("Missing preferences directory")?;
            if dir
                .metadata()
                .map_err(|e| e.to_string())?
                .permissions()
                .mode()
                & 0o022
                != 0
            {
                return Err("Use a private state directory for confirmations.".into());
            }
        }
        Ok(path)
    }

    pub fn read(self, root: &Path) -> Option<String> {
        let path = self.file(root, false).ok()?;
        let meta = path.symlink_metadata().ok()?;
        if !workspace::ordinary(&meta) || workspace::scratch::identity(&path, &meta).ok()?.1 != 1 {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return None;
            }
        }
        let bytes = workspace::read_private(&path, 64).ok()?;
        (bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit))
            .then(|| String::from_utf8_lossy(&bytes).into_owned())
    }
    pub fn forget(self, root: &Path) -> Result<()> {
        let path = self.file(root, false)?;
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Ok(m)
                if workspace::ordinary(&m)
                    && workspace::scratch::identity(&path, &m)
                        .is_ok_and(|(_, links)| links == 1) =>
            {
                fs::remove_file(path).map_err(|e| e.to_string())
            }
            _ => Err("Refusing to remove an unsafe preference file.".into()),
        }
    }
    pub fn remember(self, root: &Path, scope: &str) -> Result<()> {
        if scope.len() != 64 || !scope.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("Invalid workspace scope.".into());
        }
        workspace::write_private(&self.file(root, true)?, scope.as_bytes())
    }

    /// A clone at the same path or a change to the actual build scope
    /// requires a new decision. Ordinary source edits do not.
    pub fn scope(self, root: &Path, execution: &[u8]) -> Result<String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let meta = root.symlink_metadata().map_err(|e| e.to_string())?;
        let (id, _) = workspace::scratch::identity(&root, &meta).map_err(|e| e.to_string())?;
        let birth = meta.created().ok();
        let inputs = workspace::scope_inputs(&root)?;
        if !inputs.contains_key("Cargo.toml") {
            return Err("No Cargo workspace to remember.".into());
        }
        let workspace = hash(root.as_os_str().as_encoded_bytes());
        let policy = serde_json::to_vec(&inputs).map_err(|e| e.to_string())?;
        Ok(hash(
            format!(
                "approval-v1 {self:?} {workspace} {id:?} {birth:?} {} {}",
                hash(execution),
                hash(&policy)
            )
            .as_bytes(),
        ))
    }
}
