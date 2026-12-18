//! Guided review and the inspector use one filtered cursor. Switching views
//! never reloads a report, starts Cargo or selects a patch by display number.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Review {
    Choices,
    Change,
    Inspector,
}

impl App {
    pub fn clean_build(&self) -> bool {
        self.hits.is_empty()
            && self.query.is_empty()
            && self.report()["audit"] != true
            && self.report()["ok"] == true
            && detail::test_warning(self.report()).is_none()
    }

    pub fn can_guide(&self) -> bool {
        self.marks.is_empty()
            && !self.report()["matrix"].is_object()
            && (self.clean_build() || !self.hits.is_empty() || self.consumed.is_some())
    }

    pub fn guided(&self) -> bool {
        self.review != Review::Inspector && self.can_guide()
    }

    // A live filter may temporarily leave only diagnostics without patches.
    // Keep the original mode for Esc, but navigate the list that is visible.
    pub fn showing_change(&self) -> bool {
        self.review == Review::Change && !self.selected().is_null()
    }

    pub fn open_inspector(&mut self) {
        if self.review == Review::Inspector {
            return;
        }
        let patch = self.showing_change();
        self.review = Review::Inspector;
        self.menu = 0;
        self.trail.clear();
        self.cursor.show_patch =
            (patch || self.report()["audit"] == true) && !self.selected().is_null();
        self.cursor.pane = if patch && self.cursor.show_patch {
            Pane::Patch
        } else if self.hits.len() == 1 {
            self.inspector()
        } else {
            Pane::Findings
        };
    }

    pub fn show_choices(&mut self) {
        self.menu = 0;
        self.review = Review::Choices;
        self.cursor.zoom = false;
        self.cursor.pane = Pane::Findings;
        self.trail.clear();
    }

    pub fn open_change(&mut self) {
        if self.selected().is_null() {
            self.shortcut('o');
        } else {
            self.review = Review::Change;
            self.cursor.show_patch = true;
            self.cursor.pane = Pane::Patch;
        }
    }

    // Errors have alternatives for the same problem. Audits have independent
    // suggestions across sites. Always include a specifically inspected attempt,
    // even if the compiler rejected it. Never leak a filtered-out alternative.
    pub fn suggestions(&self) -> Vec<(usize, usize)> {
        let mut rows = vec![];
        let range = if self.current()["kind"] == "audit" && !self.selected().is_null() {
            0..self.hits.len()
        } else {
            self.cursor.row..self.cursor.row + 1
        };
        for row in range {
            let Some(hit) = self.hits.get(row) else {
                continue;
            };
            let fixes = &item(self.report(), hit.index)["fixes"];
            for &fix in &hit.fixes {
                if fixes[fix]["check"] == "ok" || (row == self.cursor.row && fix == self.cursor.fix)
                {
                    rows.push((row, fix));
                }
            }
        }
        rows
    }

    pub fn position(&self, rows: &[(usize, usize)]) -> usize {
        rows.iter()
            .position(|&pair| pair == (self.cursor.row, self.cursor.fix))
            .unwrap_or_default()
    }

    fn move_choice(&mut self, by: isize) {
        let rows = self.suggestions();
        let pos = self.position(&rows);
        let next = pos
            .saturating_add_signed(by)
            .min(rows.len().saturating_sub(1));
        if let Some(&(row, fix)) = rows.get(next) {
            if row != self.cursor.row {
                self.choose_row(row);
            }
            self.choose_fix(fix);
        }
    }

    // Dialogs, text input and modifier checks have already taken precedence.
    // Return false for the existing scroll and shortcut handlers.
    pub fn guided_key(&mut self, key: Key) -> bool {
        if !self.guided() {
            return false;
        }
        match key {
            Key::Tab | Key::BackTab => self.open_inspector(),
            Key::Char('T') if !self.report()["tests"].is_object() => self.shortcut('t'),
            Key::Enter if self.consumed.is_some() => self.shortcut('r'),
            // Share the result menu's arrow and Enter handling with the inspector.
            _ if self.clean_build() && self.consumed.is_none() => return false,
            // Never move a hidden selection behind a result or receipt.
            _ if self.hits.is_empty() || self.consumed.is_some() => {
                return match key {
                    Key::Char('j' | 'k') => true,
                    Key::Char(_) => false,
                    _ => true,
                }
            }
            _ if self.showing_change() => return false,
            Key::Enter => self.open_change(),
            Key::Up | Key::Char('k') => self.move_choice(-1),
            Key::Down | Key::Char('j') => self.move_choice(1),
            Key::PageDown => self.move_choice(self.page as isize),
            Key::PageUp => self.move_choice(-(self.page as isize)),
            Key::Home => self.move_choice(-isize::MAX),
            Key::End => self.move_choice(isize::MAX),
            Key::Left | Key::Right if self.hits.len() > 1 => {
                let by = if key == Key::Left { -1 } else { 1 };
                let row = self
                    .cursor
                    .row
                    .saturating_add_signed(by)
                    .min(self.hits.len() - 1);
                if row != self.cursor.row {
                    self.show_choices();
                    self.choose_row(row);
                }
            }
            Key::Left | Key::Right => self.move_choice(if key == Key::Left { -1 } else { 1 }),
            _ => return false,
        }
        true
    }
}
