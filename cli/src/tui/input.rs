use super::*;

fn ctrl(key: KeyEvent, ch: char) -> bool {
    key.code == Key::Char(ch) && key.modifiers == Mods::CONTROL
}
fn step(cur: usize, by: isize, len: usize) -> usize {
    cur.saturating_add_signed(by).min(len.saturating_sub(1))
}

impl App {
    pub fn input(&mut self, k: KeyEvent) {
        // Some terminals encode printable AltGr keys as Ctrl+Alt. In a text
        // field they are characters, never commands or confirmations.
        if k.modifiers.contains(Mods::CONTROL | Mods::ALT) {
            if let Key::Char(c) = k.code {
                self.paste(&c.to_string());
            }
            return;
        }
        if self.reader.is_some() {
            if ctrl(k, 'c') {
                self.reader = None;
                if let Some(worker) = &self.worker {
                    worker.run.cancel();
                }
            } else if !self.too_small || matches!(k.code, Key::Esc | Key::Char('q')) {
                let root = self.root().to_owned();
                if self
                    .reader
                    .as_mut()
                    .is_some_and(|reader| reader.input(k, &root))
                {
                    self.reader = None;
                }
            }
            return;
        }
        if ctrl(k, 'c') {
            if let Some(worker) = &self.worker {
                worker.run.cancel();
                self.phase = "Stopping…".into();
            } else if self.dialog.is_some() {
                self.escape();
            } else {
                self.quit = true;
                self.status = 130;
            }
            return;
        }
        if k.code == Key::Esc {
            self.escape();
            return;
        }
        if self.too_small {
            if k.code == Key::Char('q') {
                self.shortcut('q');
            }
            return;
        }
        if k.code == Key::Char('H')
            && !k
                .modifiers
                .intersects(Mods::ALT | Mods::CONTROL | Mods::SUPER)
            && !matches!(self.dialog, Some(Dialog::Input(_)))
        {
            self.shortcut('H');
            return;
        }
        if self.help {
            if matches!(k.code, Key::Char('q' | '?' | 'L') | Key::Enter) {
                self.help = false;
                self.offset = 0;
            } else {
                self.scroll_sheet(k);
            }
            return;
        }
        if self.dialog.is_some() {
            self.modal(k);
            return;
        }
        if ctrl(k, 'p') {
            self.prompt(Prompt::Commands);
            return;
        }
        if k.modifiers
            .intersects(Mods::CONTROL | Mods::ALT | Mods::SUPER)
        {
            return;
        }
        self.note.clear();
        // With nothing to review, the arrows walk the menu of next steps.
        let actions = self.actions();
        if let Some(last) = actions.len().checked_sub(1) {
            self.menu = self.menu.min(last);
            match k.code {
                Key::Up | Key::Char('k') => self.menu = self.menu.saturating_sub(1),
                Key::Down | Key::Char('j') => self.menu = (self.menu + 1).min(last),
                Key::Home | Key::PageUp => self.menu = 0,
                Key::End | Key::PageDown => self.menu = last,
                Key::Enter => match actions[self.menu].key {
                    state::ESC => self.escape(),
                    // Choosing a row and pressing Enter is the confirmation.
                    key @ ('r' | 'x') => self.verify(key, true),
                    key => self.shortcut(key),
                },
                Key::Char(c) => self.shortcut(c),
                _ => {}
            }
            return;
        }
        match k.code {
            Key::Tab | Key::BackTab => self.focus(if self.cursor.pane == Pane::Findings {
                self.inspector()
            } else {
                Pane::Findings
            }),
            Key::Enter => match self.cursor.pane {
                Pane::Findings => self.focus(self.inspector()),
                Pane::Source if self.selected().is_null() => self.shortcut('o'),
                Pane::Fixes | Pane::Source if !self.cursor.show_patch => self.focus(Pane::Patch),
                _ => self.forward(),
            },
            Key::Up | Key::Char('k') => self.move_by(-1),
            Key::Down | Key::Char('j') => self.move_by(1),
            Key::PageDown => self.move_by(self.page as isize),
            Key::PageUp => self.move_by(-(self.page as isize)),
            Key::Home => self.move_by(-isize::MAX),
            Key::End => self.move_by(isize::MAX),
            Key::Left | Key::Right => {
                let right = k.code == Key::Right;
                if matches!(self.cursor.pane, Pane::Patch | Pane::Source) {
                    let x = &mut self.cursor.x[self.cursor.pane as usize];
                    *x =
                        (*x).min(self.viewport.1)
                            .saturating_add_signed(if right { 8 } else { -8 });
                    self.wrap = false;
                } else {
                    self.next_fix(if right { 1 } else { -1 });
                }
            }
            Key::Char(c) => self.shortcut(c),
            _ => {}
        }
    }

    /// The step after reading a fix: preview it, or learn why it has to be
    /// done by hand. Nothing is written before the preview is confirmed.
    fn forward(&mut self) {
        if self.apply_reason().is_none() {
            self.apply();
        } else {
            self.shortcut('e');
        }
    }

    fn move_by(&mut self, by: isize) {
        if self.hits.is_empty() {
            return;
        }
        match self.cursor.pane {
            Pane::Findings => {
                let row = step(self.cursor.row, by, self.hits.len());
                if row != self.cursor.row {
                    self.choose_row(row);
                }
            }
            Pane::Fixes => self.next_fix(by),
            pane => {
                let pos = &mut self.cursor.scroll[pane as usize];
                *pos = Some(self.viewport.0.saturating_add_signed(by));
            }
        }
    }
    fn next_fix(&mut self, by: isize) {
        let choices = self.matches();
        let pos = choices
            .iter()
            .position(|i| *i == self.cursor.fix)
            .unwrap_or_default();
        if let Some(&next) = choices.get(step(pos, by, choices.len())) {
            self.choose_fix(next);
        }
    }
    fn skip(&mut self, forward: bool) {
        let source = !self.cursor.show_patch || self.selected().is_null();
        self.focus(if source { Pane::Source } else { Pane::Patch });
        if let Some(pos) = draw::jump(self, source, forward) {
            self.cursor.scroll[self.cursor.pane as usize] = Some(pos);
        }
    }
    fn escape(&mut self) {
        if self.help {
            self.help = false;
            self.offset = 0;
            return;
        }
        if self.dialog.is_some() {
            if let Some((p, field, offset)) = self.parent.take() {
                self.prompt(p);
                self.field = field;
                self.offset = offset;
                return;
            }
            if let Some((old, cursor)) = self.previous.take() {
                let _ = self.search(&old);
                self.cursor = cursor;
                self.note.clear();
            }
            if matches!(self.dialog, Some(Dialog::Input(Prompt::Values(_)))) {
                self.prompt(Prompt::Fields);
            } else if matches!(&self.dialog, Some(Dialog::Input(Prompt::Explore(l))) if l.tests) {
                // The list of tests was opened from the Tests dialog.
                self.tests();
            } else {
                self.close();
            }
        } else if self.cursor.zoom {
            self.cursor.zoom = false;
        } else if !self.hits.is_empty() && self.cursor.pane != Pane::Findings {
            let (last, patch) = self
                .trail
                .pop()
                .unwrap_or((Pane::Findings, self.cursor.show_patch));
            if last != Pane::Findings {
                self.cursor.show_patch = patch && !self.selected().is_null();
            }
            self.cursor.pane = match last {
                Pane::Fixes => self.inspector(),
                Pane::Patch if self.selected().is_null() => Pane::Source,
                pane => pane,
            };
        } else if !self.query.is_empty() {
            let _ = self.search("");
            self.note = "Filters cleared.".into();
        } else if let Some(w) = &self.worker {
            w.run.cancel();
        } else {
            self.cursor.pane = Pane::Findings;
            self.note = "q quits   L shows shortcuts".into();
        }
    }
    fn scroll_sheet(&mut self, k: KeyEvent) {
        self.offset = match k.code {
            Key::Char('j') | Key::Down => self.offset.saturating_add(1),
            Key::Char('k') | Key::Up => self.offset.saturating_sub(1),
            Key::PageUp => self.offset.saturating_sub(self.page),
            Key::PageDown => self.offset.saturating_add(self.page),
            Key::Home => 0,
            Key::End => usize::MAX,
            _ => self.offset,
        };
        match k.code {
            Key::Left => self.dx = self.dx.saturating_sub(8),
            Key::Right => self.dx = self.dx.saturating_add(8),
            _ => {}
        }
    }

    fn modal(&mut self, k: KeyEvent) {
        match self.dialog.as_mut().unwrap() {
            Dialog::Input(_) => self.text_key(k),
            Dialog::Info { .. } => {
                if matches!(k.code, Key::Enter | Key::Char('q')) {
                    self.escape();
                } else {
                    self.scroll_sheet(k);
                }
            }
            Dialog::Compare { .. } => self.compare_key(k),
            Dialog::Why { more } => {
                let plain = k.modifiers.is_empty() || k.modifiers == Mods::SHIFT;
                match k.code {
                    Key::Char('m') | Key::Tab if plain => {
                        *more = !*more;
                        self.offset = 0;
                    }
                    // The answer names these keys, so they work from here.
                    Key::Char(c @ ('a' | 'y' | 't' | 'T' | 'd' | 'r' | 'u' | 'o')) if plain => {
                        self.close();
                        self.shortcut(c);
                    }
                    Key::Enter | Key::Char('q' | 'e') => self.escape(),
                    // The answer follows the selection to the other fixes.
                    Key::Left | Key::Right => {
                        self.next_fix(if k.code == Key::Right { 1 } else { -1 });
                        self.offset = 0;
                    }
                    _ => self.scroll_sheet(k),
                }
            }
            Dialog::Tests { opt, options } => {
                let plain = k.modifiers.is_empty() || k.modifiers == Mods::SHIFT;
                match k.code {
                    Key::Char('o') if plain => {
                        *options = !*options;
                        opt.tests = true;
                        opt.no_tests = false;
                        self.offset = 0;
                    }
                    Key::Tab if *options => {
                        use args::TestScope::*;
                        self.offset = 0;
                        opt.test_scope = match opt.test_scope {
                            Selected => Affected,
                            Affected => Workspace,
                            Workspace => Selected,
                        };
                    }
                    Key::Char('i') if *options && plain => {
                        self.offset = 0;
                        opt.unit_only = !opt.unit_only;
                    }
                    Key::Char('y') if *options && k.modifiers.is_empty() => {
                        let next = opt.clone();
                        self.set_tests(true, Some(*next));
                    }
                    Key::Char('t' | 'T') if !*options && plain => {
                        let on = !self.tests_on;
                        self.set_tests(on, None);
                    }
                    Key::Enter if !*options => self.test_browser(),
                    Key::Char('q' | 'n') => self.close(),
                    _ => self.scroll_sheet(k),
                }
            }
            Dialog::Storage { usage, confirm } => {
                if matches!(k.code, Key::Char('n' | 'q')) {
                    self.close();
                } else if let Some(permit) = usage
                    .permit
                    .filter(|_| k.modifiers.is_empty() && k.code == Key::Char('y') && *confirm)
                {
                    self.start_job(Task::Storage {
                        limit: self.opt.limit(),
                        confirm: Some(permit),
                    });
                } else if usage.permit.is_some()
                    && k.code == Key::Char('c')
                    && k.modifiers.is_empty()
                {
                    *confirm = true;
                    self.offset = 0;
                } else {
                    self.scroll_sheet(k);
                }
            }
            Dialog::Watch | Dialog::Consent(_)
                if k.code == Key::Char('Y')
                    && (k.modifiers.is_empty() || k.modifiers == Mods::SHIFT) =>
            {
                self.accept(true)
            }
            Dialog::Watch => {
                if k.code == Key::Char('y') && k.modifiers.is_empty() {
                    self.accept(false);
                } else if matches!(k.code, Key::Char('q' | 'n')) {
                    self.close();
                } else {
                    self.scroll_sheet(k);
                }
            }
            Dialog::Consent(_) => {
                if k.code == Key::Char('y') && k.modifiers.is_empty() {
                    self.accept(false);
                } else if matches!(k.code, Key::Char('q' | 'n')) {
                    self.close();
                } else {
                    self.scroll_sheet(k);
                }
            }
            Dialog::Confirm(preview) => {
                let numeric = !preview.required.is_empty();
                let confirmed = if numeric {
                    if let Key::Char(c) = k.code {
                        if (c.is_ascii_digit() || c == ' ') && self.field.len() < 128 {
                            self.invalid.clear();
                            self.field.push(c);
                        }
                    } else if k.code == Key::Backspace {
                        self.invalid.clear();
                        self.field.pop();
                    }
                    if k.code == Key::Enter && self.field != preview.required {
                        self.invalid = "The numbers must match the preview exactly.".into();
                    }
                    k.code == Key::Enter && self.field == preview.required
                } else {
                    k.code == Key::Char('y') && k.modifiers.is_empty()
                };
                if confirmed {
                    if let Some(Dialog::Confirm(p)) = self.dialog.take() {
                        self.start_job(p.commit);
                    }
                } else if matches!(k.code, Key::Char('q' | 'n')) {
                    self.close();
                } else if !numeric || !matches!(k.code, Key::Char(_)) {
                    self.scroll_sheet(k);
                }
            }
        }
    }
    fn compare_key(&mut self, k: KeyEvent) {
        let alts = self.matches().to_owned();
        let Some(Dialog::Compare {
            left,
            right,
            second,
            all,
        }) = &mut self.dialog
        else {
            return;
        };
        match k.code {
            Key::Char('q' | 'd') => self.close(),
            Key::Left => *second = false,
            Key::Right => *second = true,
            Key::Tab | Key::BackTab => *second = !*second,
            Key::Char('=' | 'v') => *all = !*all,
            Key::Enter => {
                let fix = if *second { *right } else { *left };
                self.choose_fix(fix);
                self.close();
                self.focus(Pane::Fixes);
            }
            Key::Up | Key::Down | Key::Char('j' | 'k') if alts.len() > 2 => {
                let (curr, other) = if *second {
                    (right, *left)
                } else {
                    (left, *right)
                };
                let at = alts.iter().position(|i| i == curr).unwrap_or(0);
                let delta = if matches!(k.code, Key::Down | Key::Char('j')) {
                    1
                } else {
                    alts.len() - 1
                };
                for n in 1..=alts.len() {
                    let next = alts[(at + n * delta) % alts.len()];
                    if next != other {
                        *curr = next;
                        break;
                    }
                }
            }
            _ => self.scroll_sheet(k),
        }
    }
    pub fn paste(&mut self, text: &str) {
        if self.too_small {
            return;
        }
        if let Some(reader) = &mut self.reader {
            reader.paste(text);
            return;
        }
        // Bracketed paste never becomes a sequence of action keys.
        if matches!(self.dialog, Some(Dialog::Input(_))) {
            for c in text.chars().filter(|c| !c.is_control()) {
                if self.field.len() >= 2048 {
                    break;
                }
                self.field.push(c);
            }
            self.edited();
        }
    }
    fn edited(&mut self) {
        self.picking = false;
        self.invalid.clear();
        self.offset = 0;
        if matches!(self.dialog, Some(Dialog::Input(Prompt::Query))) {
            if let Err(e) = self.search(&self.field.clone()) {
                self.invalid = e;
            }
        }
    }
    fn insert_suggestion(&mut self, choice: &str) {
        let start = filter::last_start(&self.field);
        self.field
            .truncate(start + usize::from(self.field[start..].starts_with('-')));
        self.field.push_str(choice);
        if !choice.ends_with(':') {
            self.field.push(' ');
        }
        self.edited();
    }

    fn text_key(&mut self, k: KeyEvent) {
        let query = matches!(self.dialog, Some(Dialog::Input(Prompt::Query)));
        if matches!(self.dialog, Some(Dialog::Input(Prompt::Views)))
            && (ctrl(k, 'd') || ctrl(k, 'r'))
        {
            if let Some((name, _)) = self.choices(&Prompt::Views).get(self.offset) {
                if self.stored.local.contains_key(name) {
                    if ctrl(k, 'r') {
                        self.prompt(Prompt::Rename(name.clone()));
                        self.field = name.clone();
                    } else {
                        let root = self.root().to_owned();
                        match self.stored.update(&root, Some(name), None) {
                            Ok(()) => {
                                self.offset = 0;
                                self.note = "Local view removed.".into();
                            }
                            Err(e) => self.invalid = e,
                        }
                    }
                } else {
                    self.invalid = "Built-in views cannot be changed.".into();
                }
            }
            return;
        }
        if k.code == Key::Enter
            || (ctrl(k, 'e') && matches!(self.dialog, Some(Dialog::Input(Prompt::Values(_)))))
        {
            if query && self.choosing_suggestion() {
                if let Some(s) = self.suggest().get(self.offset) {
                    self.insert_suggestion(s);
                    if s.ends_with(':') {
                        return;
                    }
                }
            }
            if query && !self.invalid.is_empty() {
                return;
            }
            self.select_menu(ctrl(k, 'e'));
            return;
        }
        if ctrl(k, 'u') {
            self.field.clear();
        } else if ctrl(k, 'w') {
            self.field
                .truncate(filter::last_start(self.field.trim_end()));
        } else {
            match k.code {
                Key::Char(c)
                    if !c.is_control()
                        && !k
                            .modifiers
                            .intersects(Mods::CONTROL | Mods::ALT | Mods::SUPER)
                        && self.field.len() < 2048 =>
                {
                    self.field.push(c)
                }
                Key::Backspace => {
                    self.field.pop();
                }
                Key::Down | Key::Up | Key::PageDown | Key::PageUp | Key::End | Key::Home => {
                    self.scroll_sheet(k);
                    if query {
                        self.picking = true;
                        self.offset = self.offset.min(self.suggest().len().saturating_sub(1));
                    }
                    return;
                }
                Key::Tab if query => {
                    if let Some(s) = self.suggest().get(self.offset) {
                        self.insert_suggestion(s);
                    }
                    return;
                }
                _ => return,
            }
        }
        self.edited();
    }

    fn mark(&mut self) {
        if let Some(why) = self.reason() {
            self.note = why.into();
            return;
        }
        let Some(chosen) = Target::from(self.selected()) else {
            return;
        };
        if let Some(i) = self.marks.iter().position(|m| m == &chosen) {
            self.marks.remove(i);
        } else {
            if self.marks.len() >= 24 {
                self.note = "Review this batch before marking more changes.".into();
                return;
            }
            if self
                .fixes()
                .iter()
                .filter_map(Target::from)
                .any(|t| self.marks.contains(&t))
            {
                self.note = "Unmark the other fix for this finding first.".into();
                return;
            }
            self.marks.push(chosen);
        }
        self.note = format!(
            "{} marked · m review marked   a preview   C clear marks",
            self.marks.len()
        );
    }
    fn apply(&mut self) {
        if let Some(why) = self.apply_reason() {
            if self.locked().is_some() || self.selected().is_null() {
                self.note = why.to_owned();
            } else {
                self.focus(Pane::Patch);
                // Short enough to stay whole in the narrowest terminal.
                self.note = if detail::by_hand(self.selected()) {
                    "This one is done by hand · e why"
                } else {
                    "Cannot be applied · e why"
                }
                .into();
            }
            return;
        }
        let targets = if self.marks.is_empty() {
            let Some(t) = Target::from(self.selected()) else {
                return;
            };
            vec![t]
        } else {
            self.marks.clone()
        };
        let hidden = targets
            .iter()
            .filter(|t| {
                !self.hits.iter().any(|h| {
                    let c = item(self.report(), h.index);
                    h.fixes
                        .iter()
                        .any(|i| c["fixes"][*i]["patch_id"] == t.patch)
                })
            })
            .count();
        self.start_job(Task::Apply {
            id: self.id(),
            targets,
            hidden,
            confirm: None,
        });
    }
    /// Start the same analysis again (`r`) or the other mode (`x`). `direct`
    /// means the person already chose this from the menu of next steps.
    fn verify(&mut self, key: char, direct: bool) {
        if self.worker.is_some() {
            self.note = "Wait for this run or cancel with Ctrl+C.".into();
            return;
        }
        let mut o = self.next_run();
        if key == 'x' {
            o.audit = !o.audit;
            o.diff = None;
            o.public = false;
            o.matrix = false;
            o.max_configs = None;
            o.max_trials = None;
            o.matrix_timeout = None;
        }
        if self.saved {
            // Previous Cargo arguments may select a different package or
            // execute arbitrary --config overrides. Only reuse user input.
            o.flags.clear();
            o.profile = None;
            o.test_scope = args::TestScope::Selected;
        }
        if self.asks(key, direct) {
            self.ask(Dialog::Consent(Box::new(o)));
        } else {
            self.start_job(Task::Analyze(Box::new(o)));
        }
    }

    /// Whether a new run needs a yes first. A saved report and a set of marks
    /// both lose something to it, and a stray x would replace the findings
    /// on screen. Choosing the row in the menu of next steps is the yes.
    pub(super) fn asks(&self, key: char, direct: bool) -> bool {
        let replaces = key == 'x' && !direct && !self.hits.is_empty();
        self.saved || !self.marks.is_empty() || replaces
    }

    /// Open the one place for tests: what they found and whether they run.
    fn tests(&mut self) {
        let mut o = self.next_run();
        o.tests = true;
        o.no_tests = false;
        self.open(Dialog::Tests {
            opt: Box::new(o),
            options: false,
        });
    }

    /// Record the choice and bring the screen in line with it. Turning tests
    /// off never needs Cargo. Turning them on checks again to collect results.
    fn set_tests(&mut self, on: bool, with: Option<Options>) {
        self.tests_on = on;
        let next = with.unwrap_or_else(|| self.next_run());
        self.close();
        if let Some(worker) = &self.worker {
            if worker.analysis.is_some() {
                // The running analysis has the old setting. Start it over.
                worker.run.cancel();
                self.restart = Some(Box::new(next));
                self.phase = if on {
                    "Starting again with tests…"
                } else {
                    "Starting again without tests…"
                }
                .into();
            } else {
                self.note = if on {
                    "Tests are on from the next check."
                } else {
                    "Tests are off from the next check."
                }
                .into();
            }
            return;
        }
        if !on {
            self.note = "Tests off from the next check".into();
        } else if self.saved || !self.marks.is_empty() {
            self.ask(Dialog::Consent(Box::new(next)));
        } else {
            self.start_job(Task::Analyze(Box::new(next)));
        }
    }
    pub fn shortcut(&mut self, c: char) {
        if c == 'q' {
            self.quit = true;
            if let Some(job) = &self.worker {
                job.run.cancel();
                if !self.follow {
                    self.status = 130;
                }
            }
            return;
        }
        if c == 'H' {
            self.reader = Some(guide::Reader::new(self));
            return;
        }
        if matches!(c, '?' | 'L') {
            self.help = true;
            self.offset = 0;
            return;
        }
        if c == 'W' {
            self.toggle_watch();
            return;
        }
        if matches!(c, 'r' | 'x') {
            self.verify(c, false);
            return;
        }
        if matches!(c, 't' | 'T') {
            self.tests();
            return;
        }
        if c == 'K' {
            self.start_job(Task::Storage {
                limit: self.opt.limit(),
                confirm: None,
            });
            return;
        }
        if c == 'u' {
            if self.data.is_none() {
                match apply::locate(&self.start) {
                    Ok(root) => self.start = root,
                    Err(e) => {
                        self.note = e;
                        return;
                    }
                }
            }
            self.start_job(Task::Undo { confirm: None });
            return;
        }
        if self.data.is_none() {
            self.note = "Waiting for analysis · Ctrl+C cancel   q quit".into();
            return;
        }
        match c {
            '1'..='4' => self.focus(Pane::ALL[c as usize - '1' as usize]),
            's' => self.focus(Pane::Source),
            'p' => self.focus(Pane::Patch),
            'z' => self.cursor.zoom = !self.cursor.zoom,
            'w' => {
                self.wrap = !self.wrap;
                self.cursor.x = [0; 4];
            }
            '|' | 'l' => {
                if self.selected().is_null() {
                    self.note = "No diff for this finding.".into();
                    return;
                }
                self.focus(Pane::Patch);
                if !self.split && self.screen_width < 68 {
                    self.note = "Side by side needs 68 columns.".into();
                } else {
                    self.split = !self.split;
                }
            }
            'c' => {
                self.context = !self.context;
                self.focus(if self.cursor.show_patch {
                    Pane::Patch
                } else {
                    Pane::Source
                });
                self.cursor.scroll[self.cursor.pane as usize] = None;
            }
            '[' | ']' | 'n' | 'N' => self.skip(matches!(c, ']' | 'n')),
            '<' | '>' | 'B' | 'D' => self.next_fix(if matches!(c, '>' | 'D') { 1 } else { -1 }),
            '/' | 'F' => {
                self.prompt(Prompt::Query);
                self.previous = Some((self.query.clone(), self.cursor));
                self.field = self.query.clone();
            }
            'R' => self.preferences(),
            'g' => self.prompt(Prompt::Jump),
            'v' => self.prompt(Prompt::Views),
            'V' => self.prompt(Prompt::Save),
            'f' => self.prompt(Prompt::Fields),
            'b' => self.prompt(Prompt::Values("package".into())),
            'S' => self.prompt(Prompt::Scope),
            'y' => self.prompt(Prompt::Copy),
            'h' => self.prompt(Prompt::Export),
            'G' => self.gaps(),
            'M' => self.configurations(),
            'i' => self.info("Workspace and run", detail::scope(self.report())),
            'o' => {
                let mut lines = string(&self.current()["rendered"])
                    .lines()
                    .map(clean)
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    lines.push("No rustc diagnostic in this audit finding.".into());
                }
                self.info("Original compiler diagnostic", lines);
            }
            'e' => self.open(Dialog::Why { more: false }),
            'd' => {
                let left = self.cursor.fix;
                if let Some(right) = self.matches().iter().copied().find(|n| *n != left) {
                    self.open(Dialog::Compare {
                        left,
                        right,
                        second: false,
                        all: false,
                    });
                } else {
                    self.note = "This finding has fewer than two alternatives.".into();
                }
            }
            ' ' => self.mark(),
            'C' => {
                self.marks.clear();
                self.note = "Cleared marks.".into();
            }
            'm' => {
                let mut lines = vec![format!(
                    "{} marked · a previews the entire set, including filtered items",
                    self.marks.len()
                )];
                for m in &self.marks {
                    if let Some(f) = items(self.report())
                        .flat_map(|c| list(&c["fixes"]))
                        .find(|f| f["patch_id"] == m.patch)
                    {
                        lines.push(format!("› #{}  {}", m.number, string(&f["title"])));
                        lines.extend(detail::warnings(f));
                        lines.extend(detail::patch(f, false, 0));
                    }
                }
                lines.push("Only combined verification can establish compatibility.".into());
                self.info("Marked changes", lines);
            }
            'a' => self.apply(),
            _ => {}
        }
    }
}
