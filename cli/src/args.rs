use super::{storage, Result};
use std::{env, path::PathBuf};

pub(crate) mod help;
mod profiles;
pub(crate) mod spec;

#[derive(Clone, Default)]
pub(super) struct Request {
    pub numbers: Vec<usize>,
    pub handles: Vec<String>,
    pub undo: bool,
    pub forget: bool,
    pub preview: bool,
    pub compare: bool,
    pub token: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum TestScope {
    #[default]
    Selected,
    Workspace,
    Affected,
}
impl TestScope {
    pub fn parse(arg: &str) -> Result<Self> {
        match arg {
            "selected" => Ok(Self::Selected),
            "workspace" => Ok(Self::Workspace),
            "affected" => Ok(Self::Affected),
            _ => Err("Use --test-scope selected, affected or workspace.".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::Workspace => "workspace",
            Self::Affected => "affected",
        }
    }
}

impl Options {
    pub fn saved(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(|r| r.compare && r.handles.is_empty())
    }

    /// The short flow: one problem at a time. The Inspector takes over for
    /// a saved report, a matrix, or when somebody asks for it.
    pub fn steps(&self) -> bool {
        !self.inspector
            && !self.matrix
            && !self.saved()
            && env::var("BORROWMAP_UI").as_deref() != Ok("inspector")
    }

    pub fn screen(&self) -> Result<bool> {
        if self.plain
            || self.short
            || self.summary
            || self.json
            || self.report
            || self.open
            || self.html
            || (self.request.is_some() && !self.saved())
        {
            return Ok(false);
        }
        let asked = self.full_screen();
        if asked.is_none() && env::var("BORROWMAP_UI").as_deref() == Ok("plain") {
            return Ok(false);
        }
        if !terminal_available() {
            if let Some(flag) = asked {
                return Err(format!(
                    "{flag} needs an interactive terminal. Use --plain or remove {flag}."
                ));
            }
            return Ok(false);
        }
        Ok(true)
    }

    /// The flag that asks for a full screen, if there is one.
    pub fn full_screen(&self) -> Option<&'static str> {
        if self.tui {
            Some("--tui")
        } else {
            self.inspector.then_some("--inspector")
        }
    }

    pub fn plain_command(&self) -> String {
        let mut v = vec![];
        if self.audit {
            v.push("audit".to_owned());
        }
        if self.matrix {
            v.push("--matrix".to_owned());
            for (flag, value) in [
                ("--max-configs", self.max_configs.map(|n| n as u64)),
                ("--max-trials", self.max_trials),
                ("--matrix-timeout", self.matrix_timeout),
            ] {
                if let Some(value) = value {
                    v.extend([flag.into(), value.to_string()]);
                }
            }
        }
        v.push("--plain".into());
        if let Some(limit) = self.cache_mib {
            if limit == 0 {
                v.push("--low-storage".into());
            } else {
                v.extend(["--cache-mib".into(), limit.to_string()]);
            }
        }
        if self.public {
            v.push("--public".into());
        }
        if let Some(diff) = &self.diff {
            v.extend(["--diff".into(), diff.clone()]);
        }
        if self.tests {
            v.push("--verify-tests".into());
            if self.test_scope != TestScope::Selected {
                v.extend(["--test-scope".into(), self.test_scope.as_str().into()]);
            }
            if self.unit_only {
                v.push("--unit-only".into());
            }
            if let Some(timeout) = self.test_timeout {
                v.extend(["--test-timeout".into(), timeout.to_string()]);
            }
        }
        if let Some(path) = &self.manifest {
            v.extend([
                "--manifest-path".into(),
                path.to_string_lossy().into_owned(),
            ]);
        }
        if self.max != 8 {
            v.extend(["--max-family".into(), self.max.to_string()]);
        }
        if !self.flags.is_empty() {
            v.push("--".into());
            v.extend(self.flags.clone());
        }
        command("cargo borrowmap", v)
    }
    pub fn timeout(&self) -> u64 {
        self.test_timeout.unwrap_or(300)
    }
}

#[derive(Clone, Default)]
pub(super) struct Options {
    pub run: crate::runner::Run,
    pub storage: Option<storage::Action>,
    pub clean_all: bool,
    pub forget_undo: bool,
    pub cache_mib: Option<u64>,
    pub plain: bool,
    pub tui: bool,
    pub inspector: bool,
    pub report: bool,
    pub redacted: bool,
    pub filter: Option<String>,
    pub gaps: bool,
    pub json: bool,
    pub short: bool,
    pub summary: bool,
    pub profile: Option<String>,
    pub open: bool,
    pub html: bool,
    pub tests: bool,
    pub no_tests: bool,
    pub test_timeout: Option<u64>,
    pub test_scope: TestScope,
    pub unit_only: bool,
    pub audit: bool,
    /// Stop after a clean check instead of looking for cleanups too.
    pub only_check: bool,
    pub matrix: bool,
    pub plan: bool,
    pub max_configs: Option<usize>,
    pub max_trials: Option<u64>,
    pub matrix_timeout: Option<u64>,
    pub public: bool,
    pub diff: Option<String>,
    pub request: Option<Request>,
    pub max: u8,
    pub flags: Vec<String>,
    pub manifest: Option<PathBuf>,
}

pub(super) fn parse() -> Result<Options> {
    let mut args = env::args().skip(1).peekable();
    if args.peek().is_some_and(|s| s == "borrowmap") {
        args.next();
    }
    if args.peek().is_some_and(|s| s == "completions") {
        args.next();
        let shell = args.next();
        if args.next().is_some() {
            return Err("Expected one shell. See cargo borrowmap help completions.".into());
        }
        let adapter = match shell.as_deref() {
            Some("zsh") => include_str!("args/completion/zsh.sh"),
            Some("bash") => include_str!("args/completion/bash.sh"),
            Some("--help" | "-h") | None => {
                help::print("completions")?;
                std::process::exit(0)
            }
            _ => return Err("Choose cargo borrowmap completions zsh or bash.".into()),
        };
        print!("{}", spec::completion(adapter));
        std::process::exit(0)
    }
    let mut o = Options {
        max: 8,
        ..Default::default()
    };
    let mut pass = false;
    let mut scoped = false;
    let mut topic = "";
    let mut storage_allowed = true;
    while let Some(a) = args.next() {
        let path_arg = a == "--manifest-path" || a.starts_with("--manifest-path=");
        if path_arg && o.manifest.is_some() {
            return Err("Use --manifest-path once to select a workspace.".into());
        }
        if o.storage.is_some()
            && !path_arg
            && !(topic == "clean" && matches!(a.as_str(), "--all" | "--forget-undo"))
            && !matches!(
                a.as_str(),
                "-h" | "--help" | "help" | "--dry-run" | "status"
            )
        {
            return Err(format!(
                "Unexpected storage option {a:?}. See cargo borrowmap help {topic}."
            ));
        }
        if !pass && a == "--report" && o.request.is_none() {
            return Err(help::unexpected(&a));
        }
        if !pass && spec::takes_value(&a) && args.peek().is_none_or(|v| v.starts_with("--")) {
            return Err(format!(
                "{a} needs a value. See cargo borrowmap {topic} --help."
            ));
        }
        let next = |arg: Option<String>| arg.ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--" if !pass => pass = true,
            "--manifest-path" => o.manifest = Some(next(args.next())?.into()),
            _ if a.starts_with("--manifest-path=") => {
                o.manifest = Some(a["--manifest-path=".len()..].into())
            }
            _ if pass => o.flags.push(a),
            "help" | "-h" | "--help" => {
                let word = args.next().unwrap_or_else(|| topic.into());
                help::print(&word)?;
                std::process::exit(0)
            }
            "cache" | "clean" if topic.is_empty() && storage_allowed => {
                if a == "cache" {
                    topic = "cache";
                    if args
                        .peek()
                        .is_none_or(|v| !matches!(v.as_str(), "status" | "-h" | "--help" | "help"))
                    {
                        return Err(
                            "Use cargo borrowmap cache status or cargo borrowmap help cache."
                                .into(),
                        );
                    }
                    o.storage = Some(storage::Action::Status);
                } else {
                    topic = "clean";
                    o.storage = Some(storage::Action::Clean);
                }
            }
            "status" if topic == "cache" => topic = "cache status",
            "--all" if topic == "clean" && !o.clean_all => o.clean_all = true,
            "--forget-undo" if topic == "clean" && !o.forget_undo => o.forget_undo = true,
            "--dry-run" if o.storage == Some(storage::Action::Clean) => {
                o.storage = Some(storage::Action::Preview)
            }
            s if matches!(s.split('=').next(), Some("--cache-mib")) || s == "--low-storage" => {
                if o.cache_mib.is_some() {
                    return Err("Use --cache-mib or --low-storage once.".into());
                }
                o.cache_mib = Some(if s == "--low-storage" {
                    0
                } else {
                    let value = match s.split_once('=') {
                        Some((_, v)) => v.to_owned(),
                        None => next(args.next())?,
                    };
                    storage::parse_limit(&value)?
                });
            }
            "check" if topic.is_empty() => {
                o.only_check = true;
                topic = "check";
            }
            "report" if topic.is_empty() => {
                o.report = true;
                topic = "report";
            }
            "--matrix" => o.matrix = true,
            "--plan" => o.plan = true,
            s if matches!(
                s.split('=').next(),
                Some("--max-configs" | "--max-trials" | "--matrix-timeout")
            ) =>
            {
                let (flag, v) = match a.split_once('=') {
                    Some((k, v)) => (k, v.to_owned()),
                    None => (a.as_str(), next(args.next())?),
                };
                let max = match flag {
                    "--max-configs" => 16,
                    "--max-trials" => 4096,
                    _ => 3600,
                };
                let n = v
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=max).contains(n))
                    .ok_or_else(|| format!("Use {flag} with an integer from 1 to {max}."))?;
                match flag {
                    "--max-configs" => o.max_configs = Some(n as usize),
                    "--max-trials" => o.max_trials = Some(n),
                    _ => o.matrix_timeout = Some(n),
                }
            }
            "--tui" => o.tui = true,
            "--inspector" => o.inspector = true,
            "--plain" => o.plain = true,
            "--redacted" => o.redacted = true,
            "--gaps" => o.gaps = true,
            "--filter" => o.filter = Some(next(args.next())?),
            s if s.starts_with("--filter=") => o.filter = Some(s["--filter=".len()..].to_string()),
            "-V" | "--version" => {
                println!("cargo-borrowmap {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0)
            }
            "audit" if topic.is_empty() => {
                o.audit = true;
                topic = "audit";
            }
            "undo" if topic.is_empty() => {
                o.request = Some(Request {
                    undo: true,
                    ..Default::default()
                });
                topic = "undo";
            }
            "--forget" if o.request.as_ref().is_some_and(|r| r.undo) => {
                o.request.as_mut().unwrap().forget = true
            }
            "apply" | "show" | "diff" if topic.is_empty() => {
                let preview = a != "apply";
                topic = if preview { "show" } else { "apply" };
                o.request = Some(Request {
                    preview,
                    compare: preview,
                    ..Default::default()
                });
            }
            "--dry-run" if o.request.as_ref().is_some_and(|r| !r.compare) => {
                o.request.as_mut().unwrap().preview = true
            }
            s if s.starts_with("--report=") && o.request.is_some() => {
                o.request.as_mut().unwrap().token = Some(s["--report=".len()..].to_string())
            }
            "--report" if o.request.is_some() => {
                o.request.as_mut().unwrap().token = Some(next(args.next())?)
            }
            _ if o.request.is_some() && a.starts_with('-') => return Err(help::unexpected(&a)),
            _ if o.request.is_some() => {
                let req = o.request.as_mut().unwrap();
                if req.undo {
                    return Err(format!(
                        "Unexpected undo option {a:?}. See cargo borrowmap undo --help."
                    ));
                }
                if a.strip_prefix('r')
                    .is_some_and(|s| s.parse::<usize>().is_ok_and(|n| n > 0))
                {
                    if !req.compare {
                        return Err(format!("{a} is review-only and cannot be applied. Use cargo borrowmap show {a}."));
                    }
                    if req.handles.contains(&a) {
                        return Err(format!("{a} was selected twice."));
                    }
                    req.handles.push(a);
                    continue;
                }
                let n = a
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("Expected a positive fix number. Got {a:?}."))?;
                req.handles.push(n.to_string());
                if req.numbers.contains(&n) {
                    return Err(format!("Fix {n} was selected twice."));
                }
                req.numbers.push(n);
            }
            "--diff" => o.diff = Some(next(args.next())?),
            "--public" => o.public = true,
            "--json" => o.json = true,
            "--summary" => o.summary = true,
            "--profile" => o.profile = Some(next(args.next())?),
            s if s.starts_with("--profile=") => {
                o.profile = Some(s["--profile=".len()..].to_string())
            }
            "--verify-tests" => o.tests = true,
            "--no-tests" => o.no_tests = true,
            "--tests" => {
                eprintln!("BorrowMap: --tests currently EXECUTES tests. This alias is deprecated. Use --verify-tests to run tests or -- --tests to compile test targets.");
                o.tests = true;
            }
            "--unit-only" => o.unit_only = true,
            s if s == "--test-timeout" || s.starts_with("--test-timeout=") => {
                let v = if let Some((_, v)) = a.split_once('=') {
                    v.to_owned()
                } else {
                    next(args.next())?
                };
                o.test_timeout = Some(
                    v.parse()
                        .ok()
                        .filter(|n: &u64| (1..=86400).contains(n))
                        .ok_or("Use --test-timeout with a number of seconds from 1 to 86400.")?,
                );
            }
            s if s == "--test-scope" || s.starts_with("--test-scope=") => {
                let v = if let Some((_, v)) = a.split_once('=') {
                    v.to_owned()
                } else {
                    next(args.next())?
                };
                o.test_scope = TestScope::parse(&v)?;
                scoped = true;
            }
            "--html" => o.html = true,
            "--open" => o.open = true,
            s if s == "--format" || s.starts_with("--format=") => {
                let format = match a.strip_prefix("--format=") {
                    Some(v) => v.to_string(),
                    None => next(args.next())?,
                };
                if format != "short" {
                    return Err(format!(
                        "Unknown format {format:?}. Use --format short or --json."
                    ));
                }
                o.short = true;
            }
            "--max-family" => {
                o.max = next(args.next())?
                    .parse()
                    .ok()
                    .filter(|n: &u8| *n <= 8)
                    .ok_or("Use a family number from 0 to 8")?
            }
            s if spec::SELECTION.split_whitespace().any(|k| s == k) => {
                if spec::takes_value(s) {
                    let value = next(args.next())?;
                    o.flags.extend([a, value]);
                } else {
                    o.flags.push(a);
                }
            }
            s if s.starts_with("-F")
                || s.starts_with("-p")
                || s.split_once('=').is_some_and(|(k, _)| {
                    spec::takes_value(k) && spec::SELECTION.split_whitespace().any(|f| f == k)
                }) =>
            {
                o.flags.push(a)
            }
            _ => return Err(help::unexpected(&a)),
        }
        if !path_arg {
            storage_allowed = false;
        }
    }
    if o.forget_undo && (!o.clean_all || o.storage != Some(storage::Action::Clean)) {
        return Err("Use --forget-undo only with clean --all, without --dry-run.".into());
    }
    if o.cache_mib.is_some() && (o.report || o.request.is_some()) {
        return Err("Cache limits apply to a fresh check or audit.".into());
    }
    if o.cache_mib.is_none()
        && !o.report
        && !matches!(
            o.storage,
            Some(storage::Action::Clean | storage::Action::Preview)
        )
        && (o.request.is_none() || o.saved())
    {
        if let Some(value) = env::var_os("BORROWMAP_CACHE_MIB") {
            o.cache_mib = Some(storage::parse_limit(&value.to_string_lossy())?);
        }
    }
    if (o.matrix && !o.audit)
        || (!o.matrix
            && (o.plan
                || o.max_configs.is_some()
                || o.max_trials.is_some()
                || o.matrix_timeout.is_some()))
    {
        return Err(
            "Use cargo borrowmap audit --matrix [--plan]. See cargo borrowmap help matrix.".into(),
        );
    }
    if o.plan && (o.open || o.html || o.short || o.summary || o.full_screen().is_some()) {
        return Err("A matrix plan is text or --json only. Omit --plan to run it.".into());
    }
    let printed = o.json || o.short || o.open || o.html || o.summary || o.plain || o.report;
    if let (Some(flag), true) = (o.full_screen(), printed) {
        return Err(format!(
            "Use one output mode. Remove {flag} to print text, JSON or HTML."
        ));
    }
    if o.report && o.open && o.html {
        return Err("Choose report --open or report --html.".into());
    }
    if o.plain && o.json {
        return Err("Choose --plain or --json.".into());
    }
    if o.report
        && (o.summary
            || o.json
            || o.short
            || o.tests
            || o.no_tests
            || o.profile.is_some()
            || !o.flags.is_empty()
            || o.max != 8
            || o.plain)
    {
        return Err(
            "Use cargo borrowmap report [--html | --open] [--redacted] for the saved report."
                .into(),
        );
    }
    if o.redacted && !o.report {
        return Err(
            "Use cargo borrowmap report --redacted to export a source-free summary.".into(),
        );
    }
    if o.gaps && !o.saved() {
        return Err("Use cargo borrowmap show --gaps to list unconfirmed audit sites.".into());
    }
    if o.filter.is_some() && (!o.report && !o.saved() || o.gaps) {
        return Err("Use --filter with show or report on a saved analysis.".into());
    }
    if o.summary && (o.json || o.short) {
        return Err("Use one output format. Choose --summary, --format short or --json.".into());
    }
    let options = o.unit_only || scoped || o.test_timeout.is_some();
    if o.no_tests && (o.tests || options) {
        return Err("Choose --no-tests or the test options, not both.".into());
    }
    // The short flow runs the tests before it saves. Printed output never
    // runs them without being told to.
    if options && !o.tests && !(o.steps() && o.screen()?) {
        return Err("Test options require --verify-tests to execute project tests.".into());
    }
    if o.json && (o.short || o.open) {
        return Err("--json cannot be combined with --format short or --open".into());
    }
    if !o.audit && (o.diff.is_some() || o.public) {
        return Err("Use --diff and --public with audit".into());
    }
    if let Some(req) = &o.request {
        if req.undo && req.preview && req.forget {
            return Err("Use either undo --dry-run or undo --forget.".into());
        }
        if !req.undo && !req.compare && req.handles.is_empty() {
            return Err("Select at least one positive fix number.".into());
        }
        if o.audit
            || ((o.full_screen().is_some() || o.plain) && !o.saved())
            || o.summary
            || o.profile.is_some()
            || o.json
            || o.short
            || o.tests
            || o.no_tests
            || o.open
            || o.html
            || !o.flags.is_empty()
            || o.max != 8
        {
            return Err(
                "Saved-report commands accept only their own options and --manifest-path. See cargo borrowmap help.".into(),
            );
        }
    }
    for f in &o.flags {
        if matches!(
            f.split('=').next(),
            Some(
                "--target-dir"
                    | "--message-format"
                    | "--build-dir"
                    | "--artifact-dir"
                    | "--unit-graph"
                    | "--help"
                    | "--version"
                    | "-h"
                    | "-V"
                    | "--"
            )
        ) {
            return Err(format!("BorrowMap reserves the build directory and JSON message stream. Unsupported cargo option {f}"));
        }
    }
    Ok(o)
}

pub(super) fn terminal_available() -> bool {
    use std::io::{self, IsTerminal};
    io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && !matches!(env::var("TERM").as_deref(), Ok("dumb" | "unknown" | ""))
        && !env::var("CI")
            .is_ok_and(|s| !matches!(s.to_ascii_lowercase().as_str(), "" | "0" | "false"))
}

pub(super) fn display_command() -> String {
    let mut raw = env::args().skip(1).peekable();
    if raw.peek().is_some_and(|s| s == "borrowmap") {
        raw.next();
    }
    command("cargo borrowmap", raw)
}

pub(super) fn quote(a: &str) -> String {
    if !a.is_empty()
        && a.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=,:+".contains(c))
    {
        return a.to_owned();
    }
    let quoted = if cfg!(windows) {
        a.replace(char::from(39), "''")
    } else {
        a.replace(char::from(39), "'\\''")
    };
    format!("'{quoted}'")
}

pub(super) fn command(base: &str, raw: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let mut command = base.to_string();
    for a in raw {
        command.push(' ');
        command.push_str(&quote(a.as_ref()));
    }
    command
}

pub(super) fn manifest_suffix(path: Option<&std::path::Path>) -> String {
    path.map_or_else(String::new, |p| {
        format!(" --manifest-path {}", quote(&p.to_string_lossy()))
    })
}
