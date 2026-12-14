//! Run the developer's compiler on a private copy. Only 'apply' edits the checkout.
mod lab;
mod terminal;
use cargo_borrowmap::{apply, diagnostic, html, list, workspace};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

const HELP: &str = r#"cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]
cargo borrowmap apply <number>
cargo borrowmap audit [--diff REV] [--public] [--tests] [-- CARGO_CHECK_OPTIONS]

Audit checks copies and overly strict private signatures on a clean build.
--diff limits it to changed lines in tracked files; --public lists API choices.

Find ownership errors, try changes on a scratch copy, and rank what rustc accepts.
  --format short        One finding per line, suitable for an editor
  --json                Write schema 3 JSON on stdout
  --open                Open the local report in the default browser
  --html                Print the local report path
  --tests               Also run tests before and after each accepted change
  --manifest-path PATH  Start at this Cargo.toml
  -p, --package NAME    Restrict the check to a member
  --max-family N        Benchmark only. 0 for rustc hints, 1..8 to include families in order
  -V, --version         Show version
  -h, --help            Show help

Only use trusted workspaces. Cargo can execute build scripts and procedural macros.
Pass -- --offline to prevent Cargo downloads. Reports may contain private source.
Exit 0 for no ownership errors, 1 for ownership errors, 2 for a tool failure.
"#;

struct Options {
    json: bool,
    short: bool,
    open: bool,
    html: bool,
    tests: bool,
    audit: bool,
    public: bool,
    diff: Option<String>,
    apply: Option<usize>,
    max: u8,
    flags: Vec<String>,
    manifest: Option<PathBuf>,
}
fn parse() -> Result<Options> {
    let mut args = env::args().skip(1).peekable();
    if args.peek().is_some_and(|s| s == "borrowmap") {
        args.next();
    }
    let mut o = Options {
        audit: false,
        public: false,
        diff: None,
        json: false,
        short: false,
        open: false,
        html: false,
        tests: false,
        apply: None,
        max: 8,
        flags: vec![],
        manifest: None,
    };
    let mut pass = false;
    while let Some(a) = args.next() {
        let next = |arg: Option<String>| arg.ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--" if !pass => pass = true,
            "--manifest-path" => o.manifest = Some(PathBuf::from(next(args.next())?)),
            _ if a.starts_with("--manifest-path=") => {
                o.manifest = Some(a["--manifest-path=".len()..].into())
            }
            _ if pass => o.flags.push(a),
            "-h" | "--help" => {
                print!("{HELP}");
                std::process::exit(0)
            }
            "-V" | "--version" => {
                println!("cargo-borrowmap {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0)
            }
            "audit" => o.audit = true,
            "--diff" => o.diff = Some(next(args.next())?),
            "--public" => o.public = true,
            "apply" if o.apply.is_none() => {
                o.apply = Some(
                    next(args.next())?
                        .parse()
                        .ok()
                        .filter(|n: &usize| *n > 0)
                        .ok_or("Expected a positive fix number")?,
                )
            }
            "--json" => o.json = true,
            "--tests" | "--verify-tests" => o.tests = true,
            "--html" => o.html = true,
            "--open" => o.open = true,
            "--format" if next(args.next())? == "short" => o.short = true,
            "--format=short" => o.short = true,
            "--max-family" => {
                o.max = next(args.next())?
                    .parse()
                    .ok()
                    .filter(|n: &u8| *n <= 8)
                    .ok_or("Use a family number from 0 to 8")?
            }
            "-p" | "--package" | "--target" | "--features" => {
                o.flags.extend([a.clone(), next(args.next())?])
            }
            "--workspace"
            | "--all-features"
            | "--no-default-features"
            | "--locked"
            | "--offline"
            | "--all-targets" => o.flags.push(a),
            _ => {
                return Err(format!(
                    "Unexpected argument {a}. See cargo borrowmap --help."
                ))
            }
        }
    }
    if o.json && (o.short || o.open) {
        return Err("--json cannot be combined with --format short or --open".into());
    }
    if !o.audit && (o.diff.is_some() || o.public) {
        return Err("Use --diff and --public with audit".into());
    }
    if o.apply.is_some()
        && (o.audit || o.json || o.short || o.tests || o.open || o.html || !o.flags.is_empty())
    {
        return Err("Use cargo borrowmap apply <number> by itself".into());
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
fn cargo(root: &Path) -> Command {
    let mut c = Command::new("cargo");
    c.current_dir(root)
        .stdin(Stdio::null())
        .env("CARGO_TERM_COLOR", "never");
    c
}
fn checked(command: &mut Command) -> Result<Vec<u8>> {
    let out = command.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}
fn metadata(path: &Path) -> Result<Value> {
    let bytes = checked(cargo(path).args(["metadata", "--format-version=1", "--no-deps"]))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid Cargo metadata ({e})"))
}
fn open(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let app = "open";
    #[cfg(windows)]
    let app = "explorer.exe";
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let app = "xdg-open";
    Command::new(app)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't open {} ({e})", path.display()))?;
    Ok(())
}

fn run() -> Result<i32> {
    let opt = parse()?;
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let start = match &opt.manifest {
        Some(m) if m.is_file() && m.file_name().is_some_and(|s| s == "Cargo.toml") => m
            .canonicalize()
            .map_err(|e| e.to_string())?
            .parent()
            .unwrap()
            .to_owned(),
        Some(_) => return Err("--manifest-path must name a Cargo.toml file".into()),
        None => cwd,
    };
    let original = metadata(&start)?;
    let root = Path::new(
        original["workspace_root"]
            .as_str()
            .ok_or("Missing workspace root")?,
    );
    let _guard = workspace::lock(root)?;
    if let Some(n) = opt.apply {
        apply::run(root, n)?;
        println!("Applied fix {n}. Review the diff and rerun your check.");
        return Ok(0);
    }
    if let Err(e) = apply::invalidate(root) {
        eprintln!("Cannot invalidate apply receipt: {e}")
    }
    let (scratch, inputs) = workspace::sync_project(root, &original)?;
    let dir = root.join("target/borrowmap");
    let relative = start
        .strip_prefix(root)
        .map_err(|_| "Start cargo borrowmap in the workspace or use --manifest-path")?;
    let inside = scratch.join(relative);
    let info = metadata(&inside)?;
    if Path::new(info["workspace_root"].as_str().unwrap_or_default()) != scratch {
        return Err("The scratch workspace resolved outside its directory".into());
    }
    let v = checked(
        Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--version")
            .current_dir(root),
    )?;
    let version = String::from_utf8_lossy(&v)
        .split_whitespace()
        .nth(1)
        .unwrap_or("unknown")
        .to_string();
    let mut ctx = lab::Lab::new(root, &scratch, &inside, &info, &opt);
    let mut report = ctx.analyze()?;
    report["by"] = json!({"judge":"rustc","version":version,"command":ctx.baseline_command()});
    report["timestamp"] = json!(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs());
    report["workspace"] = json!(root);
    report["packages"] = json!(list(&info["packages"])
        .iter()
        .map(|p| &p["name"])
        .collect::<Vec<_>>());
    let found = !list(&report["cases"]).is_empty();
    ctx.investigate(&mut report)?;
    report["inputs"] = json!(inputs);
    let page = dir.join("index.html");
    let bytes = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    workspace::write_private(&page, html::render(&report).as_bytes())?;
    workspace::write_private(&dir.join("latest.json"), &bytes)?;
    if let Err(e) = apply::seal(root, &bytes) {
        eprintln!("Apply unavailable: {e}");
    }
    if opt.json {
        println!("{report}");
    } else {
        terminal::summary(
            root,
            &report,
            opt.short,
            (opt.html || opt.open).then_some(page.as_path()),
        );
    }
    if opt.open {
        open(&page)?
    }
    Ok(i32::from(found))
}

fn collect(out: &Output, meta: &Value, root: &Path) -> Result<Value> {
    let package_ids: BTreeMap<_, _> = list(&meta["packages"])
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p["name"].as_str()?)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut cases = Vec::new();
    let mut other = Vec::new();
    let mut finished = None;
    let mut failed = BTreeSet::new();
    let mut compiled = BTreeSet::new();
    for line in out.stdout.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let Ok(record) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if record["reason"] == "build-finished" {
            finished = record["success"].as_bool();
        }
        if record["reason"] == "compiler-artifact"
            && !list(&record["target"]["kind"])
                .iter()
                .any(|k| k == "custom-build")
        {
            if let Some(pkg) = record["package_id"]
                .as_str()
                .and_then(|id| package_ids.get(id))
            {
                compiled.insert(*pkg);
            }
        }
        if record["reason"] != "compiler-message" {
            continue;
        }
        let package = package_ids
            .get(record["package_id"].as_str().unwrap_or_default())
            .copied()
            .unwrap_or("dependency");
        let message = &record["message"];
        if message["level"] != "error" {
            continue;
        }
        failed.insert(package);
        if !seen.insert((
            package,
            message["rendered"].clone().to_string(),
            message["spans"].to_string(),
        )) {
            continue;
        }
        if let Some(mut case) = diagnostic(root, package, message) {
            if case["kind"] == "other" {
                other.push(case);
                continue;
            }
            if !ids.insert(case["id"].to_string()) {
                case["id"] = json!(format!("{}:{}", case["id"].as_str().unwrap(), cases.len()));
            }
            cases.push(case);
        } else {
            // An unlocated fatal error can suppress a diagnostic. Its absence
            // in a later check would otherwise look like a successful edit.
            return Err(format!(
                "Compiler error without a usable span in {package}: {}",
                message["message"]
            ));
        }
    }
    if finished != Some(out.status.success())
        || (!out.status.success() && cases.is_empty() && other.is_empty())
    {
        return Err(format!(
            "Cargo did not finish checking this workspace.\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    cases.sort_by_cached_key(|case| {
        let pin = list(&case["pins"])
            .iter()
            .find(|p| p["primary"] == true)
            .expect("a compiler case has a primary span");
        (
            pin["file"].as_str().unwrap_or_default().to_owned(),
            pin["line"].as_u64(),
            pin["col"].as_u64(),
        )
    });
    Ok(
        json!({"version":3,"schema":3,"cases":cases,"other":other,"ok":out.status.success(),
        "compiled_packages":compiled,"failed_packages":failed,"outside":[]}),
    )
}

fn main() {
    match run() {
        Ok(status) => std::process::exit(status),
        Err(e) => {
            eprintln!("BorrowMap: {e}");
            std::process::exit(2)
        }
    }
}
