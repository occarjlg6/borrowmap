//! Only one operation may own a workspace at a time. A private channel per
//! worker cannot publish progress into its successor. Workers never draw.
use super::*;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub number: usize,
    pub patch: String,
}
impl Target {
    pub fn from(f: &Value) -> Option<Self> {
        if !matches!(actions::permission(f), "can-apply" | "read-first")
            || f["permission"] != actions::permission(f)
        {
            return None;
        }
        Some(Self {
            number: f["number"].as_u64()?.try_into().ok()?,
            patch: f["patch_id"].as_str()?.to_owned(),
        })
    }
}

pub(super) struct Prepared {
    pub view: Snapshot,
    pub index: Index,
    pub views: views::Views,
}
impl Prepared {
    pub fn new(view: Snapshot) -> Self {
        let index = Index::new(&view.report);
        let views = views::Views::read(&view.root);
        Self { view, index, views }
    }
}
pub(super) struct Preview {
    pub title: String,
    pub lines: Vec<String>,
    pub required: String,
    pub commit: Task,
}

pub(super) enum Task {
    Analyze(Box<Options>),
    Open(Option<String>),
    Storage {
        limit: u64,
        confirm: Option<storage::Permit>,
    },
    Apply {
        id: String,
        targets: Vec<Target>,
        hidden: usize,
        confirm: Option<String>,
    },
    Undo {
        confirm: Option<(String, String)>,
    },
    Export {
        id: String,
        redacted: bool,
        query: Option<String>,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Applied,
    Undone,
}

pub(super) enum Outcome {
    Loaded(Prepared),
    Storage(storage::Usage),
    Cleaned(String),
    Preview(Preview),
    Changed(Change),
    Exported(String),
    Invalidated(String),
}

impl Task {
    fn title(&self) -> &'static str {
        match self {
            Self::Analyze(o) if o.audit => "Audit",
            Self::Analyze(_) => "Check",
            Self::Open(_) => "Read saved evidence",
            Self::Storage { confirm: None, .. } => "Measure cache",
            Self::Storage { .. } => "Clean cache",
            Self::Apply { confirm: None, .. } => "Check edits",
            Self::Apply { .. } => "Apply",
            Self::Undo { confirm: None } => "Check recovery",
            Self::Undo { .. } => "Undo",
            Self::Export { .. } => "Export",
        }
    }

    fn perform(self, base: &Path, run: &runner::Run) -> Result<Outcome> {
        run.checkpoint()?;
        match self {
            Self::Analyze(mut o) => {
                o.run = run.clone();
                engine::analyze(base, *o)
                    .map(Prepared::new)
                    .map(Outcome::Loaded)
            }
            Self::Storage { limit, confirm } => {
                let action = confirm.map_or(storage::Action::Status, storage::Action::Confirm);
                let usage = storage::inspect(base, action, limit, run)?;
                if confirm.is_some() {
                    Ok(Outcome::Cleaned(usage.size()))
                } else {
                    Ok(Outcome::Storage(usage))
                }
            }
            Self::Open(id) => engine::saved(base, id.as_deref())
                .map(Prepared::new)
                .map(Outcome::Loaded),
            Self::Export {
                id,
                redacted,
                query,
            } => {
                let path = engine::export(base, Some(&id), redacted, query.as_deref())?;
                Ok(Outcome::Exported(path.display().to_string()))
            }
            Self::Apply {
                id,
                targets,
                hidden,
                confirm,
            } => {
                let _guard = workspace::lock(base)?;
                let numbers: Vec<_> = targets.iter().map(|t| t.number).collect();
                let failure = |error| {
                    if run.cancelled() || engine::still_current(base, &id) {
                        Err(error)
                    } else {
                        Ok(Outcome::Invalidated(error))
                    }
                };
                let plan = match apply::load(base, &numbers, Some(&id)) {
                    Ok(p) => p,
                    Err(e) => return failure(e),
                };
                if !plan
                    .choices()
                    .filter_map(Target::from)
                    .eq(targets.iter().cloned())
                {
                    return Err("The patches no longer match the preview. Recheck with r.".into());
                }
                let previous = apply::recovery_id(base)?;
                if let Some(expected) = confirm {
                    if expected != previous {
                        return Err("The undo slot changed. Review the selection again.".into());
                    }
                    if let Err(error) = engine::commit(base, &plan, run) {
                        return failure(error);
                    }
                    return Ok(Outcome::Changed(Change::Applied));
                }
                let files = plan
                    .edits()
                    .filter_map(|e| e["file"].as_str())
                    .collect::<BTreeSet<_>>();
                let ids = numbers
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                // A long project path or file list must not push the
                // consequences of confirming below the fold.
                let mut lines = vec![];
                if plan.needs_recheck() {
                    if plan.report["invocation"]["tests"] == true {
                        lines.push("! Tests can change data and contact services.".into());
                    }
                    lines.push("! Cargo can run build scripts and procedural macros.".into());
                }
                if !previous.is_empty() {
                    lines.push(
                        "! One undo step is kept. u will take back this edit, and no longer the one before it."
                            .into(),
                    );
                }
                if hidden > 0 {
                    let subject = if hidden == 1 {
                        "marked edit is"
                    } else {
                        "marked edits are"
                    };
                    lines.push(format!(
                        "! {hidden} {subject} hidden by the current filter. All are shown below."
                    ));
                }
                if plan.report["git"]["dirty"] == true {
                    lines.push("! This project had uncommitted changes when analyzed.".into());
                }
                lines.extend([
                    detail::kv("Files", &files.into_iter().collect::<Vec<_>>().join(", ")),
                    detail::kv("Workspace", &base.display().to_string()),
                    detail::kv("Undo", "u takes it back · one step is kept"),
                ]);
                // One fix was already checked exactly as shown. Several at
                // once are a new combination.
                if plan.needs_recheck() {
                    lines.push(detail::kv(
                        "First",
                        if plan.report["invocation"]["tests"] == true {
                            "Checked together and tested. Nothing is written unless that passes."
                        } else {
                            "Checked together. Nothing is written unless that passes."
                        },
                    ));
                }
                let review = plan.choices().any(|f| f["permission"] == "read-first");
                for f in plan.choices() {
                    lines.push(String::new());
                    lines.push(format!(
                        "› #{}  {}  ·  {}",
                        handle(f),
                        string(&f["title"]),
                        actions::label(f)
                    ));
                    let checked = [
                        detail::compile_chip(f).1,
                        detail::test_chip(&plan.report, f).1,
                        string(&f["scope"]).to_owned(),
                    ];
                    lines.push(detail::dim(
                        &checked
                            .iter()
                            .filter(|s| !s.is_empty())
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .join("  ·  "),
                    ));
                    let rest = f["remaining"].as_u64().unwrap_or(0);
                    // A selection is checked and tested again as a whole,
                    // so what one of its parts leaves behind says nothing.
                    let waits = detail::waits(f) && !plan.needs_recheck();
                    if rest > 0 && !plan.needs_recheck() {
                        // An estimate when some of them were only counted
                        // before the edit. The detail view names the basis.
                        let about = match string(&f["remaining_basis"]) {
                            "" | "observed" => "",
                            _ => "About ",
                        };
                        lines.push(format!(
                            "! {about}{rest} other error{} left after this {}{}",
                            if rest == 1 { " is" } else { "s are" },
                            detail::noun(&plan.report),
                            if waits {
                                ", so your tests cannot run yet."
                            } else {
                                "."
                            }
                        ));
                    }
                    if !f["tests"].is_object() && !detail::waits(f) {
                        lines.push(format!(
                            "! {}",
                            detail::test_sentence(&plan.report, f, false).1
                        ));
                    }
                    for risk in std::iter::once(&f["summary_warning"]).chain(list(&f["risks"])) {
                        if let Some(message) = risk.as_str() {
                            let note = format!("! {message}");
                            if lines.last() != Some(&note) {
                                lines.push(note);
                            }
                        }
                    }
                    lines.push(String::new());
                    // Shown as written. Layout marks in a patch stay visible.
                    lines.extend(string(&f["patch"]).lines().map(clean));
                }
                // Typing the number is for an edit that needs a second look:
                // a trade-off to read, several at once, or one out of sight.
                // Fixing the next error after the last one is the ordinary
                // path. It says what happens to undo, and a plain y confirms.
                let required = if review || targets.len() > 1 || hidden > 0 {
                    ids.clone()
                } else {
                    String::new()
                };
                Ok(Outcome::Preview(Preview {
                    title: format!("Apply {} {ids}", detail::noun(&plan.report)),
                    lines,
                    required,
                    commit: Self::Apply {
                        id,
                        targets,
                        hidden,
                        confirm: Some(previous),
                    },
                }))
            }
            Self::Undo { confirm } => {
                let _guard = workspace::lock(base)?;
                let token = confirm.as_ref().map(|(id, _)| id.as_str());
                let preview = apply::undo(base, token, apply::Undo::Preview)?;
                let digest = apply::hash(preview.patch.as_bytes());
                if let Some((id, expected)) = confirm {
                    if digest != expected {
                        return Err(
                            "Files changed since the undo preview. Preview again with u.".into(),
                        );
                    }
                    run.checkpoint()?;
                    apply::undo(base, Some(&id), apply::Undo::Restore)?;
                    return Ok(Outcome::Changed(Change::Undone));
                }
                let mut lines = vec![
                    "This takes the last applied fix back out of your files. Only that one step can be undone.".to_owned(),
                ];
                if preview.preserved {
                    lines.push("Edits outside the affected lines will be preserved.".into());
                }
                lines.push(String::new());
                lines.push(detail::kv("Report", &preview.report_id));
                lines.push(detail::kv("Fixes", &preview.numbers.to_string()));
                lines.push(detail::kv("Files", &preview.files.join(", ")));
                lines.push(String::new());
                lines.extend(preview.patch.lines().map(clean));
                Ok(Outcome::Preview(Preview {
                    title: "Undo last apply".into(),
                    lines,
                    required: String::new(),
                    commit: Self::Undo {
                        confirm: Some((preview.report_id, digest)),
                    },
                }))
            }
        }
    }
}

pub(super) struct Worker {
    pub name: &'static str,
    pub events: Receiver<runner::Event>,
    pub run: runner::Run,
    pub checking: bool,
    pub analysis: Option<Box<Options>>,
    thread: Option<JoinHandle<Result<Outcome>>>,
}
impl Worker {
    pub fn start(base: PathBuf, task: Task) -> Result<Self> {
        let (tx, events) = mpsc::sync_channel(48);
        let run = runner::Run::new(Some(tx));
        let name = task.title();
        let checking = matches!(task, Task::Analyze(_) | Task::Open(_));
        let analysis = if let Task::Analyze(o) = &task {
            Some(o.clone())
        } else {
            None
        };
        let token = run.clone();
        let thread = thread::Builder::new()
            .name("borrowmap-worker".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || task.perform(&base, &token))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            name,
            events,
            run,
            thread: Some(thread),
            checking,
            analysis,
        })
    }
    /// A run that never reports back, so that a test can draw its progress
    /// and send it events without starting Cargo.
    #[cfg(test)]
    pub fn idle(task: Task) -> Self {
        let (tx, events) = mpsc::sync_channel(48);
        Self {
            name: task.title(),
            events,
            run: runner::Run::new(Some(tx)),
            checking: matches!(task, Task::Analyze(_) | Task::Open(_)),
            analysis: match task {
                Task::Analyze(o) => Some(o),
                _ => None,
            },
            thread: None,
        }
    }
    /// A run that reports back at once with the given result.
    #[cfg(test)]
    pub fn ends(task: Task, out: Result<Outcome>) -> Self {
        let mut me = Self::idle(task);
        me.thread = Some(std::thread::spawn(move || out));
        me
    }
    pub fn poll(&mut self) -> Option<Result<Outcome>> {
        if !self.thread.as_ref()?.is_finished() {
            return None;
        }
        Some(self.thread.take()?.join().unwrap_or_else(|_| {
            Err("The worker stopped unexpectedly. Check the workspace before retrying.".into())
        }))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.run.cancel();
            let _ = thread.join();
        }
    }
}
