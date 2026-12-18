use super::*;

// Two visible panes. Fixes is the Inspector's alternative selector,
// Source and Patch are scroll targets inside that same pane.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Pane {
    #[default]
    Findings,
    Fixes,
    Source,
    Patch,
}
impl Pane {
    pub const ALL: [Self; 4] = [Self::Findings, Self::Fixes, Self::Source, Self::Patch];
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sort {
    #[default]
    Report,
    Package,
    Path,
    Code,
    Category,
    Risk,
    Evidence,
}
impl Sort {
    pub const ALL: [Self; 7] = [
        Self::Report,
        Self::Package,
        Self::Path,
        Self::Code,
        Self::Category,
        Self::Risk,
        Self::Evidence,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Package => "package",
            Self::Path => "path",
            Self::Code => "code",
            Self::Category => "category",
            Self::Risk => "risk",
            Self::Evidence => "tests",
        }
    }
    fn key<'r>(self, report: &'r Value, hit: &Hit) -> (u8, &'r str) {
        let case = item(report, hit.index);
        let category = string(&case["category"]);
        match self {
            Self::Report => (0, ""),
            Self::Package => (0, string(&case["package"])),
            Self::Path => (0, string(&primary(case)["file"])),
            Self::Code => (0, string(&case["code"])),
            Self::Category if category.is_empty() => (0, string(&case["kind"])),
            Self::Category => (0, category),
            Self::Risk | Self::Evidence => {
                // Sort on any matching choice. A passing first alternative
                // must not hide a failure in a different alternative. Equal
                // priorities retain report order and original fix numbers.
                let priority =
                    hit.fixes
                        .iter()
                        .map(|i| {
                            let fix = &case["fixes"][*i];
                            if self == Self::Risk {
                                match string(&fix["permission"]) {
                                    "read-first" => 0,
                                    "review-only" => 1,
                                    "can-apply" => 2,
                                    _ => 3,
                                }
                            } else {
                                match string(&fix["tests_verdict"]) {
                                    "new-failure" | "failed-after" => 0,
                                    "incomplete" | "timeout" | "feature-mismatch"
                                    | "outside-scope" => 1,
                                    "existing-failures" => 2,
                                    "skipped" | "none-ran" | "custom-harness" | "after-only" => 3,
                                    "passed" => 4,
                                    _ => 5,
                                }
                            }
                        })
                        .min()
                        .unwrap_or(u8::MAX);
                (priority, "")
            }
        }
    }
}

pub(super) enum Prompt {
    Explore(explore::List),
    Query,
    Jump,
    Commands,
    Remembered(Vec<apply::consent::Action>),
    Fields,
    Values(String),
    Views,
    Save,
    Rename(String),
    Copy,
    Export,
    Scope,
}
pub(super) enum Dialog {
    Watch,
    Storage {
        usage: storage::Usage,
        confirm: bool,
    },
    Input(Prompt),
    Info {
        title: String,
        lines: Vec<String>,
    },
    Compare {
        left: usize,
        right: usize,
        second: bool,
        all: bool,
    },
    Confirm(Preview),
    Consent(Box<Options>),
    /// What the selected fix is, whether it is safe and what to do next.
    /// `more` adds every recorded detail under the short answer.
    Why {
        more: bool,
    },
    /// Results and settings for the project's tests. `options` shows which
    /// tests run, with `opt` holding the choices before they are started.
    Tests {
        opt: Box<Options>,
        options: bool,
    },
}
/// One row of the menu shown when there is nothing to review. `key` is the
/// shortcut that does the same thing from any other screen.
pub(super) struct Action {
    pub key: char,
    pub name: &'static str,
    pub about: &'static str,
}
pub(super) const ESC: char = '\u{1b}';

#[derive(Clone, Copy, Default)]
pub(super) struct Cursor {
    pub row: usize,
    pub fix: usize,
    pub pane: Pane,
    pub zoom: bool,
    pub show_patch: bool,
    /// None follows the primary span or first edit until the user scrolls.
    pub scroll: [Option<usize>; 4],
    pub x: [usize; 4],
}
pub(super) struct App {
    pub opt: Options,
    pub start: PathBuf,
    pub data: Option<Prepared>,
    pub worker: Option<Worker>,
    pub phase: String,
    pub project: String,
    pub scope: String,
    pub first: Option<Value>,
    pub note: String,
    pub disk_warning: Option<String>,
    pub status: i32,
    pub quit: bool,
    pub saved: bool,
    pub consumed: Option<job::Change>,
    pub cursor: Cursor,
    pub hits: Vec<Hit>,
    pub query: String,
    pub sort: Sort,
    pub marks: Vec<Target>,
    pub dialog: Option<Dialog>,
    pub pending_consent: Option<(apply::consent::Action, String)>,
    pub parent: Option<(Prompt, String, usize)>,
    pub offset: usize,
    pub dx: usize,
    pub page: usize,
    pub field: String,
    pub picking: bool,
    pub previous: Option<(String, Cursor)>,
    pub invalid: String,
    pub context: bool,
    pub split: bool,
    pub wrap: bool,
    pub trail: Vec<(Pane, bool)>,
    pub stored: views::Views,
    pub help: bool,
    pub reader: Option<guide::Reader>,
    pub too_small: bool,
    pub inspector_width: u16,
    pub screen_width: u16,
    pub viewport: (usize, usize),
    pub watch: Option<watch::Watch>,
    pub menu: usize,
    pub undo: bool,
    /// The person's choice for the next run. A watch refresh and a saved
    /// report can show a result without tests and leave this alone.
    pub tests_on: bool,
    /// A run to start once the cancelled one has stopped.
    pub restart: Option<Box<Options>>,
    /// How far the running check has come: 1 check, 2 try fixes, 3 test.
    pub step: u8,
    /// The running check follows an edit. The app started it, nobody asked.
    pub follow: bool,
    /// The last change this session made to the files, kept across checks.
    pub edited: Option<job::Change>,
}
impl App {
    pub fn new(start: &Path, opt: Options) -> Self {
        let mut me = Self::idle(start, opt);
        let saved = me.saved;
        let task = if saved {
            Task::Open(me.opt.request.as_ref().and_then(|r| r.token.clone()))
        } else {
            Task::Analyze(Box::new(me.opt.clone()))
        };
        me.start_job(task);
        me
    }
    pub(super) fn idle(start: &Path, opt: Options) -> Self {
        let saved = opt.saved();
        Self {
            start: start.to_owned(),
            project: display_name(start),
            scope: args::command("cargo check", &opt.flags),
            query: opt.filter.clone().unwrap_or_default(),
            tests_on: opt.tests,
            restart: None,
            step: 1,
            follow: false,
            edited: None,
            opt,
            worker: None,
            data: None,
            phase: String::new(),
            first: None,
            status: 0,
            quit: false,
            saved,
            note: String::new(),
            disk_warning: None,
            consumed: None,
            hits: Vec::new(),
            marks: vec![],
            sort: Sort::Report,
            dialog: None,
            pending_consent: None,
            parent: None,
            offset: 0,
            dx: 0,
            page: 8,
            field: String::new(),
            picking: false,
            cursor: Cursor::default(),
            previous: None,
            invalid: String::new(),
            context: false,
            split: false,
            wrap: true,
            trail: vec![],
            stored: views::Views::default(),
            help: false,
            reader: None,
            too_small: false,
            inspector_width: 0,
            screen_width: 0,
            viewport: (usize::MAX, usize::MAX),
            watch: None,
            menu: 0,
            undo: apply::locate(start).is_ok_and(|root| apply::has_recovery(&root)),
        }
    }
    /// What a person can do when no finding is on screen. Empty while work is
    /// running or while there are findings to review.
    pub fn actions(&self) -> Vec<Action> {
        let mut out = vec![];
        let mut add = |key, name, about| out.push(Action { key, name, about });
        if self.worker.is_some() || !self.hits.is_empty() {
            return out;
        }
        let undo = "Preview the reverse edit first";
        let Some(data) = &self.data else {
            add('r', "Try again", "Run the check from the start");
            if self.undo {
                add('u', "Undo the last fix", undo);
            }
            add('q', "Quit", "");
            return out;
        };
        let report = &data.view.report;
        if !self.query.is_empty() && data.index.len() > 0 {
            add(ESC, "Clear the filter", "Show every finding again");
            add('/', "Edit the filter", "");
            add(
                'f',
                "Pick a filter",
                "Choose from the values in this report",
            );
            return out;
        }
        let matrix = report["matrix"].is_object();
        if !matrix && detail::test_warning(report).is_some() {
            add(
                't',
                "Look at the tests",
                "See which tests failed or did not finish",
            );
        }
        if self.opt.audit {
            if matrix {
                add(
                    'M',
                    "Inspect the builds",
                    "Each feature combination that was compiled",
                );
            }
            if !list(&report["audit_gaps"]).is_empty() {
                add(
                    'G',
                    "Unconfirmed places",
                    "Where the audit could not verify a change",
                );
            }
            add(
                'x',
                "Switch to Check",
                "Explain and fix borrow and ownership errors",
            );
            add('r', "Audit again", "After you edit and save");
        } else {
            if report["ok"] == true {
                add(
                    'x',
                    "Audit working code",
                    "Find redundant copies and strict signatures",
                );
            }
            add('r', "Check again", "After you edit and save");
        }
        if self.watch.is_some() {
            add('W', "Stop watching", "");
        } else if !matrix && !self.opt.matrix && !self.saved {
            add(
                'W',
                "Watch for changes",
                "Check again on every save, without tests",
            );
        }
        if self.undo {
            add('u', "Undo the last fix", undo);
        }
        add('i', "Details", "Packages, features, command and report ID");
        out
    }
    pub fn report(&self) -> &Value {
        self.data.as_ref().map_or(&Value::Null, |d| &d.view.report)
    }
    pub fn exit_summary(&self) -> Option<String> {
        if self.status == 130 {
            return Some("Interrupted".into());
        }
        let r = self.report();
        let suffix = string(&r["selection"]["manifest_suffix"]);
        if let Some(change) = self.consumed {
            return Some(if change == job::Change::Applied {
                format!("Applied · inspect git diff or preview recovery with cargo borrowmap undo --dry-run{suffix}")
            } else {
                format!("Undone · run cargo borrowmap{suffix} to check again")
            });
        }
        if self.status == 2 && r["matrix"]["partial"] != true {
            return Some("No new analysis · review the error with --plain".into());
        }
        if self.saved || !r.is_object() {
            return None;
        }
        if r["application"]["state"] == "stale" {
            return Some(format!(
                "Outdated report · run cargo borrowmap{suffix} to check again"
            ));
        }
        if self.data.as_ref()?.view.warning.is_some() {
            return Some("Report unavailable for reopening · check local state permissions".into());
        }
        let count = list(&r["cases"]).len();
        let other = list(&r["other"]).len();
        let description = if r["audit"] == true {
            let scope = if r["matrix"]["partial"] == true {
                "Partial audit"
            } else {
                "Audit"
            };
            format!(
                "{scope} · {count} finding{}",
                if count == 1 { "" } else { "s" }
            )
        } else if other + count == 0 && r["ok"] != true {
            "Compiler check incomplete".into()
        } else if other + count == 0 {
            "Compiler check passed".into()
        } else {
            format!("{count} ownership · {other} other compiler errors")
        };
        let description = match detail::test_warning(r) {
            Some(warning) => format!("{description} · {warning}"),
            None => description,
        };
        // A check that followed an edit replaced the result on screen. The
        // way back from that edit still belongs on the last line.
        Some(match self.edited {
            Some(job::Change::Applied) if self.undo => format!(
                "Applied · {description} · preview the way back with cargo borrowmap undo --dry-run{suffix}"
            ),
            Some(job::Change::Undone) => format!(
                "Undone · {description} · cargo borrowmap show --report {}{suffix}",
                self.id()
            ),
            _ => format!(
                "{description} · cargo borrowmap show --report {}{suffix}",
                self.id()
            ),
        })
    }
    pub fn root(&self) -> &Path {
        self.data.as_ref().map_or(&self.start, |p| &p.view.root)
    }
    pub fn id(&self) -> String {
        string(&self.report()["report_id"]).to_string()
    }
    pub fn current(&self) -> &Value {
        self.hits
            .get(self.cursor.row)
            .map_or(&Value::Null, |hit| item(self.report(), hit.index))
    }
    pub fn fixes(&self) -> &[Value] {
        list(&self.current()["fixes"])
    }
    pub fn selected(&self) -> &Value {
        self.fixes().get(self.cursor.fix).unwrap_or(&Value::Null)
    }
    pub fn matches(&self) -> &[usize] {
        self.hits.get(self.cursor.row).map_or(&[], |h| &h.fixes)
    }
    pub fn inspector(&self) -> Pane {
        if self.matches().len() > 1 {
            Pane::Fixes
        } else if self.cursor.show_patch && !self.selected().is_null() {
            Pane::Patch
        } else {
            Pane::Source
        }
    }

    /// The same gate drives the hint, palette and keyboard dispatch. The
    /// worker still rechecks the exact report and patch IDs before a write.
    pub fn apply_reason(&self) -> Option<&str> {
        if self.marks.is_empty() {
            self.reason()
        } else {
            self.locked()
        }
    }

    pub fn locked(&self) -> Option<&str> {
        if self.worker.is_some() {
            Some("Wait for the current operation or cancel with Ctrl+C.")
        } else if self.watch.as_ref().is_some_and(|w| w.pending.is_some()) {
            Some("Workspace changed. Waiting for a fresh check.")
        } else if let Some(change) = self.consumed {
            Some(match change {
                job::Change::Applied => "Applied · r checks again",
                job::Change::Undone => "Undone · r checks again",
            })
        } else if self.report()["application"].is_object() {
            Some("Read only · r checks again")
        } else {
            None
        }
    }
    pub fn reason(&self) -> Option<&str> {
        if let Some(reason) = self.locked() {
            return Some(reason);
        }
        let f = self.selected();
        if f.is_null() || !self.matches().contains(&self.cursor.fix) {
            return Some("No fix selected.");
        }
        if Target::from(f).is_none() {
            return Some(
                f["advisory"]
                    .as_str()
                    .or_else(|| self.current()["guidance"].as_str())
                    .unwrap_or("BorrowMap cannot apply this one. Press e to see why."),
            );
        }
        None
    }
    /// A run with nothing on screen worth keeping in view: the first one, one
    /// that follows a result without findings, or one in the other mode. A
    /// watch refresh is not one, so the screen stays still between saves.
    pub fn fresh_run(&self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        if self.data.is_none() {
            return true;
        }
        worker.analysis.as_ref().is_some_and(|o| {
            self.watch.is_none() && (self.hits.is_empty() || o.audit != self.opt.audit)
        })
    }
    /// The options for a fresh run of the same analysis, with the person's
    /// current choice for tests. Nothing from a single request carries over.
    pub fn next_run(&self) -> Options {
        let mut o = self.opt.clone();
        o.request = None;
        o.filter = None;
        o.gaps = false;
        o.tests = self.tests_on;
        o.no_tests = !self.tests_on;
        if !o.tests {
            o.unit_only = false;
            o.test_scope = args::TestScope::Selected;
            o.test_timeout = None;
        }
        o
    }
    pub fn start_job(&mut self, task: Task) {
        if self.worker.is_some() {
            self.note = "Another operation is running. Ctrl+C cancels it.".into();
            return;
        }
        if matches!(task, Task::Undo { .. } | Task::Apply { .. })
            || matches!(&task,Task::Analyze(o) if o.audit != self.opt.audit)
        {
            self.watch = None;
        }
        self.close();
        let root = if matches!(task, Task::Analyze(_) | Task::Open(_)) {
            self.start.clone()
        } else {
            self.root().to_owned()
        };
        self.phase.clear();
        self.step = 1;
        self.disk_warning = None;
        self.first = None;
        self.note.clear();
        match Worker::start(root, task) {
            Ok(w) => self.worker = Some(w),
            Err(e) => {
                self.status = 2;
                self.info("Cannot start", vec![e]);
            }
        }
    }

    pub fn tick(&mut self) -> bool {
        let mut dirty = self.poll_watch();
        dirty |= self.reader.as_mut().is_some_and(guide::Reader::poll);
        let Some(worker) = &mut self.worker else {
            return dirty;
        };
        for event in worker.events.try_iter() {
            dirty = true;
            match event {
                runner::Event::Warning(s) => self.disk_warning = Some(s),
                runner::Event::Phase(s) => self.phase = phase(s),
                runner::Event::First(c) => self.first = Some(c),
                runner::Event::Scope(s) => self.scope = scope_line(&s),
                runner::Event::Tests {
                    passes,
                    count,
                    protected,
                } => {
                    // One run of the tests as they are, then one for each fix.
                    let fixes = passes.saturating_sub(1);
                    let it = detail::noun_of(worker.analysis.as_ref().is_some_and(|o| o.audit));
                    self.note = format!(
                        "Testing {fixes} {it}{} in {count} package{}",
                        match (fixes, it) {
                            (1, _) => "",
                            (_, "fix") => "es",
                            _ => "s",
                        },
                        if count == 1 { "" } else { "s" }
                    );
                    if !protected.is_empty() {
                        self.note.push_str(&format!(
                            " · {} left out by project policy",
                            protected.len()
                        ));
                    }
                }
            }
        }
        // Steps only move forward, also between two Cargo commands.
        let unit = worker.run.progress().map(|s| s.unit);
        let now = if self.phase.starts_with("Test") || unit == Some("test passes") {
            3
        } else if unit == Some("patches") {
            2
        } else {
            1
        };
        if now > self.step {
            self.step = now;
            dirty = true;
        }
        let Some(out) = worker.poll() else {
            return dirty;
        };
        let worker = self.worker.take().unwrap();
        let follow = std::mem::take(&mut self.follow);
        self.first = None;
        // A change of the tests setting during a run asks for a new run,
        // whether the old one stopped in time or finished first.
        let restart = self.restart.take();
        match out {
            Ok(Outcome::Loaded(p)) => {
                self.status = if worker.analysis.is_none() {
                    0
                } else {
                    p.view.status()
                };
                if let Some(opt) = worker.analysis.clone() {
                    self.opt = *opt;
                    self.saved = false;
                }
                let change = self.consumed;
                self.load(p);
                // The check that follows an edit says what it followed. That
                // the edited finding is gone is the point, not a surprise.
                if self.note.is_empty() || self.note == RESOLVED {
                    self.note = match change {
                        Some(job::Change::Applied) => "Applied · u undoes it",
                        Some(job::Change::Undone) => "Undone",
                        None => self.note.as_str(),
                    }
                    .to_owned();
                }
            }
            Ok(Outcome::Invalidated(error)) => {
                if let Some(p) = &mut self.data {
                    // Keep the evidence the user was inspecting. Never replace
                    // a pending selection with a different report's numbers.
                    p.view.report["application"] =
                        serde_json::json!({"state":"stale","numbers":[]});
                }
                self.marks.clear();
                self.note = "Read only · evidence changed. Press r to refresh.".into();
                self.info(
                    "Outdated report",
                    vec![
                        error,
                        "No new selection was made. Check your files and press r to refresh."
                            .into(),
                    ],
                );
            }
            Ok(Outcome::Storage(usage)) => self.open(Dialog::Storage {
                usage,
                confirm: false,
            }),
            Ok(Outcome::Cleaned(size)) => {
                self.note = format!("Freed {size} · reports and undo kept")
            }
            Ok(Outcome::Preview(sheet)) => self.open(Dialog::Confirm(sheet)),
            Ok(Outcome::Changed(what)) => {
                self.marks.clear();
                self.consumed = Some(what);
                self.edited = Some(what);
                self.undo = what == job::Change::Applied;
                if self.saved || self.data.is_none() {
                    // A saved report never starts Cargo on its own.
                    self.note = if what == job::Change::Applied {
                        "Applied · r check again   u undo last apply".into()
                    } else {
                        "Undone · r check again".into()
                    };
                } else {
                    // The files changed, so the result on screen is history.
                    // Check again at once and show what is left to do.
                    self.start_job(Task::Analyze(Box::new(self.next_run())));
                    self.follow = self.worker.is_some();
                }
            }
            Ok(Outcome::Exported(path)) => self.info(
                "Saved HTML",
                vec![
                    path,
                    "Private local file. Check for source, paths or logs before sharing.".into(),
                    "The next analysis or edit replaces or removes managed HTML files.".into(),
                ],
            ),
            Err(_) if worker.run.cancelled() && restart.is_some() => {}
            // The check that follows an edit was the app's idea. Stopping
            // it, or leaving during it, interrupts nothing the person
            // started, and the edit itself stays the result.
            Err(_) if worker.run.cancelled() && follow => {
                if !self.quit {
                    self.note = "Check stopped · r checks again".into();
                }
            }
            Err(_) if worker.run.cancelled() => {
                self.watch = None;
                self.note = "Cancelled · r starts again".into();
                self.status = 130;
            }
            Err(error)
                if worker.checking && self.watch.is_some() && error.contains("changed during") =>
            {
                self.watch.as_mut().unwrap().pending = Some(Instant::now());
                self.note = "Workspace changed during analysis. Waiting for saves to stop.".into();
                self.status = 2;
            }
            Err(error) => {
                if worker.checking {
                    self.watch = None;
                    self.status = 2;
                }
                if worker.name == "Check edits" || worker.name == "Apply" {
                    self.note = "No edit approved. Press r to refresh.".into();
                }
                let mut lines = error.lines().map(str::to_owned).collect::<Vec<_>>();
                if self.data.is_some() && !matches!(worker.name, "Clean cache" | "Measure cache") {
                    lines.push(
                        "The previous evidence is still visible. Press r for a fresh check.".into(),
                    );
                }
                if worker.name.contains("Undo") || worker.name.contains("recovery") {
                    lines.push(
                        "Inspect target/borrowmap/last-apply.patch for manual recovery.".into(),
                    );
                }
                self.info(&format!("{} stopped", worker.name), lines);
            }
        }
        if let Some(next) = restart {
            if self.worker.is_none() {
                self.start_job(Task::Analyze(next));
            }
        }
        true
    }

    pub fn load(&mut self, mut p: Prepared) {
        let first = self.data.is_none();
        let was_empty = self.hits.is_empty();
        self.stored = std::mem::take(&mut p.views);
        let key = string(&self.current()["id"]).to_owned();
        let patch = string(&self.selected()["patch_id"]).to_owned();
        let config = self.selected()["configuration"].clone();
        let package = string(&self.current()["package"]).to_owned();
        let had_marks = !self.marks.is_empty();
        self.close();
        self.marks.clear();
        self.consumed = None;
        self.menu = 0;
        self.undo = apply::has_recovery(&p.view.root);
        self.project = display_name(&p.view.root);
        self.scope = scope_line(&p.view.report["selection"]);
        self.note = p
            .view
            .warning
            .clone()
            .or_else(|| self.disk_warning.take())
            .unwrap_or_default();
        if self.note.is_empty() && p.view.report["scratch_warning"].is_string() {
            self.note = "Cache cleanup skipped · K details".into();
        }
        if self.note.is_empty() && p.view.report["matrix"]["partial"] == true {
            self.note = "Partial audit · M inspect failed or unfinished configurations".into();
        }
        if self.saved {
            // Browsing is offline. A fresh check must be requested explicitly.
            // Never execute a command copied out of a report.
            self.opt.audit = p.view.report["audit"] == true;
        }
        self.data = Some(p);
        self.hits.clear();
        self.trail.clear();
        self.cursor.row = 0;
        self.cursor.fix = 0;
        self.cursor.scroll = [None; 4];
        self.cursor.x = [0; 4];
        if let Err(e) = self.search(&self.query.clone()) {
            self.note = format!("Filter cleared · {e}");
            self.search("").expect("empty filter");
        }
        if !key.is_empty() {
            if let Some(row) = self.hits.iter().position(|h| {
                let c = item(self.report(), h.index);
                c["id"] == key && c["package"] == package
            }) {
                self.choose_row(row);
                if let Some(idx) = self
                    .matches()
                    .iter()
                    .find(|i| {
                        self.fixes()[**i]["patch_id"] == patch
                            && self.fixes()[**i]["configuration"] == config
                    })
                    .copied()
                {
                    self.cursor.fix = idx;
                }
            } else if !self.hits.is_empty() {
                // With nothing left to list, the result screen says so itself.
                self.note = RESOLVED.into();
            }
        }
        if had_marks {
            self.note = "New report · previous marks cleared. Review the new patches.".into();
        }
        if first || was_empty || self.cursor.pane != Pane::Findings {
            self.cursor.pane = if self.hits.len() == 1 {
                self.inspector()
            } else {
                Pane::Findings
            };
        }
        if self.opt.gaps {
            self.gaps();
            self.opt.gaps = false;
        }
    }
    pub fn choose_row(&mut self, row: usize) {
        self.cursor.row = row.min(self.hits.len().saturating_sub(1));
        self.cursor.fix = self.matches().first().copied().unwrap_or(0);
        self.cursor.show_patch = self.report()["audit"] == true && !self.selected().is_null();
        self.cursor.scroll = [None; 4];
        self.cursor.x = [0; 4];
    }
    pub fn choose_fix(&mut self, i: usize) {
        if !self.matches().contains(&i) {
            return;
        }
        self.cursor.show_patch = true;
        if self.cursor.pane == Pane::Source {
            self.cursor.pane = Pane::Patch;
        }
        if self.cursor.fix == i {
            return;
        }
        self.cursor.fix = i;
        self.cursor.scroll[3] = None;
        self.cursor.x[3] = 0;
    }
    pub fn search(&mut self, query: &str) -> Result<()> {
        let Some(data) = &self.data else {
            return Err("Wait for analysis to finish.".into());
        };
        let old = self.hits.get(self.cursor.row).map(|h| h.index);
        let mut hits = data.index.search(query)?;
        let report = &data.view.report;
        if self.sort != Sort::Report {
            hits.sort_by_cached_key(|h| self.sort.key(report, h));
        }
        let had_hits = !self.hits.is_empty();
        self.hits = hits;
        self.query = query.to_owned();
        let keep = self.hits.iter().position(|h| Some(h.index) == old);
        if let Some(row) = keep {
            self.cursor.row = row;
            if !self.matches().contains(&self.cursor.fix) && !self.matches().is_empty() {
                self.note = "Filter moved the selection to a matching fix.".into();
                self.choose_fix(self.matches()[0]);
            }
        } else {
            if had_hits && old.is_some() && !self.hits.is_empty() {
                self.note = "The previous finding is hidden by the filter.".into();
            }
            self.choose_row(0);
        }
        if self.cursor.pane != Pane::Findings
            && (keep.is_none() || (self.cursor.pane == Pane::Fixes && self.matches().len() < 2))
        {
            self.cursor.pane = self.inspector();
        }
        Ok(())
    }
    pub fn focus(&mut self, p: Pane) {
        let p = match p {
            Pane::Fixes => self.inspector(),
            Pane::Patch if self.selected().is_null() => Pane::Source,
            other => other,
        };
        if self.cursor.pane == p {
            return;
        }
        // Switching columns is never a nested visit. Returning to a view
        // removes it from the trail so Esc cannot cycle between two views.
        if p == Pane::Findings {
            self.trail.clear();
        } else if let Some(i) = self.trail.iter().position(|(old, _)| *old == p) {
            self.trail.truncate(i);
        } else {
            self.trail.push((self.cursor.pane, self.cursor.show_patch));
        }
        self.cursor.pane = p;
        match p {
            Pane::Source => self.cursor.show_patch = false,
            Pane::Patch => self.cursor.show_patch = true,
            _ => {}
        }
    }
    pub fn close(&mut self) {
        self.dialog = None;
        self.pending_consent = None;
        self.parent = None;
        self.field.clear();
        self.picking = false;
        self.invalid.clear();
        self.offset = 0;
        self.dx = 0;
        self.previous = None;
        self.help = false;
    }
    pub fn open(&mut self, d: Dialog) {
        self.close();
        self.dialog = Some(d);
    }
    pub fn prompt(&mut self, p: Prompt) {
        self.open(Dialog::Input(p));
    }
    pub fn info(&mut self, title: &str, lines: Vec<String>) {
        self.open(Dialog::Info {
            title: title.to_owned(),
            lines,
        });
    }
}

const RESOLVED: &str = "The previous finding is resolved or outside this view.";

/// The engine names its Cargo commands for the trace. Two of them are the
/// first thing a newcomer reads, so they get plain words.
fn phase(label: String) -> String {
    if matches!(label.as_str(), "Baseline" | "Check workspace") {
        "compiling your code".into()
    } else if let Some(rest) = label.strip_prefix("Tests before edits") {
        format!("your tests as they are{rest}")
    } else {
        label
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}
pub(super) fn scope_line(selection: &Value) -> String {
    let names = list(&selection["selected"]);
    let packages = match names {
        [p] => string(p).to_owned(),
        all => format!("{} packages", all.len()),
    };
    let targets = list(&selection["targets"])
        .iter()
        .map(string)
        .collect::<Vec<_>>()
        .join(" ");
    let mut line = format!("{packages} · {}", string(&selection["features"]));
    if !targets.is_empty() {
        line.push_str(" · ");
        line.push_str(&targets);
    }
    if let Some(p) = selection["profile"].as_str() {
        line.push_str(" · profile ");
        line.push_str(p);
    }
    line
}
