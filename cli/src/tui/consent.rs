//! The only suppressible prompts are live mode switches and starting Watch.
//! Test execution, saved reports, marked edits and all writes stay explicit.
use super::*;
use apply::consent::Action;
use std::{env, fs};

fn execution(start: &Path, o: &Options) -> Result<Vec<u8>> {
    let dir = start.canonicalize().map_err(|e| e.to_string())?;
    let mut settings = vec![];
    // Only the final digest is stored, never flags, environment or paths.
    for name in [
        "CARGO_HOME",
        "CARGO_BUILD_TARGET",
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "RUSTUP_TOOLCHAIN",
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO",
    ] {
        let v = env::var_os(name);
        settings.push((name, v.as_ref().map(|s| apply::hash(s.as_encoded_bytes()))));
    }
    let home = env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(|v| PathBuf::from(v).join(".cargo"))
    });
    let mut configs = vec![];
    for base in dir.ancestors().map(|p| p.join(".cargo")).chain(home) {
        match base.symlink_metadata() {
            Ok(meta) if workspace::direct(&meta) && meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            _ => return Err("Cannot remember a linked Cargo configuration.".into()),
        }
        for file in ["config.toml", "config"] {
            let path = base.join(file);
            match path.symlink_metadata() {
                Ok(m) if workspace::ordinary(&m) && m.len() <= 1024 * 1024 => {
                    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                    configs.push((
                        apply::hash(path.as_os_str().as_encoded_bytes()),
                        apply::hash(&bytes),
                    ));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err("Unsafe Cargo configuration.".into()),
            }
        }
    }
    let scope = serde_json::json!([
        env!("CARGO_PKG_VERSION"),
        apply::hash(dir.as_os_str().as_encoded_bytes()),
        o.flags,
        o.manifest,
        o.profile,
        o.audit,
        o.public,
        o.diff,
        o.matrix,
        o.max,
        o.max_configs,
        o.max_trials,
        o.matrix_timeout,
        settings,
        configs
    ]);
    serde_json::to_vec(&scope).map_err(|e| e.to_string())
}

impl App {
    pub fn approval_scope(&self, action: Action, opt: &Options) -> Result<String> {
        action.scope(self.root(), &execution(&self.start, opt)?)
    }

    fn eligible_consent(&self) -> Option<(Action, &Options)> {
        if self.saved || self.data.is_none() || self.worker.is_some() || !self.marks.is_empty() {
            return None;
        }
        match &self.dialog {
            Some(Dialog::Watch) => Some((Action::Watch, &self.opt)),
            Some(Dialog::Consent(o)) if !o.tests && self.opt.audit != o.audit => Some((
                if o.audit {
                    Action::Audit
                } else {
                    Action::Check
                },
                o,
            )),
            _ => None,
        }
    }

    pub fn ask(&mut self, dialog: Dialog) {
        self.open(dialog);
        let Some((action, o)) = self.eligible_consent() else {
            return;
        };
        let Ok(scope) = self.approval_scope(action, o) else {
            return;
        };
        let skip = action.read(self.root()).as_ref() == Some(&scope);
        self.pending_consent = Some((action, scope));
        if skip {
            self.accept(false);
        }
    }

    pub fn accept(&mut self, remember: bool) {
        let mut watch_scope = None;
        if let Some((action, scope)) = self.pending_consent.as_ref() {
            if remember {
                let current = self
                    .eligible_consent()
                    .filter(|(a, _)| a == action)
                    .and_then(|(_, o)| self.approval_scope(*action, o).ok());
                if current.as_ref() != Some(scope) {
                    self.info(
                        "Scope changed",
                        vec!["Review the workspace before trying again.".into()],
                    );
                    return;
                }
                if let Err(e) = action.remember(self.root(), scope) {
                    self.info(
                        "Could not remember",
                        vec![e, "Repeat with y to allow once.".into()],
                    );
                    return;
                }
            }
            if *action == Action::Watch {
                watch_scope = Some(scope.clone());
            }
        } else if remember {
            return;
        }
        match self.dialog.take() {
            Some(Dialog::Watch) => self.begin_watch(watch_scope),
            Some(Dialog::Consent(o)) => self.start_job(Task::Analyze(o)),
            other => self.dialog = other,
        }
    }

    pub fn preferences(&mut self) {
        let actions = Action::ALL
            .into_iter()
            .filter(|a| a.read(self.root()).is_some())
            .collect::<Vec<_>>();
        if actions.is_empty() {
            self.info(
                "Remembered confirmations",
                vec!["No saved choices for this workspace.".into()],
            );
        } else {
            self.prompt(Prompt::Remembered(actions));
        }
    }

    pub fn forget(&mut self, actions: Vec<Action>, choice: &str) {
        for a in actions
            .into_iter()
            .filter(|a| choice == "all" || a.label() == choice)
        {
            if let Err(e) = a.forget(self.root()) {
                self.info("Could not reset", vec![e]);
                return;
            }
        }
        self.note = "Reset · BorrowMap will ask next time.".into();
    }
}
