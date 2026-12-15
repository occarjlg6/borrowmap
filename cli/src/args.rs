use super::Result;
use std::{env, path::PathBuf};

const HELP: &str = r#"Find ownership errors and compare compiler-checked Rust repairs

  cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]
  cargo borrowmap show <NUMBER>...       Preview changes (alias: diff)
  cargo borrowmap apply <NUMBER>...      Apply one or more compatible changes
  cargo borrowmap audit                 Experimental clean-build checks

  --format short        One finding per line, suitable for an editor
  --json                Write schema 4 JSON on stdout
  --open                Open the offline report in your browser
  --html                Print the local report path
  --verify-tests        Run selected tests before and after each accepted change
  --tests               Alias of --verify-tests. Use -- --tests to check test targets
  --manifest-path PATH  Start at this Cargo.toml
  -p, --package NAME    Focus on one package. Edits also check workspace consumers
  -V, --version         Show version
  -h, --help            Show help for the current command

Only use trusted workspaces. Cargo can execute build scripts and procedural macros.
Pass -- --offline to prevent downloads. Reports can include private source.
Exit 0 for a clean check, 1 for ownership errors, 2 for a tool failure,
3 for compiler errors outside ownership. Audit findings are advisory.
"#;
const AUDIT: &str = r#"cargo borrowmap audit [--diff REV] [--public] [OPTIONS] [-- CARGO_CHECK_OPTIONS]

Experimental. Check copies and private signatures on a clean build.
  --diff REV            Inspect changed lines in tracked files since REV
  --public              Include public API decisions for review only
  --verify-tests        Run tests in selected packages before and after edits
  --html, --open        Print or open the local report
  --json                Write schema 4 JSON on stdout

Use -- --tests to include test targets in cargo check. Run cargo borrowmap first
if the build is broken. Use only in trusted workspaces.
"#;
const APPLY: &str = r#"cargo borrowmap apply [--dry-run] <NUMBER>... [--report ID] [--manifest-path PATH]

Apply compatible fixes from the latest authenticated report. Review the diff
first. Multiple fixes are checked together in scratch before any source writes.
  --dry-run             Preview all selected diffs without writing or running Cargo
  --report ID           Require the report ID shown in the HTML or JSON

Examples
  cargo borrowmap apply --dry-run 1 3
  cargo borrowmap apply 1 3
"#;
const UNDO: &str = r#"cargo borrowmap undo [--dry-run | --forget] [--report ID] [--manifest-path PATH]

Reverse the last apply across all its files. The next apply replaces the
one recovery record. An analysis leaves it intact. Undo needs no Git.
  --dry-run   Check all files and print the reverse diff without writing
  --forget    Discard the recovery record without modifying source
  --report ID Require the original apply report ID

BorrowMap refuses changed or ambiguous lines. If this happens, inspect
target/borrowmap/last-apply.patch. No history survives cargo clean.
"#;
const SHOW: &str = r#"cargo borrowmap show <NUMBER>... [--report ID] [--manifest-path PATH]

Print full diffs, risks and evidence without running Cargo. Alias: diff.
Use show 1 2 to compare alternatives for the same diagnostic.
Use cargo borrowmap apply <NUMBER> to make the change after review.
"#;

#[derive(Default)]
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
    pub fn timeout(&self) -> u64 {
        self.test_timeout.unwrap_or(300)
    }
}

#[derive(Default)]
pub(super) struct Options {
    pub json: bool,
    pub short: bool,
    pub open: bool,
    pub html: bool,
    pub tests: bool,
    pub test_timeout: Option<u64>,
    pub test_scope: TestScope,
    pub unit_only: bool,
    pub audit: bool,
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
    let mut o = Options {
        max: 8,
        ..Default::default()
    };
    let mut pass = false;
    let mut scoped = false;
    let mut help = HELP;
    while let Some(a) = args.next() {
        let next = |arg: Option<String>| arg.ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--" if !pass => pass = true,
            "--manifest-path" => o.manifest = Some(next(args.next())?.into()),
            _ if a.starts_with("--manifest-path=") => {
                o.manifest = Some(a["--manifest-path=".len()..].into())
            }
            _ if pass => o.flags.push(a),
            "-h" | "--help" => {
                print!("{help}");
                std::process::exit(0)
            }
            "-V" | "--version" => {
                println!("cargo-borrowmap {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0)
            }
            "audit" if !o.audit && o.request.is_none() => {
                o.audit = true;
                help = AUDIT;
            }
            "undo" if !o.audit && o.request.is_none() => {
                o.request = Some(Request {
                    undo: true,
                    ..Default::default()
                });
                help = UNDO;
            }
            "--forget" if o.request.as_ref().is_some_and(|r| r.undo) => {
                o.request.as_mut().unwrap().forget = true
            }
            "apply" | "show" | "diff" if !o.audit && o.request.is_none() => {
                let preview = a != "apply";
                help = if preview { SHOW } else { APPLY };
                o.request = Some(Request {
                    preview,
                    compare: preview,
                    ..Default::default()
                });
            }
            "--dry-run" if o.request.is_some() => o.request.as_mut().unwrap().preview = true,
            s if s.starts_with("--report=") && o.request.is_some() => {
                o.request.as_mut().unwrap().token = Some(s["--report=".len()..].to_string())
            }
            "--report" if o.request.is_some() => {
                o.request.as_mut().unwrap().token = Some(next(args.next())?)
            }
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
            "--verify-tests" => o.tests = true,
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
            "-p" | "--package" | "--target" | "-F" | "--features" | "--exclude" => {
                o.flags.extend([a.clone(), next(args.next())?])
            }
            "--workspace"
            | "--all-features"
            | "--no-default-features"
            | "--locked"
            | "--frozen"
            | "--offline"
            | "--all-targets" => o.flags.push(a),
            s if s.starts_with("--package=")
                || s.starts_with("--features=")
                || s.starts_with("--exclude=")
                || s.starts_with("-F")
                || s.starts_with("--target=") =>
            {
                o.flags.push(a)
            }
            _ => {
                return Err(format!(
                    "Unexpected argument {a}. See cargo borrowmap --help."
                ))
            }
        }
    }
    if !o.tests && (o.unit_only || scoped || o.test_timeout.is_some()) {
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
        if !req.undo && req.handles.is_empty() {
            return Err("Select at least one positive fix number.".into());
        }
        if o.audit
            || o.json
            || o.short
            || o.tests
            || o.open
            || o.html
            || !o.flags.is_empty()
            || o.max != 8
        {
            return Err(
                "Use show or apply with fix numbers, --report and --manifest-path only.".into(),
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

pub(super) fn display_command() -> String {
    let mut raw = env::args().skip(1).peekable();
    if raw.peek().is_some_and(|s| s == "borrowmap") {
        raw.next();
    }
    let mut command = "cargo borrowmap".to_string();
    for a in raw {
        command.push(' ');
        if !a.is_empty()
            && a.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./=,:+".contains(c))
        {
            command.push_str(&a);
        } else {
            command.push_str(&format!("'{}'", a.replace('\'', "'\\''")));
        }
    }
    command
}
