//! Rerun a live build with different Cargo selectors. Nothing here parses
//! shell commands, report hints or the text the terminal actually rendered.
use super::*;
use std::collections::BTreeSet;

pub(super) struct Picker {
    pub features: Vec<String>,
    pub workspace: bool,
    pub all: bool,
    defaults: bool,
    selected: BTreeSet<String>,
    flags: Vec<String>,
    quick: Option<String>,
}

// Cargo accepts a package prefix and Unicode names. Never let a feature
// introduce another argument, a list separator or hidden terminal controls.
fn name(s: &str) -> bool {
    let mut parts = s.split('/');
    let valid = |part: &str| {
        part.starts_with(|c: char| c.is_alphanumeric() || c == '_')
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || "_+-.".contains(c))
    };
    valid(parts.next().unwrap()) && parts.next().is_none_or(valid) && parts.next().is_none()
}

impl Picker {
    fn new(flags: &[String], selection: &Value) -> Option<Self> {
        let mut features = list(&selection["available_features"])
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| name(s) && *s != "default")
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut workspace = !list(&selection["omitted"]).is_empty();
        let mut selected = BTreeSet::new();
        let mut defaults = true;
        let mut all = false;
        let mut rest = vec![];
        let mut it = flags.iter();
        while let Some(arg) = it.next() {
            let raw = match arg.as_str() {
                "--all-features" => {
                    all = true;
                    continue;
                }
                "--no-default-features" => {
                    defaults = false;
                    continue;
                }
                "-F" | "--features" => it.next()?.as_str(),
                s if s.starts_with("-F") => s[2..].strip_prefix('=').unwrap_or(&s[2..]),
                s if s.starts_with("--features=") => &s["--features=".len()..],
                s => {
                    // Never widen an explicit workspace exclusion.
                    workspace &= !matches!(
                        s.split('=').next(),
                        Some("--workspace" | "--all" | "--exclude")
                    );
                    rest.push(arg.clone());
                    continue;
                }
            };
            for feature in raw
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
            {
                if !name(feature) {
                    return None;
                }
                selected.insert(feature.to_owned());
            }
        }
        // Keep explicit package qualification, including when a workspace
        // check will bring another package with the same feature into scope.
        if let [pkg] = list(&selection["selected"]) {
            let prefix = format!("{}/", string(pkg));
            for feature in &mut features {
                let qualified = format!("{prefix}{feature}");
                if selected.contains(&qualified) {
                    *feature = qualified;
                }
            }
        }
        // Explicit dependency features may be absent from package metadata.
        // Keep those requests visible and editable as well.
        let mut seen: BTreeSet<_> = features.iter().cloned().collect();
        let quick = list(&selection["inactive_features"])
            .iter()
            .filter_map(Value::as_str)
            .find(|f| !all && seen.contains(*f) && !selected.contains(*f))
            .map(str::to_owned);
        for feature in &selected {
            if seen.insert(feature.clone()) {
                features.push(feature.clone());
            }
        }
        Some(Self {
            features,
            workspace,
            all,
            defaults,
            selected,
            flags: rest,
            quick,
        })
    }

    pub fn quick(&self) -> Option<&str> {
        self.quick.as_deref()
    }

    pub fn checked(&self, index: usize) -> bool {
        self.all
            || if index == 0 {
                self.defaults
            } else {
                self.selected.contains(&self.features[index - 1])
            }
    }

    fn toggle(&mut self, index: usize) {
        if self.all {
            self.all = false;
            self.defaults = true;
            self.selected.extend(self.features.iter().cloned());
        }
        if index == 0 {
            self.defaults = !self.defaults;
        } else if let Some(feature) = self.features.get(index - 1) {
            if !self.selected.remove(feature) {
                self.selected.insert(feature.clone());
            }
        }
    }

    pub fn options(&self, app: &App) -> Options {
        let mut o = app.run_options('r');
        // live_flags already includes any profile expansion. Resolving it
        // a second time could reintroduce a feature the user just removed.
        o.profile = None;
        o.flags.clone_from(&self.flags);
        if self.all {
            o.flags.push("--all-features".into());
        } else if !self.defaults {
            o.flags.push("--no-default-features".into());
        }
        if !self.selected.is_empty() {
            o.flags.push(format!(
                "--features={}",
                self.selected.iter().cloned().collect::<Vec<_>>().join(",")
            ));
        }
        o
    }

    fn action(self, app: &App, key: char) -> Option<Options> {
        let mut o = app.run_options('r');
        o.flags
            .clone_from(app.data.as_ref()?.view.live_flags.as_ref()?);
        o.profile = None;
        match key {
            'J' => {
                o.flags.push(format!("--features={}", self.quick?));
                Some(o)
            }
            'P' if self.workspace => {
                let mut it = std::mem::take(&mut o.flags).into_iter();
                while let Some(arg) = it.next() {
                    match arg.as_str() {
                        "-p" | "--package" => {
                            it.next()?;
                        }
                        s if s.starts_with("-p") || s.starts_with("--package=") => {}
                        _ => o.flags.push(arg),
                    }
                }
                o.flags.push("--workspace".into());
                Some(o)
            }
            _ => None,
        }
    }
}

impl App {
    pub fn build_scope(&self) -> Option<Picker> {
        let report = self.report();
        if self.saved
            || self.opt.matrix
            || report["matrix"].is_object()
            || self.consumed.is_some()
            || report["application"]["state"] == "stale"
            || report["selection"]["exact"] != true
        {
            return None;
        }
        Picker::new(
            self.data.as_ref()?.view.live_flags.as_ref()?,
            &report["selection"],
        )
    }

    pub fn next_command(&self) -> Option<String> {
        if let Some(Dialog::Features(picker)) = &self.dialog {
            return Some(picker.options(self).plain_command());
        }
        if self.saved || self.consumed.is_some() {
            return None;
        }
        let key = self.actions().get(self.menu)?.key;
        let opt = match key {
            'J' | 'P' => self.build_scope()?.action(self, key)?,
            'x' | 'r' => {
                let mut o = self.run_options(key);
                o.profile = None;
                o.flags
                    .clone_from(self.data.as_ref()?.view.live_flags.as_ref()?);
                o
            }
            _ => return None,
        };
        Some(opt.plain_command())
    }

    pub fn change_build(&mut self, key: char) {
        if self.worker.is_some() {
            self.note = "Wait for this run or cancel with Ctrl+C.".into();
            return;
        }
        if let Some(scope) = self.build_scope() {
            if key == 'A' && !scope.features.is_empty() {
                self.open(Dialog::Features(scope));
                return;
            }
            if let Some(o) = scope.action(self, key) {
                self.run_selection(o, key == 'P');
                return;
            }
        }
        self.note = if self.saved {
            "Press r for a live build first."
        } else {
            "No matching build option for this selection."
        }
        .into();
    }

    fn run_selection(&mut self, o: Options, wider: bool) {
        let config = o
            .flags
            .iter()
            .any(|arg| arg == "--config" || arg.starts_with("--config="));
        self.run_analysis(o, wider || config || self.watch.is_some());
    }

    pub fn feature_key(&mut self, k: KeyEvent) {
        if k.modifiers
            .intersects(Mods::CONTROL | Mods::ALT | Mods::SUPER)
        {
            return;
        }
        let Some(Dialog::Features(picker)) = &mut self.dialog else {
            return;
        };
        let last = picker.features.len();
        self.invalid.clear();
        match k.code {
            Key::Up | Key::Char('k') => self.offset = self.offset.saturating_sub(1),
            Key::Down | Key::Char('j') => self.offset = (self.offset + 1).min(last),
            Key::Home => self.offset = 0,
            Key::End => self.offset = last,
            Key::PageDown => self.offset = (self.offset + self.page).min(last),
            Key::PageUp => self.offset = self.offset.saturating_sub(self.page),
            Key::Char(' ') => picker.toggle(self.offset),
            Key::Char('a' | 'A') => picker.all = !picker.all,
            Key::Char('q') => self.close(),
            Key::Char('y') => {
                if let Some(command) = self.next_command() {
                    self.copy_text("command", command);
                    self.invalid = std::mem::take(&mut self.note);
                }
            }
            Key::Enter => {
                let Some(Dialog::Features(picker)) = self.dialog.take() else {
                    return;
                };
                self.run_selection(picker.options(self), false);
            }
            _ => {}
        }
    }
}
