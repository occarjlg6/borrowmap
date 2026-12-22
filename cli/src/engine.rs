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
    let needs_scratch = opt.audit
        || opt.tests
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
    report["invocation"] = json!({"plain":opt.plain_command(),"audit":opt.audit,"public":opt.public,"diff":opt.diff,"cwd":relative,"flags":opt.flags,"profile":opt.profile,"tests":opt.tests,"test_timeout":opt.timeout(),"test_scope":opt.test_scope.as_str(),"unit_only":opt.unit_only});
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
        let tests = plan.report["invocation"]["tests"] == true;
        let (result, cleanup) =
            sandbox(root, plan, run, tests, false, |lab| lab.verify_plan(plan))?;
        result?;
        cleanup?;
    }
    run.checkpoint()?;
    apply::commit(root, plan)
}

/// Why a chosen fix stayed out of a save.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// It needs the same lines as an earlier choice, or does not compile
    /// next to it. The problem is still there, so the next check offers a
    /// fix that fits the new code.
    Clash,
    /// Tests fail with this fix.
    Tests,
    /// Tests fail with these fixes, and none of them is to blame alone.
    Together,
    /// The tests never got to a result.
    Unfinished,
}
#[derive(Clone, Debug)]
pub struct Held {
    pub number: usize,
    pub why: Why,
    pub proof: Value,
}
/// What a save wrote, what it left out and what the checks said.
#[derive(Clone, Debug, Default)]
pub struct Receipt {
    pub written: Vec<usize>,
    pub files: Vec<String>,
    pub held: Vec<Held>,
    pub proof: Value,
}

/// Check the chosen fixes as one change, test them, and write only what
/// holds up. Uses the same authenticated plan, workspace lock and undo
/// record as `apply`. Nothing is written if this returns an error.
pub fn save(
    root: &Path,
    id: &str,
    numbers: &[usize],
    tests: bool,
    run: &runner::Run,
) -> Result<Receipt> {
    let _guard = workspace::lock(root)?;
    let load = |set: &[usize]| apply::load(root, set, Some(id));
    let mut set: Vec<usize> = vec![];
    let mut held = vec![];
    for &number in numbers {
        let next = [&set[..], &[number]].concat();
        match load(&next) {
            Ok(_) => set = next,
            Err(_) if !set.is_empty() && still_current(root, id) => held.push(Held {
                number,
                why: Why::Clash,
                proof: Value::Null,
            }),
            Err(e) => return Err(e),
        }
    }
    let plan = load(&set)?;
    let tested = plan.choices().all(|f| f["tests"].is_object());
    let mut receipt = if plan.needs_recheck() || (tests && !tested) {
        let clean = plan.report["ok"] == true;
        let all = set.len();
        let (result, _) = sandbox(root, &plan, run, tests, true, |lab| {
            settle(set, clean, |part| {
                if part.len() < all {
                    run.event(runner::Event::Sifting);
                }
                lab.prove(&load(part)?, true)
            })
        })?;
        result?
    } else {
        // This exact edit already passed on its own during the analysis.
        Receipt {
            written: set,
            proof: plan.choices().next().cloned().unwrap_or_default(),
            ..Receipt::default()
        }
    };
    receipt.held.splice(0..0, held);
    run.checkpoint()?;
    if !receipt.written.is_empty() {
        let plan = load(&receipt.written)?;
        let files: BTreeSet<_> = plan.edits().filter_map(|e| e["file"].as_str()).collect();
        receipt.files = files.into_iter().map(str::to_owned).collect();
        apply::commit(root, &plan)?;
    }
    Ok(receipt)
}

fn compiles(proof: &Value) -> bool {
    proof["check"] == "ok" && !proof["advisory"].is_string()
}
fn passes(proof: &Value) -> bool {
    compiles(proof) && !cargo_borrowmap::actions::tests_block(&proof["tests"])
}

/// Find what can be saved without asking a person to debug the selection.
/// `clean` says that the project compiled before, so that a part of the
/// selection can be tested alone. `prove` compiles and tests one set.
fn settle(
    mut set: Vec<usize>,
    clean: bool,
    mut prove: impl FnMut(&[usize]) -> Result<Value>,
) -> Result<Receipt> {
    let mut seen = BTreeMap::<Vec<usize>, Value>::new();
    let mut prove = |part: &[usize]| -> Result<Value> {
        if let Some(proof) = seen.get(part) {
            return Ok(proof.clone());
        }
        let proof = prove(part)?;
        seen.insert(part.to_vec(), proof.clone());
        Ok(proof)
    };
    let mut held = vec![];
    while let Some(&last) = set.last() {
        let proof = prove(&set)?;
        if passes(&proof) {
            return Ok(Receipt {
                written: set,
                held,
                proof,
                ..Receipt::default()
            });
        }
        let hold = |number, why| Held {
            number,
            why,
            proof: proof.clone(),
        };
        if !compiles(&proof) {
            // Each fix compiled alone. Keep the choices made first.
            held.push(hold(last, Why::Clash));
            set.pop();
        } else if proof["tests"]["new_failures"].as_u64().unwrap_or(0) == 0 {
            held.extend(set.drain(..).map(|n| hold(n, Why::Unfinished)));
        } else if set.len() == 1 {
            held.push(hold(last, Why::Tests));
            set.pop();
        } else if !clean {
            // One fix alone leaves the other errors, so no test can run.
            held.extend(set.drain(..).map(|n| hold(n, Why::Together)));
        } else {
            let good = sift(&set, &mut prove, &mut held)?;
            if good.len() == set.len() {
                held.push(hold(last, Why::Together));
                set.pop();
            } else {
                set = good;
            }
        }
    }
    Ok(Receipt {
        held,
        ..Receipt::default()
    })
}

/// Halve a failing set until each fix that breaks a test stands alone.
fn sift(
    set: &[usize],
    prove: &mut impl FnMut(&[usize]) -> Result<Value>,
    held: &mut Vec<Held>,
) -> Result<Vec<usize>> {
    let (a, b) = set.split_at(set.len() / 2);
    let mut good = vec![];
    for half in [a, b] {
        let proof = prove(half)?;
        if passes(&proof) {
            good.extend_from_slice(half);
        } else if let [number] = *half {
            held.push(Held {
                number,
                why: Why::Tests,
                proof,
            });
        } else {
            good.extend(sift(half, prove, held)?);
        }
    }
    Ok(good)
}

/// Rebuild the private copy that an analysis used, including its features
/// and working directory, and judge a plan in it. The second result reports
/// the cache cleanup, which must not hide a verdict.
fn sandbox<T>(
    root: &Path,
    plan: &apply::Plan,
    run: &runner::Run,
    tests: bool,
    widen: bool,
    work: impl FnOnce(&mut lab::Lab) -> Result<T>,
) -> Result<(Result<T>, Result<()>)> {
    let invocation = &plan.report["invocation"];
    let limit = invocation["cache_mib"]
        .as_u64()
        .unwrap_or(storage::DEFAULT_MIB)
        .saturating_mul(1024 * 1024);
    storage::begin(root, run, limit)?;
    let result = (|| {
        let mut opt = Options {
            run: run.clone(),
            cache_mib: invocation["cache_mib"].as_u64(),
            flags: serde_json::from_value(invocation["flags"].clone())
                .map_err(|e| e.to_string())?,
            tests,
            test_timeout: invocation["test_timeout"].as_u64(),
            test_scope: args::TestScope::parse(
                invocation["test_scope"].as_str().unwrap_or("selected"),
            )?,
            unit_only: invocation["unit_only"] == true,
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
        // A fix can land in a package next to the one being checked. Its
        // own tests count too, so do not leave them out of a save.
        if widen
            && opt.test_scope == args::TestScope::Selected
            && lab::Lab::new(root, &scratch, &inside, &meta, &opt).outside(plan)
        {
            opt.test_scope = args::TestScope::Workspace;
        }
        let result = work(&mut lab::Lab::new(root, &scratch, &inside, &meta, &opt));
        cache::trim_trials(root);
        result
    })();
    let cleanup = storage::finish(root, limit).map(|_| ());
    Ok((result, cleanup))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn proof(compiles: bool, failures: u64) -> Value {
        json!({"check": if compiles {"ok"} else {"partial"},
            "tests": {"new_failures": failures, "incomplete": false}})
    }
    fn whys(receipt: &Receipt) -> Vec<(usize, Why)> {
        receipt.held.iter().map(|h| (h.number, h.why)).collect()
    }

    #[test]
    fn a_save_leaves_out_the_one_fix_that_breaks_a_test() {
        let mut runs = 0;
        let receipt = settle(vec![1, 2, 3, 4, 5], true, |set| {
            runs += 1;
            Ok(proof(true, set.contains(&4).into()))
        })
        .unwrap();
        assert_eq!(receipt.written, [1, 2, 3, 5]);
        assert_eq!(whys(&receipt), [(4, Why::Tests)]);
        assert_eq!(runs, 8);
    }

    #[test]
    fn fixes_that_only_fail_together_keep_the_earlier_choice() {
        let receipt = settle(vec![1, 2], true, |set| {
            Ok(proof(true, (set.len() > 1).into()))
        })
        .unwrap();
        assert_eq!(receipt.written, [1]);
        assert_eq!(whys(&receipt), [(2, Why::Together)]);
        // The compiler can also reject a pair that compiles one by one.
        let receipt = settle(vec![1, 2], false, |set| Ok(proof(set.len() == 1, 0))).unwrap();
        assert_eq!(receipt.written, [1]);
        assert_eq!(whys(&receipt), [(2, Why::Clash)]);
    }

    #[test]
    fn a_project_that_did_not_compile_cannot_blame_a_single_fix() {
        let mut runs = 0;
        let receipt = settle(vec![1, 2], false, |_| {
            runs += 1;
            Ok(proof(true, 1))
        })
        .unwrap();
        assert!(receipt.written.is_empty());
        assert_eq!(whys(&receipt), [(1, Why::Together), (2, Why::Together)]);
        assert_eq!(runs, 1);
    }

    #[test]
    fn unfinished_tests_never_count_as_a_pass_or_blame_a_fix() {
        let receipt = settle(vec![1, 2], true, |_| {
            Ok(json!({"check":"ok","tests":{"new_failures":0,"incomplete":true}}))
        })
        .unwrap();
        assert!(receipt.written.is_empty());
        assert!(receipt.held.iter().all(|h| h.why == Why::Unfinished));
        assert!(settle(vec![1], true, |_| Err("Stopped".into())).is_err());
    }
}
