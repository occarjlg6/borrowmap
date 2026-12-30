//! Stage recovery metadata before touching sources. Every file gets a
//! same-directory rename. A failed operation rolls back only entries that
//! still have the bytes we wrote, never a concurrent editor's changes.
use super::*;

pub(super) struct Update {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
    staged: Option<workspace::Pending>,
}

fn current(path: &Path) -> Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m)
            if workspace::ordinary(&m)
                && !m.permissions().readonly()
                && m.len() <= 128 * 1024 * 1024 =>
        {
            fs::read(path).map(Some).map_err(|e| e.to_string())
        }
        _ => Err(format!(
            "Refusing an aliased, oversized or read-only file at {}",
            path.display()
        )),
    }
}

impl Update {
    pub fn new(path: PathBuf, after: Option<Vec<u8>>) -> Result<Self> {
        let before = current(&path)?;
        let staged = after
            .as_ref()
            .map(|bytes| workspace::Pending::stage(&path, bytes, None, true))
            .transpose()?;
        Ok(Self {
            path,
            before,
            after,
            staged,
        })
    }
    fn commit(&mut self) -> Result<()> {
        if current(&self.path)? != self.before {
            return Err(format!(
                "State changed during the operation at {}",
                self.path.display()
            ));
        }
        if let Some(stage) = self.staged.take() {
            stage.commit(&self.path)?;
        } else if self.before.is_some() {
            fs::remove_file(&self.path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn rollback(self) -> Result<()> {
        if current(&self.path)? != self.after {
            return Err(format!("State changed at {}", self.path.display()));
        }
        if let Some(bytes) = self.before {
            workspace::write_private(&self.path, &bytes)?;
        } else if self.after.is_some() {
            fs::remove_file(&self.path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Keep each previous undo slot intact until the new sources have landed.
/// If storing the recovery record fails, restore the original sources too.
pub(super) fn install(
    root: &Path,
    sources: Vec<Change<'_>>,
    mut updates: Vec<Update>,
) -> Result<()> {
    if let Some((path, bytes)) = workspace::scratch::purge::record(
        root,
        updates
            .iter()
            .map(|u| (u.path.as_path(), u.after.as_deref())),
    )? {
        updates.push(Update::new(path, Some(bytes))?);
    }
    let mut done = Vec::new();
    let mut installed = Vec::new();
    let result = (|| -> Result<()> {
        for Change {
            file,
            original,
            updated,
            staged,
        } in sources
        {
            let path = unchanged(root, file, &original)?;
            staged.commit(&path)?;
            done.push((file, original, updated));
        }
        for mut update in updates {
            update.commit()?;
            installed.push(update);
        }
        Ok(())
    })();
    result.map_err(|mut msg| {
        for update in installed.into_iter().rev() {
            if let Err(e) = update.rollback() {
                msg.push_str(&format!(" Could not restore BorrowMap state. {e}"));
            }
        }
        for (file, before, after) in done.into_iter().rev() {
            if let Err(e) =
                unchanged(root, file, &after).and_then(|_| workspace::replace(root, file, &before))
            {
                msg.push_str(&format!(" Could not roll back {file:?}. {e}"));
            }
        }
        msg
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_change_after_staging_restores_sources_and_prior_record() {
        let root = std::env::temp_dir().join(format!(
            "borrowmap-install-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let file = root.join("lib.rs");
        let record = root.join("undo.json");
        let digest = root.join("stamp");
        for path in [&file, &record, &digest] {
            fs::write(path, "old").unwrap();
        }
        let change = Change {
            file: "lib.rs",
            original: "old".into(),
            updated: "new".into(),
            staged: workspace::Pending::stage(&file, b"new", None, true).unwrap(),
        };
        let updates = [&record, &digest]
            .into_iter()
            .map(|p| Update::new(p.clone(), Some(b"new".to_vec())).unwrap())
            .collect();
        fs::write(&digest, "another writer").unwrap();
        assert!(install(&root, vec![change], updates).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "old");
        assert_eq!(fs::read_to_string(&record).unwrap(), "old");
        assert_eq!(fs::read_to_string(&digest).unwrap(), "another writer");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
        fs::remove_dir_all(&root).unwrap();
    }
}
