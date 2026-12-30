//! Check with the developer's compiler. All trial edits stay in a private copy.
mod args;
mod cache;
mod engine;
mod filter;
mod guide;
mod lab;
mod matrix;
mod tui;
use args::{parse, Options};
mod runner;
mod storage;
mod terminal;
mod words;
use cargo_borrowmap::{apply, diagnostic, list, workspace};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

fn cargo(root: &Path) -> Command {
    let mut c = Command::new("cargo");
    c.current_dir(root)
        .stdin(Stdio::null())
        .env("CARGO_TERM_COLOR", "never");
    c
}
fn checked(command: Command, run: &runner::Run, phase: &str) -> Result<Vec<u8>> {
    let out = runner::run(run, command, phase, true, None).map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}
fn metadata(path: &Path, run: &runner::Run) -> Result<Value> {
    let mut cmd = cargo(path);
    cmd.args(["metadata", "--format-version=1", "--no-deps"]);
    let bytes = checked(cmd, run, "Read Cargo workspace")?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid Cargo metadata ({e})"))
}
fn open(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let app = "open";
    #[cfg(windows)]
    let app = "explorer.exe";
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let app = "xdg-open";
    // Avoid implicit current-directory executable lookup in a checkout.
    // Always give the OS a single absolute path, without a shell.
    #[cfg(windows)]
    let executable = env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(app));
    #[cfg(not(windows))]
    let executable = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(app))
        .find(|file| file.is_file());
    let executable = executable.ok_or_else(|| format!("{app} unavailable"))?;
    let parent = path
        .parent()
        .filter(|d| d.is_absolute())
        .ok_or("Expected an absolute page path")?;
    let mut launcher = Command::new(executable)
        .current_dir(parent)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't open {} with {app} ({e})", path.display()))?;
    // xdg-open can either fail immediately (a headless machine) or
    // stay attached to the browser. Windows Explorer has no reliable
    // status code for a request handed off to an existing process.
    if !cfg!(windows) {
        for _ in 0..10 {
            if let Some(status) = launcher.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err(format!(
                        "{app} could not open {} ({status})",
                        path.display()
                    ));
                }
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    // An opener that stays alive past the handoff should not leave a
    // zombie in an interactive session.
    let _ = std::thread::Builder::new()
        .name("borrowmap-opener".into())
        .spawn(move || {
            let _ = launcher.wait();
        });
    Ok(())
}

// Optional context for a read-only snapshot. Avoid refreshing Git's index or
// scanning untracked build artifacts. No source or remote URL is collected.
fn git_state(root: &Path) -> Option<Value> {
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(root)
            .stdin(Stdio::null())
            .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
            .args(args)
            .output()
            .ok()?;
        out.status.success().then_some(out.stdout)
    };
    let id = String::from_utf8(run(&["rev-parse", "--short", "--verify", "HEAD"])?).ok()?;
    let head = id.trim();
    if !(4..=64).contains(&head.len()) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dirty = run(&[
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--ignore-submodules=all",
    ])
    .map(|s| !s.is_empty());
    Some(json!({"head":head,"dirty":dirty}))
}

fn run(run: &runner::Run) -> Result<i32> {
    let mut opt = parse()?;
    runner::install()?;
    opt.run = run.clone();
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let start = match &opt.manifest {
        Some(m)
            if opt.storage.is_some()
                && !m
                    .symlink_metadata()
                    .is_ok_and(|meta| workspace::direct(&meta) && meta.is_file()) =>
        {
            return Err("Cache commands need a regular Cargo.toml file.".into());
        }
        Some(m) if m.is_file() && m.file_name().is_some_and(|s| s == "Cargo.toml") => m
            .canonicalize()
            .map_err(|e| e.to_string())?
            .parent()
            .unwrap()
            .to_owned(),
        Some(_) => return Err("--manifest-path must name a Cargo.toml file".into()),
        None => cwd,
    };
    if let Some(action) = opt.storage {
        return storage::command(&start, action, &opt);
    }
    if opt.plan {
        return matrix::preview(&start, opt);
    }
    if opt.report {
        let path = engine::export(&start, None, opt.redacted, opt.filter.as_deref())?;
        println!("{}", terminal::clean(&path.to_string_lossy()));
        if !opt.redacted {
            eprintln!("Private snapshot. Check for source, paths and logs before sharing.");
        }
        if opt.open || (!opt.html && args::terminal_available()) {
            open_or_warn(&path);
        }
        return Ok(0);
    }
    if opt.screen()? {
        match tui::launch(&start, opt.clone())? {
            Some(code) => return Ok(code),
            None => eprintln!("BorrowMap: Full-screen controls unavailable. Using --plain."),
        }
    }
    if opt.saved() {
        let mut view = engine::saved(
            &start,
            opt.request.as_ref().and_then(|r| r.token.as_deref()),
        )?;
        if let Some(query) = &opt.filter {
            filter::subset(&mut view.report, query)?;
            println!(
                "Filtered · {} of {} findings",
                view.report["subset"]["matches"], view.report["subset"]["total"]
            );
            if view.report["subset"]["matches"] == 0 {
                return Ok(0);
            }
        }
        terminal::saved(&view, &opt);
        return Ok(0);
    }
    if let Some(req) = &opt.request {
        let root = apply::locate(&start)?;
        let _guard = workspace::lock(&root)?;
        if req.undo {
            let mode = if req.forget {
                apply::Undo::Forget
            } else if req.preview {
                apply::Undo::Preview
            } else {
                apply::Undo::Restore
            };
            let result = apply::undo(&root, req.token.as_deref(), mode)?;
            if req.forget {
                println!("Forgot the last apply. No sources changed.");
            } else if req.preview {
                println!(
                    "Undo preview · report {}",
                    terminal::clean(&result.report_id)
                );
                terminal::patch(&result.patch);
                println!("No sources changed.");
            } else {
                let files = terminal::clean(&result.files.join(", "));
                if result.preserved {
                    println!("Undone in {files}. Your later edits are still there.");
                } else {
                    let be = if result.files.len() == 1 { "is" } else { "are" };
                    println!("Undone. {files} {be} as before the last save.");
                }
            }
            return Ok(0);
        }
        // A read-only view can include alternatives and consumed reports.
        // None of these choices construct an applicable Plan.
        if req.compare {
            let report = apply::snapshot(&root, req.token.as_deref())?;
            let mut selected = vec![];
            for id in &req.handles {
                let f = list(&report["cases"])
                    .iter()
                    .flat_map(|c| list(&c["fixes"]).iter().map(move |f| (c, f)))
                    .find(|(_, f)| {
                        f["review_id"] == *id
                            || f["number"].as_u64().is_some_and(|n| n.to_string() == *id)
                    })
                    .ok_or_else(|| format!("No change {id} in this report."))?;
                selected.push(f);
            }
            let state = &report["application"];
            if state.is_object() {
                let label = match state["state"].as_str() {
                    Some("applied" | "forgotten") => "Applied",
                    Some("undone") => "Undone",
                    _ => "Sources changed after undo",
                };
                println!(
                    "{label} · read-only snapshot. Run cargo borrowmap again before applying."
                );
            } else {
                if apply::verify_snapshot(&root, &report).is_err() {
                    println!("Sources changed · read-only snapshot. Run cargo borrowmap again before applying.");
                }
            }
            if selected.len() > 1 {
                let mut seen = BTreeSet::new();
                if selected
                    .iter()
                    .flat_map(|(_, f)| list(&f["addresses"]))
                    .filter_map(Value::as_str)
                    .any(|id| !seen.insert(id))
                {
                    println!("Individual previews. Choose one alternative per diagnostic.");
                } else {
                    println!("Individual previews. The combination has not been checked.");
                }
            }
            for (case, fix) in selected {
                terminal::show_configurations(&report, case, fix);
                terminal::show(fix);
            }
            return Ok(0);
        }
        let plan = apply::load(&root, &req.numbers, req.token.as_deref())?;
        if req.preview {
            eprintln!("Apply preflight passed. No sources changed. Cargo did not run.");
            for fix in plan.choices() {
                terminal::show(fix);
            }
            if req.numbers.len() > 1 {
                println!("Individual previews. Applying will check the combination in scratch.");
            }
        } else {
            let id = plan.report["report_id"].as_str().unwrap_or_default();
            if req.token.is_none() {
                terminal::latest(id, plan.choices());
            }
            if plan.report["git"]["dirty"] == true {
                eprintln!("This workspace had uncommitted changes when analyzed. Undo preserves edits outside the applied lines.");
            }
            engine::commit(&root, &plan, &opt.run)?;
            let numbers = req
                .numbers
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "Applied {} {numbers}. Review the diff, run cargo fmt --check and rerun your check.",
                if req.numbers.len() == 1 {
                    "fix"
                } else {
                    "fixes"
                }
            );
            println!(
                "Undo with cargo borrowmap undo --report {}{}",
                terminal::clean(id),
                terminal::clean(
                    plan.report["selection"]["manifest_suffix"]
                        .as_str()
                        .unwrap_or_default()
                )
            );
        }
        return Ok(0);
    }
    let view = engine::analyze(&start, opt.clone())?;
    if let Some(reason) = &view.warning {
        eprintln!(
            "Read-only report. Show and apply unavailable. {}",
            terminal::clean(reason)
        );
    }
    if opt.json {
        println!("{}", view.report);
    } else {
        terminal::summary(&view.root, &view.report, &opt, &view.page());
    }
    if opt.open {
        open_or_warn(&view.page());
    }
    Ok(view.status())
}

fn open_or_warn(page: &Path) {
    if let Err(error) = open(page) {
        eprintln!(
            "BorrowMap: {}. Open the saved report manually at {}.",
            terminal::clean(&error),
            terminal::clean(&page.to_string_lossy())
        );
    }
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
    let mut active_features = BTreeMap::<String, BTreeSet<String>>::new();
    let mut warnings = BTreeMap::new();
    for line in out.stdout.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let Ok(mut record) = serde_json::from_slice::<Value>(line) else {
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
                active_features
                    .entry((*pkg).to_string())
                    .or_default()
                    .extend(
                        list(&record["features"])
                            .iter()
                            .filter_map(|s| s.as_str().map(str::to_owned)),
                    );
            }
        }
        if record["reason"] != "compiler-message" {
            continue;
        }
        let package = package_ids
            .get(record["package_id"].as_str().unwrap_or_default())
            .copied()
            .unwrap_or("dependency");
        let message = &mut record["message"];
        if message["level"] == "warning" && package != "dependency" {
            cargo_borrowmap::normalize_paths(root, message);
            if let Some(code) = message["code"]["code"].as_str() {
                let span = list(&message["spans"])
                    .iter()
                    .find(|p| p["is_primary"] == true)
                    .unwrap_or(&Value::Null);
                let file = span["file_name"].as_str().unwrap_or_default();
                let start = span["byte_start"].as_u64().unwrap_or_default();
                warnings.insert((package, code.to_owned(), file.to_owned(), start),
                    json!({"package":package,"code":code,"file":file,"byte_start":start,"line":span["line_start"],"message":message["message"]}));
            }
            continue;
        }
        if message["level"] != "error" || cargo_borrowmap::closing(message) {
            continue;
        }
        cargo_borrowmap::normalize_paths(root, message);
        failed.insert(package);
        if !seen.insert((
            package,
            message["rendered"].clone().to_string(),
            message["spans"].to_string(),
        )) {
            continue;
        }
        if let Some(mut case) = diagnostic(root, package, message) {
            case["target"] = record["target"]["name"].clone();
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
        let stderr = String::from_utf8_lossy(&out.stderr);
        // Cargo quotes the entire failed rustc invocation before the actual
        // error. Do not save that invocation in place of a target diagnostic.
        if let Some(diagnostic) = stderr.lines().map(str::trim).find(|line| {
            line.starts_with("error: error loading target specification:")
                || line.starts_with("error: could not find specification for target")
        }) {
            let message = terminal::cut(&terminal::clean(diagnostic), 240);
            return Err(format!(
                "Target unavailable. {message}. Check --target against rustc --print target-list."
            ));
        }
        return Err(format!(
            "Cargo did not finish checking this workspace.\n{}",
            stderr.trim()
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
        json!({"version":4,"schema":4,"cases":cases,"other":other,"ok":out.status.success(),
        "active_features":active_features,"warnings":warnings.into_values().collect::<Vec<_>>(), "compiled_packages":compiled,"failed_packages":failed,"outside":[]}),
    )
}

fn main() {
    let run_token = runner::Run::default();
    match run(&run_token) {
        Ok(status) => std::process::exit(status),
        Err(_) if run_token.cancelled() => {
            eprintln!(
                "BorrowMap stopped after {}s. No new report was saved.",
                run_token.elapsed().as_secs()
            );
            std::process::exit(130)
        }
        Err(e) => {
            let mut messages = e.lines();
            eprintln!(
                "BorrowMap: {}",
                terminal::clean(messages.next().unwrap_or("Command failed"))
            );
            for message in messages {
                eprintln!("  {}", terminal::clean(message));
            }
            std::process::exit(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(messages: &[Value]) -> Output {
        #[cfg(unix)]
        let status = std::os::unix::process::ExitStatusExt::from_raw(101 << 8);
        #[cfg(windows)]
        let status = std::os::windows::process::ExitStatusExt::from_raw(101);
        let mut lines: Vec<_> = messages
            .iter()
            .map(|m| json!({"reason":"compiler-message","package_id":"p","target":{"name":"p"},"message":m}).to_string())
            .collect();
        lines.push(json!({"reason":"build-finished","success":false}).to_string());
        Output {
            status,
            stdout: lines.join("\n").into_bytes(),
            stderr: vec![],
        }
    }

    #[test]
    fn the_closing_count_of_an_older_rustc_is_not_an_error_of_its_own() {
        let meta = json!({"packages":[{"id":"p","name":"p"}]});
        let run = |messages: &[Value]| collect(&failed(messages), &meta, Path::new("/none"));
        let moved = json!({"level":"error","code":{"code":"E0382"},"message":"use of moved value: `x`",
            "rendered":"error","children":[],"spans":[{"file_name":"a.rs","line_start":3,"line_end":3,
            "column_start":1,"column_end":2,"byte_start":9,"byte_end":10,"is_primary":true,"text":[]}]});
        let closing = |text: &str| json!({"level":"error","code":null,"message":text,"rendered":text,"children":[],"spans":[]});
        for text in [
            "aborting due to previous error",
            "aborting due to 1 previous error",
            "aborting due to 2 previous errors; 1 warning emitted",
        ] {
            let report = run(&[moved.clone(), closing(text)]).unwrap();
            assert_eq!(list(&report["cases"]).len(), 1, "{text}");
            assert!(list(&report["other"]).is_empty(), "{text}");
            // Alone it must not turn a failed build into an empty report.
            assert!(run(&[closing(text)]).is_err());
        }
        // Any other error without a place can hide what comes after it.
        let fatal = closing("could not write output");
        assert!(run(&[moved, fatal]).unwrap_err().contains("usable span"));
    }
}
