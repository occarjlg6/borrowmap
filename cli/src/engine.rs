//! One operation at a time. Every caller, including the terminal worker,
//! takes the same workspace lock and uses the same publication and edit gates.
use super::*;
use std::path::PathBuf;

pub struct Snapshot {
    pub root: PathBuf,
    pub report: Value,
    pub warning: Option<String>,
}
impl Snapshot {
    pub fn status(&self) -> i32 {
        if self.report["matrix"]["partial"] == true {
            2
        } else if self.report["audit"] != true && !list(&self.report["cases"]).is_empty() {
            1
        } else if !list(&self.report["other"]).is_empty() {
            3
        } else {
            0
        }
    }
    pub fn page(&self) -> PathBuf {
        self.root.join("target/borrowmap/index.html")
    }
}

pub fn saved(start: &Path, id: Option<&str>) -> Result<Snapshot> {
    let root = apply::locate(start)?;
    let _guard = workspace::lock(&root)?;
    read(&root, id)
}

/// Call under the workspace lock after an unsuccessful edit. A conflicting
/// selection can be corrected in place. Stale evidence needs a new analysis.
pub fn still_current(root: &Path, id: &str) -> bool {
    read(root, Some(id)).is_ok_and(|view| !view.report["application"].is_object())
}

fn read(root: &Path, id: Option<&str>) -> Result<Snapshot> {
    let mut report = apply::snapshot(root, id)?;
    let mut warning = None;
    if !report["application"].is_object() {
        if let Err(reason) = apply::verify_snapshot(root, &report) {
            report["application"] = json!({"state":"stale","numbers":[]});
            warning = Some(reason);
        }
    }
    Ok(Snapshot {
        root: root.to_owned(),
        report,
        warning,
    })
}

fn first_cause(root: &Path, opt: &Options, report: &Value) {
    if !opt.json && !opt.audit && !opt.short && !opt.summary {
        if let Some(case) = list(&report["cases"]).first() {
            if opt.run.interactive() {
                opt.run.event(runner::Event::First(case.clone()));
            } else {
                terminal::cause(root, case);
            }
        }
    }
}

pub fn analyze(start: &Path, mut opt: Options) -> Result<Snapshot> {
    let original = metadata(start, &opt.run)?;
    opt.resolve_profile(&original)?;
    let root = Path::new(
        original["workspace_root"]
            .as_str()
            .ok_or("Missing workspace root")?,
    );
    let _guard = workspace::lock(root)?;
    storage::begin(root, &opt.run, opt.limit())?;
    // An extra inventory catches additions and clean warm runs, which have
    // no mirror. Keep larger workspaces usable with the existing hash checks.
    let initial = workspace::inventory(root, || opt.run.cancelled()).ok();
    opt.run.checkpoint()?;

    let outcome = if opt.matrix {
        matrix::execute(start, root, &original, &opt)
    } else {
        analyze_row(start, root, &original, &opt, false)
    };
    // Finish before propagation, including errors/cancellation. The lock
    // remains held through report publication.
    let retained = storage::finish(root, opt.limit());
    let (mut report, inputs) = outcome?;
    report["invocation"]["cache_mib"] = json!(opt.limit() / 1024 / 1024);
    match retained {
        Ok((before, after)) => {
            report["scratch_bytes"] = json!(after);
            report["scratch_evicted_bytes"] = json!(before.saturating_sub(after));
        }
        Err(reason) => {
            report.as_object_mut().unwrap().remove("scratch_bytes");
            report["scratch_warning"] = json!(reason);
            if !opt.run.interactive() {
                eprintln!(
                    "BorrowMap: Cache cleanup skipped. {}",
                    terminal::clean(&reason)
                );
            }
        }
    }
    if let Some(initial) = &initial {
        report["input_names"] = json!(initial.names);
        if inputs.is_empty() {
            report["input_stamps"] = json!(initial.stamps);
        }
    }
    report["inputs"] = json!(inputs);
    // Let offline maintenance recognize a workspace member. Never infer
    // membership from an arbitrary Cargo.toml found by the source mirror.
    report["member_manifests"] = json!(list(&original["packages"])
        .iter()
        .filter_map(|p| p["manifest_path"].as_str())
        .filter_map(|p| Path::new(p).strip_prefix(root).ok()?.to_str())
        .map(workspace::report_path)
        .collect::<Vec<_>>());
    // A long audit can outlive the age shown in the header. Date the
    // result after all trials and matrix rows, just before publication.
    report["timestamp"] = json!(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs());
    let warning = apply::publish(root, &mut report, opt.open || opt.html, || {
        opt.run.checkpoint()?;
        if let Some(initial) = &initial {
            if &workspace::inventory(root, || opt.run.cancelled())? != initial {
                return Err(
                    "Workspace inputs changed during analysis. Refresh to check the saved files."
                        .into(),
                );
            }
        }
        workspace::verify_inputs(root, &inputs)?;
        opt.run.checkpoint()
    })?;
    Ok(Snapshot {
        root: root.to_owned(),
        report,
        warning,
    })
}

// Matrix rows share the workspace lock and only publish after merging.
pub fn analyze_row(
    start: &Path,
    root: &Path,
    original: &Value,
    opt: &Options,
    matrix_row: bool,
) -> Result<(Value, workspace::Inputs)> {
    let started = SystemTime::now();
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
        let start_ctx = lab::Lab::new(root, root, start, original, opt);
        let selection = start_ctx.selection(&Value::Null);
        if opt.run.interactive() {
            opt.run.event(runner::Event::Scope(selection));
        } else {
            terminal::scope(&selection, opt);
        }
    }
    let locked = root
        .join("Cargo.lock")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file());
    // Reuse a real, existing Cargo build only. A lockfile alone is common
    // in a fresh clone. Polluting its target would leave an ordinary Cargo
    // build which even clean --all must preserve. Keep low-storage checks,
    // command-line config overrides and custom build roots private too.
    let target = root.join("target");
    let warm = if !matrix_row
        && locked
        && opt.limit() > 0
        && !opt.flags.iter().any(|a| a == "--config" || a.starts_with("--config="))
        && original["target_directory"].as_str().is_some_and(|p| Path::new(p) == target)
        && target.join("debug").symlink_metadata().is_ok_and(|m| workspace::direct(&m) && m.is_dir())
        && [".cargo-lock", ".cargo-build-lock"].iter().any(|name| target.join("debug").join(name).symlink_metadata().is_ok_and(|m| workspace::ordinary(&m)))
        // Workspace build scripts and proc macros may write beside their manifest.
        && !list(&original["packages"])
            .iter()
            .flat_map(|p| list(&p["targets"]))
            .any(|t| {
                list(&t["kind"])
                    .iter()
                    .any(|k| k == "custom-build" || k == "proc-macro")
            }) {
        lab::Lab::new(root, root, start, original, opt)
            .warm_baseline()
            .ok()
    } else {
        None
    };
    if let Some((report, _, _)) = &warm {
        first_cause(root, opt, report);
    }
    // A lazy test request only matters once a fix compiled. A clean check
    // on a warm build stays one cargo check with no private copy.
    let needs_scratch = opt.audit
        || (opt.tests && !opt.lazy_tests)
        || warm
            .as_ref()
            .is_none_or(|(report, _, _)| !list(&report["cases"]).is_empty());
    let mut retained_units = 0;
    let (scratch, inputs, info, seeded) = if needs_scratch {
        let (scratch, inputs) = workspace::sync_project(root, original)?;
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
        let info = metadata(&scratch.join(relative), &opt.run)?;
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
                retained_units = cache::cold_start(&opt.run, root, &scratch, Path::new(target));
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
    let mut cmd = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    cmd.arg("--version").current_dir(root);
    let v = checked(cmd, &opt.run, "Read rustc version")?;
    let version = String::from_utf8_lossy(&v)
        .split_whitespace()
        .nth(1)
        .unwrap_or("unknown")
        .to_string();
    let mut ctx = lab::Lab::new(root, &scratch, &inside, &info, opt);
    let mut report = match warm {
        Some((mut baseline, _, trace)) => {
            baseline["baseline"] = json!("workspace-locked");
            ctx.inherit(trace);
            baseline
        }
        None => {
            let mut r = ctx.analyze()?;
            r["baseline"] = json!("scratch");
            first_cause(root, opt, &r);
            r
        }
    };
    report["selection"] = ctx.selection(&report);
    report["seeded_units"] = json!(seeded.len() + retained_units);
    report["retained_units"] = json!(retained_units);
    report["by"] = json!({"judge":"rustc","version":version,"command":if opt.run.interactive(){opt.plain_command()}else{args::display_command()},"check":ctx.baseline_command()});
    report["invocation"] = json!({"plain":opt.plain_command(),"audit":opt.audit,"public":opt.public,"diff":opt.diff,"cwd":relative,"flags":opt.flags,"profile":opt.profile,"tests":opt.tests,"test_timeout":opt.timeout(),"test_scope":opt.test_scope.as_str(),"unit_only":opt.unit_only,"lazy_tests":opt.lazy_tests});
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
    if matrix_row && needs_scratch {
        if let Some(bytes) = cache::scratch_bytes(&scratch) {
            report["scratch_bytes"] = json!(bytes);
        }
    }
    if let Some(checked) = report["trace"][0]["command"].as_str() {
        report["by"]["check"] = json!(checked);
    }
    Ok((report, inputs))
}

pub fn commit(root: &Path, plan: &apply::Plan, run: &runner::Run) -> Result<()> {
    if plan.needs_recheck() {
        let limit = plan.report["invocation"]["cache_mib"]
            .as_u64()
            .unwrap_or(storage::DEFAULT_MIB);
        storage::begin(root, run, limit.saturating_mul(1024 * 1024))?;
        let result = recheck(root, plan, run);
        let cleanup = storage::finish(root, limit.saturating_mul(1024 * 1024));
        result?;
        cleanup?;
    }
    run.checkpoint()?;
    apply::commit(root, plan)
}

// Two disjoint text changes may conflict semantically. Reuse the
// authenticated selection, including its features and working directory.
fn recheck(root: &Path, plan: &apply::Plan, run: &runner::Run) -> Result<()> {
    let invocation = &plan.report["invocation"];
    let opt = Options {
        run: run.clone(),
        cache_mib: invocation["cache_mib"].as_u64(),
        flags: serde_json::from_value(invocation["flags"].clone()).map_err(|e| e.to_string())?,
        tests: invocation["tests"] == true,
        test_timeout: invocation["test_timeout"].as_u64(),
        test_scope: args::TestScope::parse(
            invocation["test_scope"].as_str().unwrap_or("selected"),
        )?,
        unit_only: invocation["unit_only"] == true,
        lazy_tests: invocation["lazy_tests"] == true,
        audit: plan.report["audit"] == true,
        ..Default::default()
    };
    let original = metadata(root, run)?;
    let (scratch, _) = workspace::sync_project(root, &original)?;
    let inside = scratch.join(
        invocation["cwd"]
            .as_str()
            .ok_or("Missing check directory")?,
    );
    let meta = metadata(&inside, run)?;
    if Path::new(meta["workspace_root"].as_str().unwrap_or_default()) != scratch {
        return Err("Unexpected check directory".into());
    }
    let result = lab::Lab::new(root, &scratch, &inside, &meta, &opt).verify_plan(plan);
    cache::trim_trials(root);
    result
}

pub fn export(
    start: &Path,
    token: Option<&str>,
    redacted: bool,
    query: Option<&str>,
) -> Result<PathBuf> {
    let root = apply::locate(start)?;
    let _guard = workspace::lock(&root)?;
    let mut view = read(&root, token)?;
    if let Some(query) = query {
        crate::filter::subset(&mut view.report, query)?;
    }
    let file = if redacted {
        "redacted.html"
    } else if query.is_some() {
        "filtered.html"
    } else {
        "index.html"
    };
    let html = if redacted {
        cargo_borrowmap::html::redacted(&view.report)
    } else {
        cargo_borrowmap::html::render(&view.report)
    };
    apply::write_export(&root, file, html)
}
