//! The default review has three steps: check, choose, save. One thing is on
//! screen at a time, and Enter does what is recommended. The report decides
//! what can be offered, `cards` puts it in order, `words` explains it, and
//! the engine checks it again before a write. Filters, comparisons and raw
//! evidence live in the Inspector, which this flow hands over to on request.
use super::*;
use crate::words;
use engine::{Receipt, Why};
pub(super) mod cards;
use cards::{Card, Kind, Reply};

/// A second Enter or click right after a new screen belongs to the old one.
const SETTLE: Duration = Duration::from_millis(250);
const DOUBLE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Look {
    Check,
    /// The code compiles. See what could be simpler.
    Ideas,
    /// Something is still open after a save.
    Again,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Look(Look),
    Choose,
    Save,
    /// The fixes compile, but these tests fail. `unsure` when nobody can
    /// know if they failed before, because the code did not compile.
    /// `again` when the same tests failed with other fixes too.
    Failing {
        names: Vec<String>,
        unsure: bool,
        again: bool,
    },
    /// The tests gave no answer, for this reason.
    Untested(String),
    /// Leave with choices that are not saved yet?
    Leave,
    Undo,
    Done,
    Stuck {
        title: String,
        lines: Vec<String>,
    },
}

/// Everything a person can do. Buttons, menus, keys and clicks all come
/// from `choices`, so a screen cannot offer something that does nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Yes,
    Another,
    Previous,
    Skip,
    Next,
    Back,
    Enough,
    Stop,
    Rethink,
    Anyway,
    SaveNow,
    Undo,
    Ideas,
    Small,
    Check,
    More,
    Close,
    Words,
    Copy,
    Tests,
    Inspector,
    Quit,
    Finish,
}
pub(super) struct Choice {
    pub key: Key,
    pub name: String,
    pub act: Act,
}

/// Optional extras, on top of the current step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sheet {
    More,
    Words,
}

/// One write, in the words of the card that it came from.
pub(super) struct Saved {
    pub id: String,
    pub fixes: Vec<String>,
    pub files: Vec<String>,
    pub tests: String,
    /// Other errors kept the tests from running.
    pub waits: bool,
}

pub(super) struct Steps {
    pub start: PathBuf,
    pub opt: Options,
    pub project: String,
    pub stage: Stage,
    /// Run the tests before a save.
    pub tests: bool,
    pub data: Option<Snapshot>,
    pub cards: Vec<Card>,
    pub at: usize,
    /// Ideas without a certain gain. Shown on request.
    pub small: Vec<Card>,
    /// Why this card is on screen, if that needs saying.
    pub notice: String,
    pub saves: Vec<Saved>,
    /// Only the last save has a way back, and only once.
    pub undoable: bool,
    pub left_out: Vec<String>,
    /// Whether the files compile as they are now. None if nobody knows.
    pub compiles: Option<bool>,
    /// The search for ideas ended, so do not offer it again.
    pub searched: bool,
    pub undone: bool,
    pub first: Option<Value>,
    pub found: usize,
    /// The running save: with tests, testing now, looking for a culprit.
    pub tested: bool,
    pub testing: bool,
    pub sifting: bool,
    pub warning: String,
    pub sheet: Option<Sheet>,
    pub menu: usize,
    pub scroll: usize,
    /// Rows on screen and rows in total, from the last frame.
    pub view: (usize, usize),
    /// The window is too small to show what Enter would accept.
    pub hidden: bool,
    pub pointer: pointer::Pointer<Act>,
    pub worker: Option<Worker>,
    pub inspect: bool,
    restarted: bool,
    skipped: Vec<String>,
    failing: Vec<String>,
    shown: Option<Instant>,
    next: Option<Task>,
    quit: bool,
    halted: bool,
    failed: bool,
}

pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Steps {
    pub fn new(start: &Path, opt: Options) -> Self {
        let mut me = Self::idle(start, opt);
        me.look(if me.opt.audit {
            Look::Ideas
        } else {
            Look::Check
        });
        me
    }
    fn idle(start: &Path, opt: Options) -> Self {
        Self {
            start: start.to_owned(),
            project: start
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            tests: !opt.no_tests,
            opt,
            stage: Stage::Look(Look::Check),
            data: None,
            cards: vec![],
            at: 0,
            small: vec![],
            notice: String::new(),
            saves: vec![],
            undoable: false,
            left_out: vec![],
            compiles: None,
            searched: false,
            undone: false,
            first: None,
            found: 0,
            tested: false,
            testing: false,
            sifting: false,
            warning: String::new(),
            sheet: None,
            menu: 0,
            scroll: 0,
            view: (0, 0),
            hidden: false,
            pointer: pointer::Pointer::default(),
            worker: None,
            inspect: false,
            restarted: false,
            skipped: vec![],
            failing: vec![],
            shown: None,
            next: None,
            quit: false,
            halted: false,
            failed: false,
        }
    }

    pub fn report(&self) -> &Value {
        self.data.as_ref().map_or(&Value::Null, |d| &d.report)
    }
    pub fn card(&self) -> Option<&Card> {
        self.cards.get(self.at)
    }
    pub fn case(&self) -> &Value {
        self.card()
            .map_or(&Value::Null, |c| &self.report()["cases"][c.case])
    }
    pub fn fix(&self) -> &Value {
        self.card().map_or(&Value::Null, |c| c.fix(self.report()))
    }
    pub fn ideas(&self) -> bool {
        self.report()["audit"] == true
    }
    /// Did the last search for cleanups end with nothing to ask about?
    /// Not after a save, because that uses the report of the search up.
    pub fn tidy(&self) -> bool {
        self.ideas()
            && self.handover().is_some()
            && self.cards.is_empty()
            && self.left_out.is_empty()
    }
    /// The fixes a person said yes to, in the order of the cards.
    pub fn numbers(&self) -> Vec<usize> {
        let mut out = vec![];
        for card in &self.cards {
            if let Some(Reply::Fix(n)) = card.reply {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        out
    }
    /// Which question this is, out of how many.
    pub fn position(&self) -> (usize, usize) {
        let asked = |c: &&Card| c.reply != Some(Reply::Before);
        (
            self.cards[..self.at].iter().filter(asked).count() + 1,
            self.cards.iter().filter(asked).count(),
        )
    }
    /// Problems that are still in the files. A save clears the cards.
    pub fn open(&self) -> impl Iterator<Item = (&Card, &Value)> {
        let cards: &[Card] = if self.ideas() { &[] } else { &self.cards };
        cards.iter().map(|c| (c, &self.report()["cases"][c.case]))
    }
    /// What is known about the tests after the last save. It can be out of
    /// date once the person has repaired the rest in an editor.
    pub fn tests_line(&self) -> Option<&str> {
        let save = self.saves.last()?;
        Some(if save.waits && self.compiles == Some(true) {
            "Your tests have not run yet. Run cargo test to see if they pass."
        } else {
            &save.tests
        })
    }
    /// Errors that are not about borrowing, so there is no card for them.
    pub fn others(&self) -> &[Value] {
        if self.compiles == Some(false) {
            list(&self.report()["other"])
        } else {
            &[]
        }
    }
    /// Does a yes on this card end the questions?
    fn last(&self, fix: Option<usize>) -> bool {
        let mut numbers = self.numbers();
        numbers.extend(fix);
        !self.cards.iter().enumerate().any(|(i, c)| {
            i != self.at && c.reply.is_none() && !c.solved_by(self.report(), &numbers)
        })
    }
    fn earlier(&self) -> Option<usize> {
        self.cards[..self.at.min(self.cards.len())]
            .iter()
            .rposition(|c| matches!(c.reply, Some(Reply::Fix(_) | Reply::Skip)))
    }

    /// A list to pick from, or a row of buttons under the text?
    pub fn is_menu(&self) -> bool {
        match self.sheet {
            Some(sheet) => sheet == Sheet::More,
            None => !matches!(self.stage, Stage::Look(_) | Stage::Choose | Stage::Save),
        }
    }

    pub fn choices(&self) -> Vec<Choice> {
        let mut out = vec![];
        let mut add = |key, name: &str, act| {
            out.push(Choice {
                key,
                name: name.to_owned(),
                act,
            })
        };
        let letter = Key::Char;
        match self.sheet {
            Some(Sheet::Words) => {
                add(Key::Enter, "Close", Act::Close);
                return out;
            }
            Some(Sheet::More) => {
                if !self.case().is_null() {
                    add(letter('c'), "Show the compiler's own words", Act::Words);
                }
                if self.fix()["patch"].is_string() {
                    add(letter('y'), "Copy this change", Act::Copy);
                }
                let tests = if self.tests {
                    "Tests before saving: on"
                } else {
                    "Tests before saving: off"
                };
                add(letter('t'), tests, Act::Tests);
                add(
                    letter('i'),
                    "Open the Inspector, with every detail",
                    Act::Inspector,
                );
                add(Key::Esc, "Close", Act::Close);
                return out;
            }
            None => {}
        }
        match &self.stage {
            Stage::Look(Look::Check) => add(Key::Esc, "Stop", Act::Quit),
            Stage::Look(Look::Ideas) => {
                if self.found > 0 {
                    add(Key::Enter, "Show what was found", Act::Enough);
                    add(letter('q'), "Quit", Act::Quit);
                } else if self.compiles == Some(true) {
                    add(Key::Enter, "Finish here", Act::Stop);
                } else {
                    add(Key::Esc, "Stop", Act::Quit);
                }
            }
            Stage::Look(Look::Again) => add(Key::Esc, "Stop", Act::Stop),
            Stage::Choose => {
                let Some(card) = self.card() else {
                    return out;
                };
                let picked = self.numbers().len();
                let rest = if picked > 0 && self.last(None) {
                    " and save the rest"
                } else {
                    ""
                };
                if card.kind == Kind::Offer {
                    let last = self.last(card.number(self.report()));
                    let yes = if last { "Fix it and save" } else { "Fix it" };
                    add(Key::Enter, yes, Act::Yes);
                    if card.picks.len() > 1 {
                        add(Key::Right, "Another fix", Act::Another);
                    }
                    add(letter('s'), &format!("Skip{rest}"), Act::Skip);
                } else {
                    let alone = self.cards.len() == 1 && self.others().is_empty();
                    let (next, act) = match (rest, self.last(None)) {
                        ("", true) if alone && !self.ideas() => ("Check again", Act::Check),
                        ("", true) => ("Done", Act::Next),
                        ("", false) => ("Next", Act::Next),
                        _ => ("Save the rest", Act::Next),
                    };
                    add(Key::Enter, next, act);
                    if card.picks.len() > 1 {
                        add(Key::Right, "Another way", Act::Another);
                    }
                }
                if self.earlier().is_some() {
                    add(Key::Esc, "Back", Act::Back);
                }
                add(letter('q'), "Quit", Act::Quit);
                add(letter('?'), "More", Act::More);
            }
            Stage::Save => {
                add(Key::Esc, "Stop", Act::Stop);
                if self.testing {
                    add(letter('t'), "Save without the tests", Act::Anyway);
                }
            }
            Stage::Failing { again, .. } => {
                // The same test fails whatever the fix is. Then it is not
                // the fix, and a third one is not the best next step.
                let mut ways = vec![(letter('a'), "Save it anyway", Act::Anyway)];
                if self.alternatives() {
                    let at = usize::from(*again);
                    ways.insert(at, (letter('f'), "Choose another fix", Act::Rethink));
                }
                for (key, name, act) in ways {
                    add(key, name, act);
                }
                add(letter('q'), "Quit without saving", Act::Finish);
            }
            Stage::Untested(_) => {
                add(letter('a'), "Save without the tests", Act::Anyway);
                add(letter('b'), "Go back", Act::Rethink);
                add(letter('q'), "Quit without saving", Act::Finish);
            }
            Stage::Leave => {
                let n = self.numbers().len();
                let save = format!("Save {} now", count(n, "fix", "fixes"));
                add(letter('b'), "Go back", Act::Close);
                add(letter('s'), &save, Act::SaveNow);
                add(letter('q'), "Quit without saving", Act::Finish);
            }
            Stage::Undo => {}
            Stage::Done => {
                // With something left to repair, the next step is another
                // look. Enter must not close the page that says what to do.
                let left = self.compiles == Some(false);
                if left {
                    add(letter('c'), "Check again", Act::Check);
                }
                add(letter('q'), "Finish", Act::Finish);
                if !self.small.is_empty() {
                    let n = self.small.len();
                    let name = format!("See {}", count(n, "smaller idea", "smaller ideas"));
                    add(letter('i'), &name, Act::Small);
                }
                if self.compiles == Some(true) && !self.searched {
                    add(letter('l'), "Look for copies you don't need", Act::Ideas);
                }
                if self.compiles.is_none() {
                    add(letter('c'), "Check again", Act::Check);
                }
                if self.undoable {
                    add(letter('u'), "Undo the last save", Act::Undo);
                }
            }
            Stage::Stuck { .. } => {
                add(letter('c'), "Check again", Act::Check);
                if self.undoable {
                    add(letter('u'), "Undo the last save", Act::Undo);
                }
                add(letter('q'), "Quit", Act::Finish);
            }
        }
        out
    }

    /// Another fix to try after a test failed with this one.
    fn alternatives(&self) -> bool {
        self.cards
            .iter()
            .any(|c| matches!(c.reply, Some(Reply::Fix(_))) && c.picks.len() > 1)
    }

    pub fn input(&mut self, k: KeyEvent) {
        if k.modifiers.contains(Mods::CONTROL) {
            if matches!(k.code, Key::Char('c' | 'C')) {
                self.halted = true;
                self.leave();
            }
            return;
        }
        if k.modifiers.contains(Mods::ALT) {
            return;
        }
        let key = match k.code {
            Key::Char(c) => Key::Char(c.to_ascii_lowercase()),
            Key::Tab => Key::Right,
            Key::BackTab => Key::Left,
            Key::F(1) => Key::Char('?'),
            code => code,
        };
        if self.hidden && key != Key::Char('q') {
            return;
        }
        let choices = self.choices();
        let menu = self.is_menu();
        let last = choices.len().saturating_sub(1);
        let page = self.view.0.saturating_sub(2).max(1);
        match key {
            Key::Up | Key::Char('k') if menu => self.menu = self.menu.saturating_sub(1),
            Key::Down | Key::Char('j') if menu => self.menu = (self.menu + 1).min(last),
            Key::Up | Key::Char('k') => self.pan(-1),
            Key::Down | Key::Char('j') => self.pan(1),
            Key::PageUp => self.pan(-(page as isize)),
            Key::PageDown => self.pan(page as isize),
            Key::Enter if self.fresh(SETTLE) => {}
            Key::Enter if menu => {
                if let Some(choice) = choices.get(self.menu) {
                    self.act(choice.act);
                }
            }
            Key::Left if self.sheet.is_none() && self.stage == Stage::Choose => {
                self.act(Act::Previous)
            }
            // Esc never does more than go back. On a menu that means stay.
            Key::Esc if self.sheet.is_some() || self.stage == Stage::Leave => self.act(Act::Close),
            _ => {
                if let Some(choice) = choices.iter().find(|c| c.key == key) {
                    self.act(choice.act);
                } else if key == Key::Char('q') {
                    self.act(Act::Quit);
                } else if key == Key::Char('?') && self.worker.is_none() {
                    self.act(Act::More);
                }
            }
        }
    }

    pub fn mouse(&mut self, event: event::MouseEvent) -> bool {
        use event::{MouseButton::Left, MouseEventKind as Kind};
        let at = (event.column, event.row);
        match event.kind {
            Kind::Down(Left) => self.pointer.press(at),
            Kind::Up(Left) => match self.pointer.release(at) {
                Some(act) if !self.fresh(DOUBLE) => self.act(act),
                _ => return false,
            },
            Kind::ScrollUp => self.pan(-3),
            Kind::ScrollDown => self.pan(3),
            _ => return false,
        }
        true
    }

    fn pan(&mut self, by: isize) {
        let end = self.view.1.saturating_sub(self.view.0);
        self.scroll = self.scroll.min(end).saturating_add_signed(by).min(end);
    }
    fn fresh(&self, time: Duration) -> bool {
        self.shown.is_some_and(|at| at.elapsed() < time)
    }

    fn turn(&mut self, stage: Stage) {
        self.stage = stage;
        self.sheet = None;
        self.menu = 0;
        self.scroll = 0;
        self.shown = Some(Instant::now());
        self.pointer.forget();
    }

    pub fn act(&mut self, act: Act) {
        match act {
            Act::Yes => {
                let number = self.card().and_then(|c| c.number(self.report()));
                if let Some(n) = number {
                    self.reply(Reply::Fix(n));
                }
            }
            Act::Skip | Act::Next => self.reply(Reply::Skip),
            Act::Another | Act::Previous => {
                if let Some(card) = self.cards.get_mut(self.at) {
                    let n = card.picks.len();
                    if n > 1 {
                        let step = if act == Act::Another { 1 } else { n - 1 };
                        card.pick = (card.pick + step) % n;
                        self.notice.clear();
                    }
                }
            }
            Act::Back => {
                if let Some(at) = self.earlier() {
                    self.cards[at].reply = None;
                    self.at = at;
                    self.notice.clear();
                    self.turn(Stage::Choose);
                }
            }
            Act::Enough => {
                if let Some(worker) = &self.worker {
                    worker.run.enough();
                }
            }
            Act::Stop => {
                if let Some(worker) = &self.worker {
                    worker.run.cancel();
                }
            }
            Act::Rethink => {
                let alone =
                    self.numbers().len() == 1 && matches!(self.stage, Stage::Failing { .. });
                for card in &mut self.cards {
                    if matches!(card.reply, Some(Reply::Fix(_))) {
                        card.reply = None;
                        if alone {
                            card.drop_pick();
                        }
                    }
                }
                if alone {
                    self.notice = "A test failed with that fix. Here is another way.".into();
                }
                self.proceed();
            }
            Act::Anyway => {
                if let Some(worker) = &self.worker {
                    // The running save ends first. It has written nothing.
                    worker.run.cancel();
                }
                self.save(false);
            }
            Act::SaveNow => self.save(self.tests),
            Act::Undo => {
                if let Some(save) = self.saves.last() {
                    self.next = Some(Task::Revert(save.id.clone()));
                    self.turn(Stage::Undo);
                }
            }
            Act::Ideas => self.look(Look::Ideas),
            Act::Check => self.look(Look::Check),
            Act::Small => {
                self.cards = std::mem::take(&mut self.small);
                self.at = 0;
                self.proceed();
            }
            Act::More | Act::Words => {
                self.sheet = Some(if act == Act::More {
                    Sheet::More
                } else {
                    Sheet::Words
                });
                self.menu = 0;
                self.scroll = 0;
            }
            Act::Close => {
                if self.stage == Stage::Leave {
                    return self.turn(Stage::Choose);
                }
                self.sheet = match self.sheet {
                    Some(Sheet::Words) => Some(Sheet::More),
                    _ => None,
                };
                self.menu = 0;
                self.scroll = 0;
            }
            Act::Copy => {
                self.notice = copy(string(&self.fix()["patch"]));
                self.sheet = None;
            }
            Act::Tests => {
                self.tests = !self.tests;
            }
            Act::Inspector => {
                self.inspect = true;
                self.leave();
            }
            Act::Quit if self.stage == Stage::Choose && !self.numbers().is_empty() => {
                self.turn(Stage::Leave)
            }
            Act::Quit | Act::Finish => self.leave(),
        }
    }

    fn reply(&mut self, reply: Reply) {
        if let Some(card) = self.cards.get_mut(self.at) {
            card.reply = Some(reply);
        }
        self.notice.clear();
        self.proceed();
    }

    /// The next open question, or the step after the last one.
    fn proceed(&mut self) {
        let numbers = self.numbers();
        let report = self.report();
        let open = self
            .cards
            .iter()
            .position(|c| c.reply.is_none() && !c.solved_by(report, &numbers));
        match open {
            Some(at) => {
                self.at = at;
                self.turn(Stage::Choose);
            }
            None if numbers.is_empty() => self.turn(Stage::Done),
            None => self.save(self.tests),
        }
    }

    fn look(&mut self, look: Look) {
        let mut opt = self.opt.clone();
        opt.audit = look == Look::Ideas;
        if !opt.audit {
            // These two only choose what an audit looks at.
            opt.public = false;
            opt.diff = None;
        }
        self.first = None;
        self.found = 0;
        self.undone = false;
        self.notice.clear();
        self.cards.clear();
        self.small.clear();
        self.left_out.clear();
        if look == Look::Check {
            // Asked for again, so ask everything again.
            self.skipped.clear();
            self.searched = false;
        }
        self.next = Some(Task::Analyze(Box::new(opt)));
        self.turn(Stage::Look(look));
    }

    fn save(&mut self, tests: bool) {
        let id = string(&self.report()["report_id"]).to_owned();
        self.tested = tests;
        self.testing = false;
        self.sifting = false;
        self.next = Some(Task::Save {
            id,
            numbers: self.numbers(),
            tests,
        });
        self.turn(Stage::Save);
    }

    fn leave(&mut self) {
        if let Some(worker) = &self.worker {
            worker.run.cancel();
        }
        self.next = None;
        self.quit = true;
    }
    /// The report to open in the Inspector, unless a save used it up.
    pub fn handover(&self) -> Option<String> {
        let id = string(&self.report()["report_id"]);
        let used = self.saves.iter().any(|s| s.id == id);
        (!id.is_empty() && !used).then(|| id.to_owned())
    }
    pub fn over(&self) -> bool {
        self.quit && self.worker.is_none()
    }

    pub fn tick(&mut self) -> bool {
        let mut dirty = false;
        if self.worker.is_none() {
            let Some(task) = self.next.take() else {
                return false;
            };
            let base = match &self.data {
                Some(data) if !matches!(task, Task::Analyze(_)) => data.root.clone(),
                _ => self.start.clone(),
            };
            match Worker::start(base, task) {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => self.stuck("BorrowMap could not start", &e),
            }
            dirty = true;
        }
        let Some(worker) = &mut self.worker else {
            return dirty;
        };
        for event in worker.events.try_iter() {
            dirty = true;
            match event {
                runner::Event::Warning(s) => self.warning = s,
                runner::Event::First(c) => self.first = Some(c),
                runner::Event::Found(n) => self.found = n,
                runner::Event::Sifting => self.sifting = true,
                _ => {}
            }
        }
        let tests = worker.run.progress().is_some_and(|s| s.unit == "tests");
        dirty |= tests && !self.testing;
        self.testing |= tests;
        let Some(result) = worker.poll() else {
            return dirty;
        };
        let stopped = worker.run.cancelled();
        self.worker = None;
        // A save can end before it sees a request to stop. Never forget a
        // write. Any other result gives way to what was asked for since.
        let wrote = matches!(result, Ok(Outcome::Saved(_)));
        if wrote || (!self.quit && self.next.is_none()) {
            self.next = None;
            self.finish(result, stopped);
        }
        if self.quit {
            self.next = None;
        }
        true
    }

    fn finish(&mut self, result: Result<Outcome>, stopped: bool) {
        match result {
            Ok(Outcome::Loaded(p)) => self.loaded(p.view),
            Ok(Outcome::Saved(receipt)) => self.saved(receipt),
            Ok(Outcome::Reverted) => {
                self.saves.pop();
                self.undoable = false;
                self.cards.clear();
                self.small.clear();
                self.left_out.clear();
                self.data = None;
                self.compiles = None;
                self.searched = false;
                self.undone = true;
                self.turn(Stage::Done);
            }
            Ok(Outcome::Invalidated(_)) if self.stage == Stage::Save && !self.restarted => {
                // The answer was for code that is gone. Look at the new code
                // instead of asking for that. A second time in a row has
                // another reason, so show it.
                self.look(Look::Check);
                self.restarted = true;
                self.notice =
                    "Your files changed, so nothing was saved. This is a new check.".into();
            }
            Ok(Outcome::Invalidated(reason)) => {
                self.stuck("Your files changed, so nothing was saved", &reason)
            }
            Ok(_) => self.turn(Stage::Done),
            Err(_) if stopped && self.stage == Stage::Save => {
                for card in &mut self.cards {
                    if matches!(card.reply, Some(Reply::Fix(_))) {
                        card.reply = None;
                    }
                }
                self.notice = "Stopped. Nothing was saved.".into();
                self.proceed();
            }
            Err(_) if stopped => self.turn(Stage::Done),
            Err(error) => self.refused(&error),
        }
    }

    fn refused(&mut self, error: &str) {
        match self.stage {
            // An audit was asked for, but the code has errors. Fix them first.
            Stage::Look(Look::Ideas) if error.starts_with("Audit requires") => {
                self.look(Look::Check)
            }
            // The check itself passed. Only the optional part failed.
            Stage::Look(Look::Ideas) if self.compiles == Some(true) => {
                self.searched = true;
                let reason = error.lines().next().unwrap_or_default();
                self.left_out = vec![format!("The search for ideas stopped: {reason}")];
                self.turn(Stage::Done);
            }
            Stage::Save => self.stuck("Nothing was saved", error),
            Stage::Undo => self.stuck("BorrowMap could not undo this", error),
            _ => self.stuck("BorrowMap could not check this project", error),
        }
    }
    fn stuck(&mut self, title: &str, reason: &str) {
        self.failed = matches!(self.stage, Stage::Look(_)) && self.saves.is_empty();
        self.turn(Stage::Stuck {
            title: title.into(),
            lines: reason.lines().map(str::to_owned).collect(),
        });
    }

    fn loaded(&mut self, view: Snapshot) {
        let ideas = view.report["audit"] == true;
        let compiles = view.report["ok"] == true;
        self.compiles = Some(compiles);
        self.failed = false;
        if let Some(name) = view.root.file_name() {
            self.project = name.to_string_lossy().into_owned();
        }
        (self.cards, self.small) = if ideas {
            self.searched = true;
            cards::ideas(&view.report)
        } else {
            (cards::problems(&view.report, &self.skipped), vec![])
        };
        self.at = 0;
        self.data = Some(view);
        self.failing.clear();
        if compiles && !ideas && self.saves.is_empty() && !self.opt.only_check {
            // The second half of one check. What there is to say stays.
            let notice = std::mem::take(&mut self.notice);
            self.look(Look::Ideas);
            self.notice = notice;
        } else {
            self.proceed();
        }
    }

    fn saved(&mut self, receipt: Receipt) {
        self.restarted = false;
        let ideas = self.ideas();
        let report = self.report();
        let named = |n: usize| {
            self.cards
                .iter()
                .find(|c| c.reply == Some(Reply::Fix(n)))
                .map(|c| words::fix(&report["cases"][c.case], c.fix(report)))
        };
        let proof = &receipt.proof;
        let done = !receipt.written.is_empty();
        if done {
            let waits = proof["remaining"].as_u64().unwrap_or(0) > 0;
            let tests = match words::tests(&proof["tests"]) {
                _ if waits => "Your tests can run once the rest is fixed too.".into(),
                _ if !self.tested && !self.failing.is_empty() => {
                    let verb = if self.failing.len() == 1 {
                        "fails"
                    } else {
                        "fail"
                    };
                    let n = count(self.failing.len(), "test", "tests");
                    format!("{n} still {verb}: {}.", self.failing.join(", "))
                }
                s if s.is_empty() => "Your tests did not run.".into(),
                s => format!("{s}."),
            };
            let save = Saved {
                id: string(&report["report_id"]).to_owned(),
                fixes: receipt.written.iter().filter_map(|n| named(*n)).collect(),
                files: receipt.files.clone(),
                tests,
                waits,
            };
            self.left_out = receipt
                .held
                .iter()
                .filter_map(|h| Some((named(h.number)?, h.why)))
                .map(|(name, why)| format!("{name}: {}", reason(why)))
                .collect();
            let open = |c: &&Card| matches!(c.reply, Some(Reply::Skip | Reply::Before));
            self.skipped = self
                .cards
                .iter()
                .filter(open)
                .map(|c| c.key.clone())
                .collect();
            self.saves.push(save);
            self.undoable = true;
            // A save uses the report up. What it left needs a new check.
            self.cards.clear();
            self.small.clear();
            if ideas || (!waits && receipt.held.is_empty()) {
                self.compiles = Some(true);
                self.turn(Stage::Done);
            } else {
                self.compiles = None;
                self.look(Look::Again);
            }
            return;
        }
        if ideas {
            // An idea is optional. Drop it instead of asking what to do.
            self.left_out = receipt
                .held
                .iter()
                .filter_map(|h| Some(format!("{}: {}", named(h.number)?, reason(h.why))))
                .collect();
            self.cards.clear();
            return self.turn(Stage::Done);
        }
        let Some(held) = receipt.held.last() else {
            return self.stuck("Nothing was saved", "No fix was left to write.");
        };
        let tests = &held.proof["tests"];
        match held.why {
            Why::Clash => {
                for card in &mut self.cards {
                    if matches!(card.reply, Some(Reply::Fix(_))) {
                        card.reply = None;
                        card.drop_pick();
                    }
                }
                self.notice = "That fix did not work here after all.".into();
                self.proceed();
            }
            Why::Tests | Why::Together => {
                let failed = list(&tests["new_failure_details"]);
                let names: Vec<_> = failed
                    .iter()
                    .map(|t| string(&t["name"]).to_owned())
                    .collect();
                let unsure = failed.iter().any(|t| t["baseline_passed"] != true);
                let again = !names.is_empty() && self.failing == names;
                self.failing.clone_from(&names);
                self.turn(Stage::Failing {
                    names,
                    unsure,
                    again,
                });
            }
            Why::Unfinished => {
                let reason = match list(&tests["errors"]).first() {
                    Some(error) => string(error).to_owned(),
                    None => words::tests(tests) + ".",
                };
                self.turn(Stage::Untested(reason));
            }
        }
    }

    pub fn status(&self) -> i32 {
        if self.halted {
            130
        } else if self.failed {
            2
        } else if self.compiles == Some(true) {
            0
        } else if self.open().next().is_some() {
            1
        } else if !self.others().is_empty() {
            3
        } else if self.compiles.is_none() && !self.undone {
            130
        } else {
            0
        }
    }

    /// What stays in the shell after the screen is gone.
    pub fn summary(&self) -> Option<String> {
        if self.failed {
            return Some("This project was not checked. Nothing was changed.".into());
        }
        let mut lines = vec![];
        if let Some(tests) = self.tests_line() {
            let n: usize = self.saves.iter().map(|s| s.fixes.len()).sum();
            let mut files: Vec<_> = self.saves.iter().flat_map(|s| &s.files).collect();
            files.sort();
            files.dedup();
            let place = match files[..] {
                [file] => file.clone(),
                _ => format!("{} files", files.len()),
            };
            lines.push(format!(
                "Saved {} in {place}. {tests}",
                count(n, "fix", "fixes")
            ));
        }
        let (open, other) = (self.open().count(), self.others().len());
        if open > 0 {
            let verb = if open == 1 { "is" } else { "are" };
            let problems = count(open, "problem", "problems");
            lines.push(format!("{problems} {verb} still open."));
        }
        if other > 0 {
            let errors = count(other, "other error", "other errors");
            lines.push(format!(
                "Rust reports {errors}. Run cargo check to see more."
            ));
        }
        if lines.is_empty() {
            lines.push(match self.compiles {
                _ if self.undone => "Undone. Your files are as they were.".into(),
                Some(true) => "Your code compiles. Nothing was changed.".into(),
                _ => "Stopped. Nothing was changed.".into(),
            });
        }
        if self.undoable {
            let suffix = args::manifest_suffix(self.opt.manifest.as_deref());
            lines.push(format!(
                "Undo the last save with cargo borrowmap undo{suffix}"
            ));
        }
        Some(lines.join("\n"))
    }
}

fn reason(why: Why) -> &'static str {
    match why {
        Why::Clash => "it changes the same lines as another one",
        Why::Tests => "a test fails with it",
        Why::Together => "a test fails when it is combined with the others",
        Why::Unfinished => "the tests gave no result",
    }
}

/// The patch goes through the terminal to the clipboard.
fn copy(patch: &str) -> String {
    if !menu::safe_copy("patch", patch) {
        return "Not copied. The change contains hidden characters.".into();
    }
    let command = crossterm::clipboard::CopyToClipboard::to_clipboard_from(patch);
    match execute!(io::stdout(), command) {
        Ok(()) => "Copied. If it does not paste, your terminal blocks copying.".into(),
        Err(_) => "This terminal could not copy.".into(),
    }
}

#[cfg(test)]
mod tests;
