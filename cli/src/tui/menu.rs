use super::*;

/// Only a diff may contain layout controls. Never copy a hidden second
/// command or a directional override masked by terminal sanitization.
fn safe_copy(what: &str, value: &str) -> bool {
    if what == "patch" {
        value
            .replace("\r\n", "\n")
            .split(['\n', '\t'])
            .all(|part| clean(part) == part)
    } else {
        clean(value) == value
    }
}

const COMMANDS: &[(char, &str)] = &[
    ('1', "Browse findings"),
    ('2', "Inspect selected finding"),
    ('I', "Switch guided review / advanced inspector"),
    ('s', "Inspect source"),
    ('p', "Inspect patch"),
    ('d', "Compare fixes"),
    ('e', "Inspect evidence and tests"),
    ('T', "Browse test targets and failures"),
    ('i', "Show workspace scope"),
    ('b', "Filter by package"),
    ('o', "Original rustc output"),
    ('c', "Toggle source or patch context"),
    ('z', "Maximize or restore pane"),
    ('w', "Toggle line wrapping"),
    ('l', "Side by side (split) or unified diff"),
    ('n', "Next change or source pin"),
    ('N', "Previous change or source pin"),
    ('D', "Next alternative"),
    ('B', "Previous alternative"),
    ('F', "Type a filter"),
    ('f', "Pick a filter"),
    ('v', "Open saved views"),
    ('V', "Save current view"),
    ('g', "Jump to a finding or fix"),
    ('S', "Sort findings"),
    ('y', "Copy patch, location or command"),
    (' ', "Mark or unmark fix"),
    ('m', "Inspect marked changes"),
    ('a', "Preview apply"),
    ('u', "Preview undo"),
    ('r', "Run compiler again"),
    ('A', "Choose Cargo features"),
    ('R', "Remembered confirmations"),
    ('W', "Toggle watch for saved changes (no tests)"),
    ('t', "Verify with tests"),
    ('x', "Switch check / audit"),
    ('G', "Show audit coverage gaps"),
    ('M', "Inspect build configurations"),
    ('K', "Inspect storage and clean cache"),
    ('h', "Export HTML"),
    ('H', "Open full guide"),
    ('L', "Keyboard help"),
    ('q', "Quit BorrowMap"),
];

impl App {
    pub fn choices(&self, prompt: &Prompt) -> Vec<(String, String)> {
        let mut out = vec![];
        let text = self.field.to_lowercase();
        let mut add = |value: &str, title: &str| {
            if text.is_empty()
                || title.to_lowercase().contains(&text)
                || value.to_lowercase().contains(&text)
            {
                out.push((value.to_owned(), title.to_owned()));
            }
        };
        match prompt {
            Prompt::Explore(list) => {
                for (i, (heading, _)) in list.pages.iter().enumerate() {
                    add(&i.to_string(), heading);
                }
            }
            Prompt::Remembered(actions) => {
                for action in actions {
                    add(action.label(), &format!("Ask again · {}", action.label()));
                }
                add("all", "Reset all in this workspace");
            }
            Prompt::Commands => {
                for &(key, title) in COMMANDS {
                    let title = match key {
                        'A' if self.build_scope().is_none_or(|s| s.features.is_empty()) => continue,
                        'I' if !self.can_guide() => continue,
                        'a' if self.apply_reason().is_some() => continue,
                        'a' if !self.marks.is_empty() => "Preview apply marked edits",
                        _ => title,
                    };
                    let reason = match key {
                        'd' if self.matches().len() < 2 => Some("Needs two alternatives"),
                        'G' if self.report()["audit"] != true => Some("Audit only"),
                        'u' | 'a' | 't' | 'r' | 'h' | 'x' | 'K' | 'A' if self.worker.is_some() => {
                            Some("Work in progress")
                        }
                        _ => None,
                    };
                    let shortcut = if key == ' ' {
                        "Space".into()
                    } else {
                        key.to_string()
                    };
                    let disabled = reason.map_or(String::new(), |s| format!(" · {s}"));
                    add(
                        &key.to_string(),
                        &format!("{shortcut:>5}   {title}{disabled}"),
                    );
                }
            }
            Prompt::Fields => {
                if !self.query.is_empty() {
                    add("", "Clear all filters");
                    for part in filter::parts(&self.query) {
                        add(&format!("-{part}"), &format!("Remove   {part}"));
                    }
                }
                if let Some(data) = &self.data {
                    for field in data.index.fields() {
                        let hints = data
                            .index
                            .values(field)
                            .take(4)
                            .map(|p| p.0)
                            .collect::<Vec<_>>()
                            .join(", ");
                        add(field, &format!("{field:<13} {hints}"));
                    }
                }
            }
            Prompt::Values(field) => {
                if let Some(data) = &self.data {
                    for (value, count) in data.index.values(field) {
                        add(value, &format!("{count:>4}   {value}"));
                    }
                }
            }
            Prompt::Views => {
                for (title, q) in views::BUILTINS {
                    add(title, &format!("  {title:<26} {q}"));
                }
                for (title, (q, sort)) in &self.stored.local {
                    add(title, &format!("• {title:<26} {q}   by {}", sort.name()));
                }
            }
            Prompt::Copy => {
                if let Some(command) = self.next_command() {
                    add("next", &format!("Selected action · {command}"));
                }
                for (key, label) in [
                    ("location", "Source location"),
                    ("patch", "Selected patch"),
                    ("command", "Repeat this analysis in plain text"),
                    ("show", "Pinned preview command"),
                ] {
                    add(key, label);
                }
            }
            Prompt::Export => {
                add(
                    "full",
                    "Full HTML · all findings and private source excerpts",
                );
                if !self.query.is_empty() {
                    add(
                        "filter",
                        "Filtered HTML · include all alternatives for matching findings",
                    );
                }
                add(
                    "redacted",
                    "Redacted HTML · counts only, no source or paths",
                );
            }
            Prompt::Scope => {
                for sort in Sort::ALL {
                    let title = match sort {
                        Sort::Risk => "risk  ·  Read first choices first",
                        Sort::Evidence => "tests  ·  failures with the edit first",
                        Sort::Category => "category  ·  diagnostic or audit kind",
                        _ => sort.name(),
                    };
                    add(sort.name(), title);
                }
            }
            _ => {}
        }
        out
    }

    pub fn prompt_title(&self, p: &Prompt) -> String {
        match p {
            Prompt::Explore(list) => return list.title.clone(),
            Prompt::Query => "Filter findings",
            Prompt::Jump => "Jump to a finding or fix",
            Prompt::Commands => "All actions",
            Prompt::Remembered(_) => "Remembered confirmations",
            Prompt::Fields => "Pick a filter",
            Prompt::Values(s) => return format!("Filter by {s}"),
            Prompt::Views => "Views",
            Prompt::Save => "Save filters and sort for this workspace",
            Prompt::Rename(_) => "Rename local view",
            Prompt::Copy => "Copy",
            Prompt::Export => "Export the saved report",
            Prompt::Scope => "Sort findings by",
        }
        .into()
    }
    /// Shown in an empty field. It disappears with the first character.
    pub fn prompt_hint(&self, p: &Prompt) -> &'static str {
        match p {
            Prompt::Query => "type a query or choose a field below",
            Prompt::Jump => "#fix, r1, :line, file:line or finding text",
            Prompt::Fields => "choose a field or type to narrow",
            Prompt::Save | Prompt::Rename(_) => "name",
            Prompt::Copy => "uses OSC 52 · requires clipboard support",
            Prompt::Export => "local files only",
            Prompt::Explore(_) => "type a name, package or kind to filter",
            _ => "type to search",
        }
    }
    pub fn suggest(&self) -> Vec<String> {
        let Some(data) = &self.data else {
            return vec![];
        };
        let prefix = &self.field[filter::last_start(&self.field)..];
        let token = prefix.trim_start_matches('-').to_lowercase();
        if let Some((field, value)) = token.split_once(':') {
            let value = value
                .trim_matches('"')
                .replace("\"\"", "\"")
                .replace('\\', "/");
            data.index
                .values(field)
                .filter(|(s, _)| s.starts_with(&value))
                .map(|(s, _)| format!("{field}:{}", quoted(s)))
                .collect()
        } else {
            data.index
                .fields()
                .filter(|s| s.starts_with(&token))
                .map(|s| format!("{s}:"))
                .collect()
        }
    }
    pub fn choosing_suggestion(&self) -> bool {
        self.picking
            || self.field.ends_with(':')
            || (self.field.trim().is_empty()
                && self.previous.as_ref().is_none_or(|(q, _)| q.is_empty()))
    }

    pub fn with_filter(&self, field: &str, value: &str, exclude: bool) -> String {
        let term = format!(
            "{}{}:{}",
            if exclude { "-" } else { "" },
            field,
            quoted(value)
        );
        format!("{} {term}", self.query).trim().to_owned()
    }
    fn copy(&mut self, what: &str) {
        let s = match what {
            "next" => self.next_command().unwrap_or_default(),
            "patch" => string(&self.selected()["patch"]).to_owned(),
            "location" if !self.current().is_null() => location(primary(self.current())),
            "command" => string(&self.report()["invocation"]["plain"]).to_owned(),
            "show" if !handle(self.selected()).is_empty() => format!(
                "cargo borrowmap show {} --report {}{}",
                handle(self.selected()),
                self.id(),
                string(&self.report()["selection"]["manifest_suffix"])
            ),
            _ => String::new(),
        };
        self.copy_text(what, s);
    }
    pub fn copy_text(&mut self, what: &str, s: String) {
        self.note = if s.is_empty() {
            "Nothing to copy here.".into()
        } else if s.len() > 96 * 1024 {
            "Too large for terminal clipboard. Use the HTML export.".into()
        } else if !safe_copy(what, &s) {
            "Refused clipboard content with control characters.".into()
        } else if execute!(
            io::stdout(),
            crossterm::clipboard::CopyToClipboard::to_clipboard_from(s)
        )
        .is_ok()
        {
            "Clipboard requested · if unsupported use terminal selection or HTML.".into()
        } else {
            "Clipboard unavailable. Use terminal selection or HTML.".into()
        };
    }
    fn jump(&mut self, raw: &str) -> bool {
        let pattern = raw.trim().to_lowercase();
        if pattern.is_empty() {
            return false;
        }
        let id = pattern.trim_start_matches('#');
        let is_id = id.strip_prefix('r').unwrap_or(id).parse::<usize>().is_ok();
        for pos in 0..self.hits.len() {
            let hit = &self.hits[pos];
            let c = item(self.report(), hit.index);
            if is_id {
                if let Some(ix) = hit
                    .fixes
                    .iter()
                    .copied()
                    .find(|i| handle(&c["fixes"][*i]) == id)
                {
                    self.choose_row(pos);
                    self.choose_fix(ix);
                    self.open_inspector();
                    self.focus(Pane::Fixes);
                    return true;
                }
            } else {
                let pin = primary(c);
                let file = string(&pin["file"]);
                let key = format!(
                    "{} {} {file}:{}",
                    string(&c["title"]),
                    string(&c["code"]),
                    pin["line"]
                );
                if key.to_lowercase().contains(&pattern) {
                    self.choose_row(pos);
                    self.open_inspector();
                    self.focus(Pane::Source);
                    return true;
                }
            }
        }
        false
    }

    pub fn select_menu(&mut self, exclude: bool) {
        let Some(Dialog::Input(p)) = self.dialog.as_ref() else {
            return;
        };
        let offset = self.offset;
        let choices = self.choices(p);
        let value = choices.get(self.offset).map(|(v, _)| v.clone());
        let Some(Dialog::Input(p)) = self.dialog.take() else {
            return;
        };
        let raw = self.field.clone();
        let chosen = match &p {
            Prompt::Query | Prompt::Jump | Prompt::Save | Prompt::Rename(_) => raw.clone(),
            _ => match value {
                Some(v) => v,
                None => {
                    self.invalid = "No matching menu item.".into();
                    self.dialog = Some(Dialog::Input(p));
                    return;
                }
            },
        };
        self.close();
        match p {
            Prompt::Explore(ref list) => {
                if let Some((heading, lines)) =
                    chosen.parse::<usize>().ok().and_then(|i| list.pages.get(i))
                {
                    self.info(heading, lines.clone());
                    self.parent = Some((p, raw, offset));
                }
            }
            Prompt::Remembered(actions) => self.forget(actions, &chosen),
            Prompt::Commands => {
                if let Some(c) = chosen.chars().next() {
                    self.shortcut(c);
                }
            }
            Prompt::Query => {
                if let Err(e) = self.search(&raw) {
                    self.note = e;
                }
            }
            Prompt::Jump => {
                if !self.jump(&raw) {
                    self.note = "No match in this view. Clear filters with Esc.".into();
                }
            }
            Prompt::Fields => {
                if chosen.is_empty() {
                    let _ = self.search("");
                } else if let Some(part) = chosen.strip_prefix('-') {
                    let rest = filter::parts(&self.query)
                        .into_iter()
                        .filter(|s| s != part)
                        .collect::<Vec<_>>()
                        .join(" ");
                    if let Err(e) = self.search(&rest) {
                        self.note = e;
                    }
                } else {
                    self.prompt(Prompt::Values(chosen));
                }
            }
            Prompt::Values(field) => {
                let q = self.with_filter(&field, &chosen, exclude);
                if let Err(e) = self.search(&q) {
                    self.note = e;
                }
            }
            Prompt::Views => {
                let loaded = views::BUILTINS
                    .iter()
                    .find(|p| p.0 == chosen)
                    .map(|p| (p.1.to_string(), Sort::Report))
                    .or_else(|| self.stored.local.get(&chosen).cloned());
                if let Some((q, sort)) = loaded {
                    let old = self.sort;
                    self.sort = sort;
                    if let Err(e) = self.search(&q) {
                        self.sort = old;
                        self.note = e;
                    }
                }
            }
            Prompt::Save | Prompt::Rename(_) => {
                let root = self.root().to_owned();
                let (old, q, sort) = if let Prompt::Rename(old) = &p {
                    let Some((q, s)) = self.stored.local.get(old) else {
                        return;
                    };
                    (Some(old.as_str()), q.clone(), *s)
                } else {
                    (None, self.query.clone(), self.sort)
                };
                match self
                    .stored
                    .update(&root, old, Some((chosen.trim(), &q, sort)))
                {
                    Ok(()) => {
                        self.note = "View saved for this workspace. Press v to reopen.".into()
                    }
                    Err(e) => {
                        self.prompt(p);
                        self.field = raw;
                        self.invalid = e;
                    }
                }
            }
            Prompt::Scope => {
                if let Some(s) = Sort::ALL.into_iter().find(|s| s.name() == chosen) {
                    self.sort = s;
                    let _ = self.search(&self.query.clone());
                    self.note = format!("Sorted by {}", s.name());
                }
            }
            Prompt::Copy => self.copy(&chosen),
            Prompt::Export => self.start_job(Task::Export {
                id: self.id(),
                redacted: chosen == "redacted",
                query: (chosen == "filter").then(|| self.query.clone()),
            }),
        }
    }
}
fn quoted(value: &str) -> String {
    if value.contains([',', '"']) || value.contains(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_commands_are_single_visible_lines() {
        for what in ["show", "command", "location"] {
            for bad in [
                "echo ok\nsecond",
                "s\rextra",
                "next\tvalue",
                "\u{202e}reversed",
                "\u{2069}end",
                "\x1b]title",
            ] {
                assert!(!safe_copy(what, bad));
            }
        }
        assert!(safe_copy(
            "command",
            "cargo borrowmap show 1 --manifest-path 'a b/Cargo.toml'"
        ));
        assert!(safe_copy("patch", "@@ -1 +1 @@\r\n-\told\n+\tnew\n"));
        assert!(!safe_copy("patch", "+a\rhidden"));
        assert!(!safe_copy("patch", "+\u{202e}invisible"));
    }
}
