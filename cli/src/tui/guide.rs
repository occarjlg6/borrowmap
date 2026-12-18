//! An overlay with its own cursor. No report navigation, watch refresh,
//! pasted commands, test starts or edit confirmation while it owns input.
use super::*;
use crate::guide::{book, find};

#[derive(PartialEq, Eq)]
pub(super) enum Mode {
    Read,
    Contents,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub topic: usize,
    pub block: Option<usize>,
}
impl Hit {
    pub fn text(&self) -> &'static str {
        let topic = &book()[self.topic];
        self.block.map_or(&topic.title, |i| &topic.blocks[i].text)
    }
}

pub(super) struct Reader {
    pub mode: Mode,
    pub topic: usize,
    pub cursor: usize,
    pub offset: usize,
    pub page: usize,
    pub jump: Option<usize>,
    pub query: String,
    pub results: Vec<Hit>,
    pub current: Option<usize>,
    pub notice: String,
    browser: Option<std::thread::JoinHandle<Result<()>>>,
}

fn context(app: &App) -> &'static str {
    match &app.dialog {
        Some(Dialog::Tests { .. }) => return "Decide which tests can run",
        Some(Dialog::Why { .. }) if app.selected()["permission"] == "review-only" => {
            return "Why is this review only?"
        }
        Some(Dialog::Why { .. }) => return "What can I apply?",
        Some(Dialog::Consent(o)) if o.audit => return "Audit a clean build",
        Some(Dialog::Consent(_)) => return "Match your Cargo check",
        Some(Dialog::Watch) => return "Find the next action",
        Some(Dialog::Storage { .. }) => return "Manage disk use",
        Some(Dialog::Confirm(p)) if matches!(p.commit, Task::Undo { .. }) => {
            return "Undo an apply"
        }
        Some(Dialog::Confirm(_)) if app.marks.len() > 1 => return "Combine independent fixes",
        Some(Dialog::Confirm(_)) => return "Apply, undo and refresh",
        Some(Dialog::Info { title, .. })
            if title.contains("workspace") || title.contains("Workspace") =>
        {
            return "Match your Cargo check"
        }
        Some(Dialog::Info { title, .. }) if title.contains("test") || title.contains("Test") => {
            return "Test the behavior"
        }
        Some(Dialog::Info { title, .. }) if title.contains("HTML") => return "Browser controls",
        _ => {}
    }
    if app.report()["application"].is_object() || app.consumed.is_some() {
        return "Keep the right report";
    }
    if app.selected()["permission"] == "review-only" || app.selected()["review_id"].is_string() {
        return "Why is this review only?";
    }
    if !app.query.is_empty() {
        return "Search, filters and saved views";
    }
    if app.report()["matrix"].is_object() {
        return "Compare feature builds";
    }
    if app.opt.audit {
        return "Audit a clean build";
    }
    if detail::test_warning(app.report()).is_some() {
        return "Test the behavior";
    }
    if app.cursor.pane == Pane::Source {
        return "Find an error code";
    }
    if !app.selected().is_null() {
        return "What can I apply?";
    }
    "Find the next action"
}

impl Reader {
    pub fn new(app: &App) -> Self {
        let topic = find(context(app));
        Self {
            topic,
            mode: Mode::Read,
            cursor: topic,
            offset: 0,
            page: 8,
            jump: None,
            query: String::new(),
            results: vec![],
            current: None,
            notice: String::new(),
            browser: None,
        }
    }

    fn search(&mut self) {
        self.cursor = 0;
        self.current = None;
        self.results.clear();
        let needle = self.query.trim().to_lowercase();
        if needle.is_empty() {
            return;
        }
        for (topic, t) in book().iter().enumerate() {
            if t.title.to_lowercase().contains(&needle) {
                self.results.push(Hit { topic, block: None });
            }
            for (i, b) in t.blocks.iter().enumerate() {
                if b.text.to_lowercase().contains(&needle) {
                    self.results.push(Hit {
                        topic,
                        block: Some(i),
                    });
                }
            }
        }
        // Keep document order within each group. A lookup for a specific
        // flag should lead to its definition, even when it occurs earlier
        // in a shell completion example.
        self.results.sort_by_cached_key(|hit| {
            let topic = &book()[hit.topic];
            let title = topic.title.to_lowercase();
            let help = title.strip_prefix("help · ");
            if hit.block.is_none()
                && (title == needle
                    || help.is_some_and(|s| s.split(" and ").any(|word| word == needle)))
            {
                0
            } else if topic.reference
                && needle.starts_with('-')
                && hit
                    .text()
                    .lines()
                    .any(|line| line.split_whitespace().next() == Some(&needle))
            {
                1
            } else if hit.block.is_none() {
                2
            } else {
                3
            }
        });
    }

    fn show(&mut self, hit: Hit) {
        self.mode = Mode::Read;
        self.topic = hit.topic;
        self.offset = 0;
        self.jump = hit.block;
    }
    fn select_result(&mut self, index: usize) {
        if let Some(&hit) = self.results.get(index) {
            self.current = Some(index);
            self.show(hit);
        }
    }

    pub fn paste(&mut self, input: &str) {
        if self.mode == Mode::Search {
            self.query.extend(
                input
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(160usize.saturating_sub(self.query.chars().count())),
            );
            self.search();
        }
    }

    pub fn poll(&mut self) -> bool {
        if !self.browser.as_ref().is_some_and(|job| job.is_finished()) {
            return false;
        }
        let result = self.browser.take().unwrap().join();
        self.notice = if matches!(result, Ok(Ok(()))) {
            "Browser requested · offline guide".into()
        } else {
            "Browser unavailable · keep reading here".into()
        };
        true
    }

    /// Return true only when the reader itself should close.
    pub fn input(&mut self, k: KeyEvent, root: &Path) -> bool {
        self.notice.clear();
        if k.code == Key::Esc {
            if self.mode == Mode::Read {
                return true;
            }
            self.mode = Mode::Read;
            return false;
        }
        if k.modifiers.contains(Mods::CONTROL)
            && k.code == Key::Char('u')
            && self.mode == Mode::Search
        {
            self.query.clear();
            self.search();
            return false;
        }
        if k.modifiers
            .intersects(Mods::CONTROL | Mods::ALT | Mods::SUPER)
        {
            return false;
        }
        if self.mode == Mode::Search {
            match k.code {
                Key::Char(c) => {
                    self.paste(&c.to_string());
                    return false;
                }
                Key::Backspace => {
                    self.query.pop();
                    self.search();
                    return false;
                }
                Key::Enter => {
                    self.select_result(self.cursor);
                    return false;
                }
                _ => {}
            }
        }
        let count = match self.mode {
            Mode::Read => usize::MAX,
            Mode::Contents => book().len(),
            Mode::Search => self.results.len(),
        };
        let pos = if self.mode == Mode::Read {
            &mut self.offset
        } else {
            &mut self.cursor
        };
        match k.code {
            Key::Char('q' | 'H') => return true,
            Key::Tab | Key::BackTab => {
                if self.mode == Mode::Contents {
                    self.mode = Mode::Read
                } else {
                    self.cursor = self.topic;
                    self.mode = Mode::Contents;
                }
            }
            Key::Char('/' | 'F') => {
                self.mode = Mode::Search;
                self.query.clear();
                self.search();
            }
            Key::Enter if self.mode == Mode::Contents => {
                self.current = None;
                self.show(Hit {
                    topic: self.cursor,
                    block: None,
                });
            }
            Key::Down | Key::Char('j') => *pos = pos.saturating_add(1).min(count.saturating_sub(1)),
            Key::Up | Key::Char('k') => *pos = pos.saturating_sub(1),
            Key::PageDown => *pos = pos.saturating_add(self.page).min(count.saturating_sub(1)),
            Key::PageUp => *pos = pos.saturating_sub(self.page),
            Key::Home => *pos = 0,
            Key::End => *pos = count.saturating_sub(1),
            Key::Right | Key::Left if self.mode == Mode::Read => {
                let delta = if k.code == Key::Right { 1 } else { -1 };
                let topic = self
                    .topic
                    .saturating_add_signed(delta)
                    .min(book().len() - 1);
                self.current = None;
                self.show(Hit { topic, block: None });
            }
            Key::Char('n' | 'N') if !self.results.is_empty() && self.mode == Mode::Read => {
                let n = self.results.len();
                let next = if k.code == Key::Char('n') {
                    self.current.map_or(0, |i| (i + 1) % n)
                } else {
                    self.current.map_or(n - 1, |i| (i + n - 1) % n)
                };
                self.select_result(next);
            }
            Key::Char('b') if self.mode == Mode::Read && self.browser.is_none() => {
                let root = root.to_owned();
                match std::thread::Builder::new()
                    .name("borrowmap-guide".into())
                    .spawn(move || crate::guide::browser(&root))
                {
                    Ok(job) => {
                        self.browser = Some(job);
                        self.notice = "Opening offline guide…".into();
                    }
                    Err(_) => self.notice = "Browser unavailable · keep reading here".into(),
                }
            }
            _ => {}
        }
        false
    }
}
