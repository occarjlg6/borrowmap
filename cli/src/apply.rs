//! Applying an edit is a separate, explicit action. Authenticate the latest
//! report against a receipt kept outside the project, then check every file
//! before writing. Neither the report nor its receipt contains whole files.
#[doc(hidden)]
pub mod consent;
mod recovery;
mod transaction;
use crate::{list, workspace};
pub use recovery::{undo, Undo, UndoResult};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use transaction::Update;

type Result<T> = std::result::Result<T, String>;

// SHA-256 per FIPS 180-4, sections 4.2.2, 5 and 6.2. Unkeyed file integrity
// only. The CLI intentionally adds no platform-specific hash utility or crate.
pub fn hash(bytes: &[u8]) -> String {
    #[rustfmt::skip]
    const K: [u32;64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let (blocks, tail) = bytes.as_chunks::<64>();
    let mut end = [0; 128];
    let last = if tail.len() < 56 { 64 } else { 128 };
    end[..tail.len()].copy_from_slice(tail);
    end[tail.len()] = 0x80;
    end[last - 8..last].copy_from_slice(&((bytes.len() as u64).wrapping_mul(8)).to_be_bytes());
    let (padding, _) = end[..last].as_chunks::<64>();
    for block in blocks.iter().chain(padding) {
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let x = w[i - 15];
            let y = w[i - 2];
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let ch = (e & f) ^ (!e & g);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let t2 = s0.wrapping_add(maj);
            [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (word, part) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *word = word.wrapping_add(part);
        }
    }
    use std::fmt::Write as _;
    let mut digest = String::with_capacity(64);
    for part in state {
        write!(digest, "{part:08x}").unwrap();
    }
    digest
}

/// This receipt detects replaced JSON, including replacement of the edits
/// and their file hashes together. It cannot protect against code already
/// executing with the developer's permissions.
fn receipt(root: &Path) -> Result<PathBuf> {
    receipt_path(root, true)
}

pub(crate) fn receipt_path(root: &Path, create: bool) -> Result<PathBuf> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let dir = state_path(&root, create)?;
    Ok(dir.join(hash(root.as_os_str().as_encoded_bytes())))
}

/// Writable user state, deliberately outside the workspace. Also used
/// for an explicitly requested copy of the bundled browser guide.
pub fn state_directory(root: &Path) -> Result<PathBuf> {
    let canonical = root.canonicalize().map_err(|e| e.to_string())?;
    state_path(&canonical, true)
}

fn state_path(root: &Path, create: bool) -> Result<PathBuf> {
    let dir = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            if cfg!(windows) {
                env::var_os("LOCALAPPDATA").map(PathBuf::from)
            } else {
                env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state"))
            }
        })
        .filter(|p| p.is_absolute())
        .ok_or("No state directory for the analysis receipt")?;
    if dir
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("Use a state directory without parent traversal.".into());
    }
    // On macOS `/var/…` may resolve through `/private/var/…`. Windows
    // canonical paths can also use a different prefix from the environment.
    // Resolve the nearest existing parent before creating even an empty
    // directory in the project. Recheck after creation below.
    let mut parent = dir.as_path();
    let existing = loop {
        match parent.canonicalize() {
            Ok(path) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && parent.file_name().is_some() => {
                parent = parent.parent().ok_or("No usable state directory")?;
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    if existing.starts_with(root) {
        return Err("Use a state directory outside the workspace".into());
    }
    if create {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    let dir = dir
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join("borrowmap");
    if dir.starts_with(root) {
        return Err("Use a state directory outside the workspace".into());
    }
    if create {
        workspace::private_dir(&dir)?;
    } else if !dir
        .symlink_metadata()
        .is_ok_and(|m| workspace::direct(&m) && m.is_dir())
    {
        return Err("No usable analysis. Run cargo borrowmap again.".into());
    }
    Ok(dir)
}

/// Bind an interactive apply preview to the undo slot it would replace.
pub fn recovery_id(root: &Path) -> Result<String> {
    let file = root.join("target/borrowmap/last-apply.json");
    match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.to_string()),
        Ok(_) => workspace::read_private(&file, 64 * 1024 * 1024).map(|data| hash(&data)),
    }
}

/// Whether one undo step is recorded. Looks at the file's presence only, so
/// the terminal can offer undo without reading or trusting its content.
pub fn has_recovery(root: &Path) -> bool {
    ["target", "target/borrowmap"].iter().all(|dir| {
        root.join(dir)
            .symlink_metadata()
            .is_ok_and(|m| workspace::direct(&m) && m.is_dir())
    }) && root
        .join("target/borrowmap/last-apply.json")
        .symlink_metadata()
        .is_ok_and(|m| workspace::ordinary(&m))
}

/// Filter preferences have their own bounded, per-workspace file.
/// They are never used as an action, a path or a Cargo argument.
pub fn read_views(root: &Path) -> Result<Value> {
    let bytes = workspace::read_private(
        &receipt_path(root, false)?.with_extension("views"),
        256 * 1024,
    )?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
pub fn save_views(root: &Path, views: &Value) -> Result<()> {
    let path = receipt(root)?.with_extension("views");
    let bytes = serde_json::to_vec(views).map_err(|e| e.to_string())?;
    if bytes.len() > 256 * 1024 {
        return Err("Too many saved views.".into());
    }
    workspace::write_private(&path, &bytes)
}

pub fn invalidate(root: &Path) -> Result<()> {
    match fs::remove_file(receipt(root)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

// The v4.2 receipt also binds the new test verification and consumed
// state contract. Older executables must not replay a consumed report or
// give an old suggestion approval under the new verification policy.
fn stamp(bytes: &[u8]) -> String {
    format!("v4.2:{}", hash(bytes))
}

pub fn seal(root: &Path, bytes: &[u8]) -> Result<()> {
    workspace::write_private(&receipt(root)?, stamp(bytes).as_bytes())
}

// A newly generated report and an applied snapshot share the same commit
// boundary. Preparing any file may fail, including the out-of-tree receipt.
fn stage_report(
    root: &Path,
    report: &Value,
    state: Option<PathBuf>,
    html: bool,
) -> Result<Vec<Update>> {
    let dir = root.join("target/borrowmap");
    let bytes = serde_json::to_vec(report).map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("The report exceeds 64 MiB. Select fewer packages or targets.".into());
    }
    let digest = stamp(&bytes);
    let mut updates = vec![
        Update::new(dir.join("latest.json"), Some(bytes))?,
        Update::new(
            dir.join("index.html"),
            html.then(|| crate::html::render(report).into_bytes()),
        )?,
    ];
    for file in ["filtered.html", "redacted.html"] {
        updates.push(Update::new(dir.join(file), None)?);
    }
    if let Some(path) = state {
        updates.push(Update::new(path, Some(digest.into_bytes()))?);
    }
    Ok(updates)
}

/// Save an analysis after its final cancellation check. Without an external
/// state directory the evidence is still useful, but cannot authorize writes.
pub fn publish(
    root: &Path,
    report: &mut Value,
    html: bool,
    checkpoint: impl FnOnce() -> Result<()>,
) -> Result<Option<String>> {
    let state = receipt(root);
    if state.is_err() {
        report["application"] = serde_json::json!({"state":"unavailable","numbers":[]});
    }
    let updates = stage_report(root, report, state.as_ref().ok().cloned(), html)?;
    checkpoint()?;
    transaction::install(root, vec![], updates)?;
    Ok(state.err())
}

/// Commit a browser export and its cleanup receipt together.
pub fn write_export(root: &Path, name: &str, html: String) -> Result<PathBuf> {
    if !matches!(name, "index.html" | "redacted.html" | "filtered.html") {
        return Err("Invalid export name".into());
    }
    let path = root.join("target/borrowmap").join(name);
    let update = Update::new(path.clone(), Some(html.into_bytes()))?;
    transaction::install(root, vec![], vec![update])?;
    Ok(path)
}

fn verified_report(root: &Path) -> Result<Value> {
    let path = root.join("target/borrowmap/latest.json");
    let bytes = workspace::read_private(&path, 64 * 1024 * 1024)?;
    let expected = stamp(&bytes);
    let stored = workspace::read_private(&receipt_path(root, false)?, expected.len() as u64)?;
    if stored != expected.as_bytes() {
        return Err(
            "Report changed or came from a different BorrowMap version. Run cargo borrowmap again."
                .into(),
        );
    }
    let report: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if report["schema"] != 4 || report["version"] != 4 || !report["inputs"].is_object() {
        return Err("Incompatible analysis. Run cargo borrowmap again.".into());
    }
    Ok(report)
}

/// Resolve an authenticated report without running Cargo. Stop at the
/// nearest report so a stale child cannot redirect an action to a parent.
pub fn locate(start: &Path) -> Result<PathBuf> {
    start
        .ancestors()
        .find(|p| {
            p.join("Cargo.toml").is_file()
                && (p
                    .join("target/borrowmap/latest.json")
                    .symlink_metadata()
                    .is_ok()
                    || p.join("target/borrowmap/last-apply.json")
                        .symlink_metadata()
                        .is_ok())
        })
        .map(Path::to_owned)
        .ok_or_else(|| format!("No usable analysis in {} or its parents. Run cargo borrowmap in the project or use --manifest-path path/to/Cargo.toml.",start.display()))
}

pub struct Plan {
    pub report: Value,
    indices: Vec<(usize, usize)>,
    pub targets: BTreeSet<usize>,
}
impl Plan {
    pub fn needs_recheck(&self) -> bool {
        self.indices.len() > 1 || self.choices().any(|f| f["batch"].as_u64().unwrap_or(1) > 1)
    }
    pub fn choices(&self) -> impl Iterator<Item = &Value> {
        self.indices
            .iter()
            .map(|(i, k)| &self.report["cases"][*i]["fixes"][*k])
    }
    pub fn edits(&self) -> impl Iterator<Item = &Value> {
        self.choices().flat_map(|f| list(&f["edits"]))
    }
    fn files(&self) -> Result<BTreeMap<&str, Vec<&Value>>> {
        let mut files = BTreeMap::new();
        for edit in self.edits() {
            let file = edit["file"].as_str().ok_or("Missing filename")?;
            files.entry(file).or_insert_with(Vec::new).push(edit);
        }
        Ok(files)
    }
    fn validate(&self, root: &Path) -> Result<()> {
        let inputs: workspace::Inputs =
            serde_json::from_value(self.report["inputs"].clone()).map_err(|e| e.to_string())?;
        if !matches!(inputs.get("Cargo.toml"), Some(Some(_))) || !inputs.contains_key("Cargo.lock")
        {
            return Err("Missing workspace inputs. Run cargo borrowmap again.".into());
        }
        verify_inputs_and_names(root, &self.report, &inputs)?;
        for (file, edits) in self.files()? {
            if !matches!(inputs.get(file), Some(Some(_))) {
                return Err(format!(
                    "Missing input {file:?}. Run cargo borrowmap again."
                ));
            }
            let (_, after, perms) = validate_file(root, file, edits)?;
            if after.len() > 2 * 1024 * 1024 {
                return Err(format!(
                    "The change would exceed the 2 MiB limit in {file:?}."
                ));
            }
            if perms.readonly() {
                return Err(format!("Read-only file: {file:?}"));
            }
        }
        Ok(())
    }
}

struct Change<'a> {
    file: &'a str,
    original: String,
    updated: String,
    staged: workspace::Pending,
}

fn validate_file(
    root: &Path,
    file: &str,
    mut edits: Vec<&Value>,
) -> Result<(String, String, fs::Permissions)> {
    let path = workspace::destination(root, file)?;
    let perms = path.metadata().map_err(|e| e.to_string())?.permissions();
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let digest = hash(original.as_bytes());
    let mut updated = original.clone();
    edits.sort_by_key(|e| std::cmp::Reverse(e["start"].as_u64()));
    let mut previous = None;
    for edit in edits {
        if edit["hash"] != digest {
            return Err(format!(
                "Stale analysis. {file:?} changed. Run cargo borrowmap again."
            ));
        }
        let offset = |k: &str| {
            edit[k]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("Invalid byte offset")
        };
        let (start, end) = (offset("start")?, offset("end")?);
        if previous.is_some_and(|p| start == p || end > p)
            || original.get(start..end)
                != Some(edit["before"].as_str().ok_or("Missing source text")?)
        {
            return Err(format!("Invalid or overlapping edits in {file:?}"));
        }
        updated.replace_range(
            start..end,
            edit["replacement"].as_str().ok_or("Missing edit")?,
        );
        previous = Some(start);
    }
    if original == updated {
        return Err(format!("Empty change in {file:?}"));
    }
    Ok((original, updated, perms))
}
fn prepare<'a>(root: &Path, file: &'a str, edits: Vec<&Value>) -> Result<Change<'a>> {
    let path = workspace::destination(root, file)?;
    let (original, updated, perms) = validate_file(root, file, edits)?;
    if perms.readonly() {
        return Err(format!("Read-only file: {file:?}"));
    }
    let staged = workspace::Pending::stage(&path, updated.as_bytes(), Some(perms), true)?;
    Ok(Change {
        file,
        original,
        updated,
        staged,
    })
}

fn unchanged(root: &Path, file: &str, expected: &str) -> Result<PathBuf> {
    let path = workspace::destination(root, file)?;
    if workspace::source(root, file).as_deref() != Some(expected) {
        return Err(format!(
            "Concurrent change to {file:?}. Rerun cargo borrowmap."
        ));
    }
    Ok(path)
}

/// Every consumer checks the same input digests and optional file inventory.
pub fn verify_snapshot(root: &Path, report: &Value) -> Result<()> {
    let inputs: workspace::Inputs =
        serde_json::from_value(report["inputs"].clone()).map_err(|e| e.to_string())?;
    verify_inputs_and_names(root, report, &inputs)
}

fn verify_inputs_and_names(root: &Path, report: &Value, inputs: &workspace::Inputs) -> Result<()> {
    workspace::verify_inputs(root, inputs)?;
    if let Some(names) = report["input_names"].as_str() {
        let current = workspace::inventory(root, || false)?;
        if current.names != names
            || report["input_stamps"]
                .as_str()
                .is_some_and(|s| s != current.stamps)
        {
            return Err(
                "Stale analysis. Workspace inputs changed. Run cargo borrowmap again.".into(),
            );
        }
    }
    Ok(())
}

pub fn snapshot(root: &Path, token: Option<&str>) -> Result<Value> {
    let report = verified_report(root)?;
    let recorded = report["workspace"]
        .as_str()
        .ok_or("Report missing workspace")?;
    if Path::new(recorded).canonicalize().ok()
        != Some(root.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Report belongs to another workspace".into());
    }
    if token.is_some_and(|id| report["report_id"] != id) {
        return Err(
            "Report ID mismatch. Check for a typo or a newer report with cargo borrowmap show."
                .into(),
        );
    }
    Ok(report)
}

pub fn load(root: &Path, numbers: &[usize], token: Option<&str>) -> Result<Plan> {
    let report = snapshot(root, token)?;
    if report["matrix"].is_object() {
        return Err(
            "Configuration comparisons are review only. Run a single audit before applying.".into(),
        );
    }
    if report["application"].is_object() {
        return Err(
            "This report is read-only after an apply or undo. Run cargo borrowmap again.".into(),
        );
    }
    if numbers.is_empty() {
        return Err("Select at least one fix".into());
    }
    let mut plan = Plan {
        report,
        indices: vec![],
        targets: BTreeSet::new(),
    };
    let mut previous = std::collections::BTreeMap::new();
    for &n in numbers {
        let mut chosen: Option<&Value> = None;
        for (i, c) in list(&plan.report["cases"]).iter().enumerate() {
            for (k, fix) in list(&c["fixes"])
                .iter()
                .enumerate()
                .filter(|(_, f)| f["number"] == n)
            {
                if !matches!(crate::actions::permission(fix), "can-apply" | "read-first")
                    || fix["permission"] != crate::actions::permission(fix)
                {
                    return Err("Select a compiler-accepted fix by number.".into());
                }
                if let Some(first) = previous.insert(i, n) {
                    return Err(format!("Fixes {first} and {n} are alternatives for the same diagnostic. Select just one."));
                }
                plan.targets.insert(i);
                if let Some(existing) = chosen {
                    if !fix["patch_id"].is_string()
                        || existing["patch_id"] != fix["patch_id"]
                        || existing["edits"] != fix["edits"]
                    {
                        return Err("Conflicting fix numbers in the report.".into());
                    }
                } else {
                    plan.indices.push((i, k));
                    chosen = Some(fix);
                }
            }
        }
        if chosen.is_none() {
            return Err(format!("No fix numbered {n} in the latest report."));
        }
    }
    plan.validate(root)?;
    Ok(plan)
}

pub fn run(root: &Path, n: usize) -> Result<()> {
    let plan = load(root, &[n], None)?;
    commit(root, &plan)
}

pub fn commit(root: &Path, plan: &Plan) -> Result<()> {
    // Compiler checks may have taken time. Revalidate the authenticated
    // analysis and all inputs again immediately before staging.
    if verified_report(root)? != plan.report {
        return Err("Report changed while preparing this edit.".into());
    }
    plan.validate(root)?;
    let files = plan.files()?;
    // Stage and validate all files before replacing the first. Each rename
    // is atomic. If a later rename fails, revert only files still matching
    // what we wrote; never overwrite a later edit to roll back a batch.
    let pending = files
        .into_iter()
        .map(|(f, e)| prepare(root, f, e))
        .collect::<Result<Vec<_>>>()?;
    let updates = recovery::record(root, plan, &pending)?;
    transaction::install(root, pending, updates)
}
