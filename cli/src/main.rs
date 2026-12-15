//! Check with the developer's compiler. All trial edits stay in a private copy.
mod args;
mod cache;
mod lab;
use args::{parse, Options};
mod runner;
mod terminal;
use cargo_borrowmap::{apply, diagnostic, html, list, workspace};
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
    let mut launcher = Command::new(app)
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
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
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

fn first_cause(root: &Path, opt: &Options, report: &Value) {
    if !opt.json && !opt.audit && !opt.short && !opt.summary {
        if let Some(case) = list(&report["cases"]).first() {
            terminal::cause(root, case);
        }
    }
}

fn run() -> Result<i32> {
    let mut opt = parse()?;
    runner::install()?;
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
                println!(
                    "Undid {} in {}.",
                    terminal::clean(&result.numbers),
                    terminal::clean(&result.files.join(", "))
                );
                if result.preserved {
                    println!("Preserved edits outside the changed lines.");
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
                    .flat_map(|c| list(&c["fixes"]))
                    .find(|f| {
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
                let inputs =
                    serde_json::from_value(report["inputs"].clone()).map_err(|e| e.to_string())?;
                if workspace::verify_inputs(&root, &inputs).is_err() {
                    println!("Sources changed · read-only snapshot. Run cargo borrowmap again before applying.");
                }
            }
            if selected.len() > 1 {
                let mut seen = BTreeSet::new();
                if selected
                    .iter()
                    .flat_map(|f| list(&f["addresses"]))
                    .filter_map(Value::as_str)
                    .any(|id| !seen.insert(id))
                {
                    println!("Individual previews. Choose one alternative per diagnostic.");
                } else {
                    println!("Individual previews. The combination has not been checked.");
                }
            }
            for fix in selected {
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
            if req.numbers.len() > 1 || plan.choices().any(|f| f["batch"].as_u64().unwrap_or(1) > 1)
            {
                recheck(&root, &plan)?;
            }
            runner::checkpoint()?;
            let id = plan.report["report_id"].as_str().unwrap_or_default();
            if req.token.is_none() {
                println!(
                    "Using the latest report {}. Pin a specific analysis with --report ID.",
                    terminal::clean(id)
                );
                for choice in plan.choices() {
                    println!(
                        "  {} · {}",
                        choice["number"],
                        terminal::clean(choice["title"].as_str().unwrap_or_default())
                    );
                }
            }
            if plan.report["git"]["dirty"] == true {
                eprintln!("This workspace had uncommitted changes when analyzed. Undo preserves edits outside the applied lines.");
            }
            apply::commit(&root, &plan)?;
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
    let started = SystemTime::now();
    let original = metadata(&start)?;
    opt.resolve_profile(&original)?;
    let root = Path::new(
        original["workspace_root"]
            .as_str()
            .ok_or("Missing workspace root")?,
    );
    let _guard = workspace::lock(root)?;
    let dir = root.join("target/borrowmap");
    // On Windows a canonical --manifest-path may carry the extended
    // path prefix while Cargo returns an ordinary drive path.
    let relative = match start.strip_prefix(root) {
        Ok(rel) => rel.to_owned(),
        Err(_) => {
            let from = start.canonicalize().map_err(|e| e.to_string())?;
            let base = root.canonicalize().map_err(|e| e.to_string())?;
            from.strip_prefix(base)
                .map_err(|_| "Start cargo borrowmap in the workspace or use --manifest-path")?
                .to_owned()
        }
    };
    let relative = relative.as_path();
    if !opt.short && !opt.json {
        let start_ctx = lab::Lab::new(root, root, &start, &original, &opt);
        terminal::scope(&start_ctx.selection(&Value::Null), &opt);
    }
    let locked = root
        .join("Cargo.lock")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file());
    // Workspace build scripts and proc macros may write files next to
    // their manifest. Keep those, and unlocked builds, in the private copy.
    let warm = if locked
        && !list(&original["packages"])
            .iter()
            .flat_map(|p| list(&p["targets"]))
            .any(|t| {
                list(&t["kind"])
                    .iter()
                    .any(|k| k == "custom-build" || k == "proc-macro")
            }) {
        lab::Lab::new(root, root, &start, &original, &opt)
            .warm_baseline()
            .ok()
    } else {
        None
    };
    if let Some((report, _, _)) = &warm {
        first_cause(root, &opt, report);
    }
    let needs_scratch = opt.audit
        || opt.tests
        || warm
            .as_ref()
            .is_none_or(|(report, _, _)| !list(&report["cases"]).is_empty());
    let mut retained_units = 0;
    let (scratch, inputs, info, seeded) = if needs_scratch {
        let (scratch, inputs) = workspace::sync_project(root, &original)?;
        if warm.is_some() {
            // A second editor may save between the real check and the mirror.
            // Do not generate patches against offsets from that older input.
            for path in inputs.keys() {
                if root
                    .join(path)
                    .symlink_metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|mtime| mtime > started && mtime <= SystemTime::now())
                {
                    return Err(format!("Workspace input changed during cargo check ({path}). Run cargo borrowmap again."));
                }
            }
        }
        let info = metadata(&scratch.join(relative))?;
        if Path::new(info["workspace_root"].as_str().unwrap_or_default()) != scratch {
            return Err("The scratch workspace resolved outside its directory".into());
        }
        let seeds = if let (Some((_, out, _)), Some(target)) =
            (&warm, original["target_directory"].as_str())
        {
            cache::Seeds::seed(&out.stdout, Path::new(target), &scratch)
        } else {
            cache::Seeds::default()
        };
        if locked && warm.is_none() {
            if let Some(target) = original["target_directory"].as_str() {
                retained_units = cache::cold_start(root, &scratch, Path::new(target));
            }
        }
        (scratch, inputs, info, seeds)
    } else {
        (
            root.to_owned(),
            workspace::Inputs::new(),
            original.clone(),
            cache::Seeds::default(),
        )
    };
    let inside = scratch.join(relative);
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
    let mut report = match warm {
        Some((mut baseline, _, trace)) => {
            baseline["baseline"] = json!("workspace-locked");
            ctx.inherit(trace);
            baseline
        }
        None => {
            let mut r = ctx.analyze()?;
            r["baseline"] = json!("scratch");
            first_cause(root, &opt, &r);
            r
        }
    };
    report["selection"] = ctx.selection(&report);
    report["seeded_units"] = json!(seeded.len() + retained_units);
    report["retained_units"] = json!(retained_units);
    report["by"] = json!({"judge":"rustc","version":version,"command":args::display_command(),"check":ctx.baseline_command()});
    report["invocation"] = json!({"cwd":relative,"flags":opt.flags,"profile":opt.profile,"tests":opt.tests,"test_timeout":opt.timeout(),"test_scope":opt.test_scope.as_str(),"unit_only":opt.unit_only});
    report["report_id"] = json!(
        &apply::hash(
            format!(
                "{}-{:?}-{}",
                root.display(),
                SystemTime::now(),
                std::process::id()
            )
            .as_bytes()
        )[..16]
    );
    report["timestamp"] = json!(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs());
    report["workspace"] = json!(root);
    if let Some(state) = git_state(root) {
        report["git"] = state;
    }
    report["packages"] = json!(list(&info["packages"])
        .iter()
        .map(|p| &p["name"])
        .collect::<Vec<_>>());
    let investigation = ctx.investigate(&mut report);
    drop(seeded);
    if needs_scratch {
        cache::trim_trials(root);
    }
    investigation?;
    if needs_scratch {
        if let Some(bytes) = cache::scratch_bytes(&scratch) {
            report["scratch_bytes"] = json!(bytes);
        }
    }
    if let Some(checked) = report["trace"][0]["command"].as_str() {
        report["by"]["check"] = json!(checked);
    }
    let found = !opt.audit && !list(&report["cases"]).is_empty();
    report["inputs"] = json!(inputs);
    let page = dir.join("index.html");
    let bytes = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    let body = html::render(&report);
    runner::checkpoint()?;
    workspace::write_private(&page, body.as_bytes())?;
    workspace::write_private(&dir.join("latest.json"), &bytes)?;
    if let Err(e) = apply::seal(root, &bytes) {
        eprintln!("Apply unavailable: {e}");
    }
    if opt.json {
        println!("{report}");
    } else {
        terminal::summary(root, &report, &opt, &page);
    }
    if opt.open {
        if let Err(error) = open(&page) {
            eprintln!(
                "BorrowMap: {}. Open the saved report manually.",
                terminal::clean(&error)
            );
        }
    }
    Ok(if found {
        1
    } else if !list(&report["other"]).is_empty() {
        3
    } else {
        0
    })
}

// Two disjoint text changes may conflict semantically. Reuse the
// authenticated selection, including its features and working directory.
fn recheck(root: &Path, plan: &apply::Plan) -> Result<()> {
    let invocation = &plan.report["invocation"];
    let opt = Options {
        flags: serde_json::from_value(invocation["flags"].clone()).map_err(|e| e.to_string())?,
        tests: invocation["tests"] == true,
        test_timeout: invocation["test_timeout"].as_u64(),
        test_scope: args::TestScope::parse(
            invocation["test_scope"].as_str().unwrap_or("selected"),
        )?,
        unit_only: invocation["unit_only"] == true,
        audit: plan.report["audit"] == true,
        ..Default::default()
    };
    let original = metadata(root)?;
    let (scratch, _) = workspace::sync_project(root, &original)?;
    let inside = scratch.join(
        invocation["cwd"]
            .as_str()
            .ok_or("Missing check directory")?,
    );
    let meta = metadata(&inside)?;
    if Path::new(meta["workspace_root"].as_str().unwrap_or_default()) != scratch {
        return Err("Unexpected check directory".into());
    }
    let result = lab::Lab::new(root, &scratch, &inside, &meta, &opt).verify_plan(plan);
    cache::trim_trials(root);
    result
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
        if message["level"] != "error" {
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
        json!({"version":4,"schema":4,"cases":cases,"other":other,"ok":out.status.success(),
        "active_features":active_features,"warnings":warnings.into_values().collect::<Vec<_>>(), "compiled_packages":compiled,"failed_packages":failed,"outside":[]}),
    )
}

fn main() {
    match run() {
        Ok(status) => std::process::exit(status),
        Err(_) if runner::cancelled() => {
            eprintln!(
                "BorrowMap stopped after {}s. No new report was saved.",
                runner::elapsed().as_secs()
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
