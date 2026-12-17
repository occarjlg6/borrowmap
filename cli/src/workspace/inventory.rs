//! Detect additions, removals and saves without executing a workspace command.
//! This supplements the content digests of all mirrored Cargo inputs. Metadata
//! alone never grants permission to write a source file.
use super::{cache_name, cargo_input, direct, fs, hash, Path, Result};
use std::collections::BTreeMap;
use std::time::UNIX_EPOCH;

#[derive(PartialEq, Eq)]
pub struct Inventory {
    pub names: String,
    pub stamps: String,
}

/// Poll only ordinary Rust files, manifests, Cargo configuration and lockfiles.
/// Handle atomic-save renames without following aliases outside the project.
/// The per-scan cost and shutdown latency are bounded even for monorepos.
pub fn inventory(root: &Path, cancelled: impl Fn() -> bool) -> Result<Inventory> {
    scan(root, cancelled, None)
}

pub(crate) fn scope_inputs(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    scan(root, || false, Some(&mut hashes))?;
    Ok(hashes)
}

// A build script can be at another path than build.rs. Never follow a
// manifest-selected link or traverse outside the package for a preference.
fn build_input(manifest: &Path, bytes: &[u8]) -> Result<Option<std::path::PathBuf>> {
    let invalid = || "Cannot verify the build script for this manifest.".to_string();
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let doc = toml_edit::Document::parse(text).map_err(|_| invalid())?;
    let Some(path) = doc
        .get("package")
        .or_else(|| doc.get("project"))
        .and_then(|item| item.get("build"))
        .and_then(|item| item.as_str())
    else {
        return Ok(None);
    };
    let mut file = manifest.parent().ok_or_else(invalid)?.to_path_buf();
    for component in Path::new(path).components() {
        match component {
            std::path::Component::CurDir => continue,
            std::path::Component::Normal(part) => file.push(part),
            _ => return Err(invalid()),
        }
        if !fs::symlink_metadata(&file).is_ok_and(|m| direct(&m)) {
            return Err(invalid());
        }
    }
    Ok(Some(file))
}

fn scan(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut scope: Option<&mut BTreeMap<String, String>>,
) -> Result<Inventory> {
    let mut budget = 16 * 1024 * 1024;
    let mut todo = vec![root.to_owned()];
    let mut entries = 0;
    let mut files = BTreeMap::new();
    while let Some(path) = todo.pop() {
        if cancelled() {
            return Err("Inventory cancelled.".into());
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !direct(&meta) || !meta.is_dir() {
            return Err("Workspace directory changed during scan.".into());
        }
        for entry in fs::read_dir(&path).map_err(|e| e.to_string())? {
            entries += 1;
            if entries > 150_000 {
                return Err(
                    "Watch covers up to 150,000 directory entries. Use manual refresh.".into(),
                );
            }
            if entries % 128 == 0 && cancelled() {
                return Err("Inventory cancelled.".into());
            }
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            if name.eq_ignore_ascii_case("target") || name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let p = entry.path();
            let ty = entry.file_type().map_err(|e| e.to_string())?;
            if scope.is_some() && ty.is_symlink() && (cargo_input(&p) || name == ".cargo") {
                return Err("Cannot remember a linked Cargo input.".into());
            }
            if !ty.is_dir() && !cargo_input(&p) {
                continue;
            }
            let meta = match fs::symlink_metadata(&p) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.to_string()),
            };
            if !direct(&meta) {
                if scope.is_some() {
                    return Err("Cannot remember linked Cargo paths.".into());
                }
                continue;
            }
            if meta.is_dir() {
                if !cache_name(&p) {
                    todo.push(p);
                }
            } else if meta.is_file() && cargo_input(&p) {
                let name = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .ok_or("Non-UTF8 Rust input path")?;
                if let Some(inputs) = scope.as_deref_mut() {
                    if p.extension().is_none_or(|ext| ext != "rs") || p.ends_with("build.rs") {
                        let bytes = super::read_private(&p, budget.min(4 * 1024 * 1024))?;
                        budget -= bytes.len() as u64;
                        if p.ends_with("Cargo.toml") {
                            if let Some(script) = build_input(&p, &bytes)? {
                                let key = script
                                    .strip_prefix(root)
                                    .ok()
                                    .and_then(|s| s.to_str())
                                    .ok_or("Cannot identify the build script.")?;
                                let data =
                                    super::read_private(&script, budget.min(4 * 1024 * 1024))?;
                                budget -= data.len() as u64;
                                inputs.insert(key.to_string(), hash(&data));
                            }
                        }
                        inputs.insert(name.to_owned(), hash(&bytes));
                    }
                }
                let stamp = meta
                    .modified()
                    .map_err(|e| e.to_string())?
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                files.insert(name.to_owned(), (meta.len(), stamp));
            }
        }
    }
    let mut names = Vec::new();
    let mut stamps = Vec::new();
    for (name, (len, stamp)) in files {
        names.extend_from_slice(name.as_bytes());
        names.push(0);
        stamps.extend_from_slice(&len.to_le_bytes());
        stamps.extend_from_slice(&stamp.to_le_bytes());
    }
    Ok(Inventory {
        names: hash(&names),
        stamps: hash(&stamps),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_tracks_custom_build_scripts_without_following_links() {
        let root = std::env::temp_dir().join(format!("bm-custom-build-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nbuild='code/generate.rs'",
        )
        .unwrap();
        let file = root.join("code/generate.rs");
        fs::write(&file, "fn main() {}").unwrap();
        let base = scope_inputs(&root).unwrap();
        fs::write(root.join("lib.rs"), "fn edited() {}").unwrap();
        assert_eq!(base, scope_inputs(&root).unwrap());
        fs::write(&file, "fn main() { std::env::args(); }").unwrap();
        assert_ne!(base, scope_inputs(&root).unwrap());
        #[cfg(unix)]
        {
            fs::remove_file(&file).unwrap();
            std::os::unix::fs::symlink(root.join("lib.rs"), &file).unwrap();
            assert!(scope_inputs(&root).is_err());
        }
        fs::write(root.join("Cargo.toml"), "[package]\nbuild='../other.rs'").unwrap();
        assert!(scope_inputs(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inventories_ignore_managed_output_and_notice_new_modules() {
        let dir = std::env::temp_dir().join(format!("bm-inventory-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let scan = || inventory(&dir, || false).unwrap().names;
        let base = scan();
        for subdir in ["target", "node_modules", ".git", "out"] {
            fs::create_dir(dir.join(subdir)).unwrap();
            fs::write(dir.join(subdir).join("ignored.rs"), "").unwrap();
            assert_eq!(base, scan());
        }
        fs::write(dir.join("build.rs"), "fn main(){}").unwrap();
        assert_ne!(base, scan());
        assert!(inventory(&dir, || true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
