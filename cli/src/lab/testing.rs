//! Optional execution judge. Run one unified Cargo selection per phase.
//! Keep missing baselines, incomplete verification, and failing tests distinct.
mod evidence;
mod policy;
mod selection;

use super::{name, scope::Packages, Candidate, Job, Lab, Result};
use cargo_borrowmap::list;
use evidence::Suite;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

impl Lab<'_> {
    /// A plan must not build the workspace to count tests or establish
    /// activity. Count all candidate sites before probes and Git filtering.
    pub(crate) fn audit_test_plan(&self, rows: usize) -> Result<Value> {
        selection::validate_scope(&self.opt.flags, &self.selected, self.meta)?;
        let selected = selection::requested(self, None);
        let protected = policy::excluded(self)?;
        let packages = selected.difference(&protected).collect::<Vec<_>>();
        let excluded = selected.intersection(&protected).collect::<Vec<_>>();
        let sites = super::audit::candidates(self.root, self.meta, None, self.opt.public)?
            .into_iter()
            .filter(|(case, _)| self.selected.iter().any(|pkg| case["package"] == *pkg))
            .count();
        let passes = if packages.is_empty() {
            0
        } else {
            rows.saturating_mul(1 + sites)
        };
        Ok(json!({
            "provisional": true, "scope": self.opt.test_scope.as_str(),
            "packages": packages, "excluded": excluded,
            "unit_only": self.opt.unit_only, "passes_at_most": passes,
            "sites_before_probes_and_diff": sites
        }))
    }
}

/// Keep the presentation order independent of the order Cargo builds the
/// trials in. Finish edits to leaves before invalidating shared libraries.
/// No earlier test result is reused, even for an unrelated package.
pub(super) fn alternatives(ctx: &mut Lab<'_>, jobs: &mut [Job], report: &mut Value) -> Result<()> {
    let mut schedule = jobs
        .iter_mut()
        // An edit already vetoed for a compiler warning stays readable.
        // Do not execute it just to confirm a decision that cannot change.
        .filter(|j| j.fix["check"] == "ok" && !j.fix["advisory"].is_string())
        .map(|job| (ctx.impact(&job.c), job))
        .collect::<Vec<_>>();
    schedule.sort_by_key(|(impact, _)| impact.len());
    let affected = (ctx.opt.test_scope == crate::args::TestScope::Affected).then(|| {
        schedule
            .iter()
            .flat_map(|(impact, _)| impact.iter().cloned())
            .collect::<Packages>()
    });
    let count = schedule.len();
    policy::announce(ctx, count, affected.as_ref())?;
    let failed = list(&report["failed_packages"])
        .iter()
        .map(|s| name(s).to_owned())
        .collect();
    let skipped = ctx.dependents(failed);
    report["tests"] = run(ctx, None, &skipped, affected.as_ref(), "Tests before edits")?;
    let mut progress = ctx.opt.run.stage("test passes", count);
    for (index, (_, job)) in schedule.into_iter().enumerate() {
        let phase = format!("Test {}/{count} · {}", index + 1, job.c.title);
        let after = ctx.with_edits(&job.c, |lab| {
            run(lab, Some(&job.c), &Packages::new(), None, &phase)
        })?;
        let fix = &mut job.fix;
        let change = delta(&report["tests"], &after, &job.c, &fix["checked_features"]);
        fix["compiler_proof"] = fix["proof"].clone();
        fix["proof"] = json!(format!("{} · {}", name(&fix["proof"]), label(&change)));
        fix["tests"] = change;
        progress.finish(1);
    }
    Ok(())
}

pub(super) fn blocked(result: &Value) -> bool {
    cargo_borrowmap::actions::tests_block(result)
}

pub(super) fn run(
    ctx: &mut Lab<'_>,
    candidate: Option<&Candidate>,
    skipped: &Packages,
    affected_baseline: Option<&Packages>,
    phase: &str,
) -> Result<Value> {
    selection::validate_scope(&ctx.opt.flags, &ctx.selected, ctx.meta)?;
    let mut suite = Suite::default();
    suite.selected = selection::requested(ctx, candidate);
    if let Some(affected) = affected_baseline {
        suite.selected.retain(|p| affected.contains(p));
        if suite.selected.is_empty() {
            suite
                .notes
                .push("No affected packages in the selection.".into());
        }
    }
    let protected: Packages = suite
        .selected
        .intersection(&policy::excluded(ctx)?)
        .cloned()
        .collect();
    suite.skipped = suite.selected.intersection(skipped).cloned().collect();
    suite.skipped.extend(protected.iter().cloned());
    let run: Packages = suite.selected.difference(&suite.skipped).cloned().collect();
    if !protected.is_empty() {
        suite.notes.push(format!(
            "Workspace test policy excluded {}.",
            protected.iter().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    let mut edited = Packages::new();
    let mut affected = Packages::new();
    if let Some(c) = candidate {
        affected = ctx.impact(c);
        for e in &c.edits {
            if let Some(pkg) = ctx.package(&e.file) {
                edited.insert(pkg.to_owned());
            } else {
                suite.errors.push(format!(
                    "Could not identify the edited package for {}",
                    e.file
                ));
            }
        }
    }
    if !run.is_empty() {
        let plan = selection::Plan::new(ctx, &run)?;
        suite.notes.extend(plan.notes);
        suite.doc_requested = plan.doc;
        for (args, run) in plan.commands {
            if ctx.test_timeout_hit {
                suite
                    .errors
                    .push("Skipped after an earlier test command timed out.".into());
                suite.timed_out = true;
                break;
            }
            let now = Instant::now();
            let mut command = crate::cargo(ctx.cwd);
            command.args(&args).env("CARGO_TERM_QUIET", "false");
            ctx.opt.isolate(&mut command, ctx.scratch);
            let label = format!(
                "{phase} · {} package{}{}",
                run.len(),
                if run.len() == 1 { "" } else { "s" },
                if args.ends_with(&["--doc".to_owned()]) {
                    " · doctests"
                } else {
                    ""
                }
            );
            let result = crate::runner::run(
                &ctx.opt.run,
                command,
                &label,
                ctx.opt.json || ctx.opt.short,
                Some(Duration::from_secs(ctx.opt.timeout())),
            );
            ctx.opt.run.checkpoint()?;
            let ok = result.as_ref().is_ok_and(|r| r.status.success());
            let timeout = result
                .as_ref()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::TimedOut);
            ctx.trace
                .push(json!({"command":format!("cargo {}",args.join(" ")),
                "purpose":phase,"ms":now.elapsed().as_millis(),"ok":ok,"timed_out":timeout}));
            match result {
                Ok(out) => suite.record(
                    ctx.scratch,
                    ctx.meta,
                    &run,
                    &String::from_utf8_lossy(&out.stdout),
                    ok,
                ),
                Err(e) => {
                    suite.errors.push(format!("cargo test · {e}"));
                    suite.timed_out = timeout;
                    ctx.test_timeout_hit |= timeout;
                    break;
                }
            }
        }
    }
    let untested = affected
        .difference(&suite.exercised)
        .cloned()
        .collect::<Vec<_>>();
    let empty_edited = edited
        .intersection(&suite.ran)
        .filter(|pkg| !suite.exercised.contains(*pkg))
        .cloned()
        .collect::<Vec<_>>();
    let outside = edited
        .difference(&suite.selected)
        .cloned()
        .collect::<Vec<_>>();
    if !outside.is_empty() {
        suite.errors.push(format!("Edited package outside the test selection: {}. Run with --workspace or --test-scope workspace.",outside.join(", ")));
    }
    let absent = edited
        .intersection(&suite.selected)
        .filter(|p| !suite.ran.contains(*p))
        .cloned()
        .collect::<Vec<_>>();
    let withheld = affected
        .intersection(&protected)
        .cloned()
        .collect::<Vec<_>>();
    if !withheld.is_empty() {
        suite.errors.push(format!(
            "Affected package excluded by workspace test policy: {}.",
            withheld.join(", ")
        ));
    }
    if !absent.is_empty() && suite.errors.is_empty() {
        suite.errors.push(format!(
            "No test target ran for edited package {}. Check the target selectors.",
            absent.join(", ")
        ));
    }
    if suite.ran.is_empty() && !run.is_empty() && suite.errors.is_empty() {
        suite
            .notes
            .push("No matching test harnesses ran in this selection.".into());
    }
    let mut result = suite.finish();
    result["protected"] = json!(protected);
    result["scope"] = json!(ctx.opt.test_scope.as_str());
    result["outside_selection"] = json!(outside);
    result["untested_dependents"] = json!(untested);
    result["edited"] = json!(edited);
    result["empty_edited"] = json!(empty_edited);
    Ok(result)
}

// For external Markdown the line that rustdoc displays depends on its
// version. Before 1.101 it is relative to the doc attribute, sometimes
// beyond the end of the Rust file. Later it is the line in the Markdown
// file. Never read or expand the included path. Ambiguous owners retain
// the ordinary check.
fn include_offset(src: &str, item: &str) -> Option<usize> {
    use syn::{spanned::Spanned, visit::Visit};
    if !src.contains("include_str") {
        return None;
    }
    struct Includes<'a> {
        owner: &'a str,
        offsets: Vec<usize>,
    }
    impl Includes<'_> {
        fn record(&mut self, attrs: &[syn::Attribute], owner: &str) {
            if self.owner != owner {
                return;
            }
            for a in attrs {
                if a.path().is_ident("doc")
                    && matches!(&a.meta,syn::Meta::NameValue(pair)
                    if matches!(&pair.value,syn::Expr::Macro(m) if m.mac.path.is_ident("include_str")))
                {
                    self.offsets.push(a.span().byte_range().start);
                }
            }
        }
    }
    impl<'ast> Visit<'ast> for Includes<'_> {
        fn visit_item(&mut self, item: &'ast syn::Item) {
            use syn::Item::*;
            match item {
                Mod(x) => self.record(&x.attrs, &x.ident.to_string()),
                Fn(x) => self.record(&x.attrs, &x.sig.ident.to_string()),
                Struct(x) => self.record(&x.attrs, &x.ident.to_string()),
                Enum(x) => self.record(&x.attrs, &x.ident.to_string()),
                Trait(x) => self.record(&x.attrs, &x.ident.to_string()),
                Type(x) => self.record(&x.attrs, &x.ident.to_string()),
                _ => {}
            }
            syn::visit::visit_item(self, item);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            self.record(&f.attrs, &f.sig.ident.to_string());
        }
    }
    let ast = super::syntax::parse(src).ok()?;
    let mut inc = Includes {
        owner: item.rsplit("::").next()?,
        offsets: vec![],
    };
    inc.record(&ast.attrs, "");
    inc.visit_file(&ast);
    if let [at] = inc.offsets.as_slice() {
        Some(*at)
    } else {
        None
    }
}

// A doctest's displayed name includes its source line. Translate that line
// through the actual byte edits, leaving other line numbers and distinct
// examples on the same item alone. Never ignore the line indiscriminately.
// The second result names the item if its examples come from another file.
fn translated_id<'a>(id: &'a str, c: &Candidate) -> (String, Option<&'a str>) {
    let Some((head, tail)) = id.rsplit_once(" [doc ") else {
        return (id.into(), None);
    };
    let Some((prefix, at)) = head.rsplit_once(" (line ") else {
        return (id.into(), None);
    };
    let Some((raw, suffix)) = at.split_once(')') else {
        return (id.into(), None);
    };
    let Ok(line) = raw.parse::<usize>() else {
        return (id.into(), None);
    };
    let Some((_, loc)) = prefix.split_once("::") else {
        return (id.into(), None);
    };
    let loc = loc.replace('\\', "/");
    // The target may be a crate root while the example is in a submodule.
    // Match the exact path prefix so files containing " - " still work.
    let Some((first, item)) = c
        .edits
        .iter()
        .filter_map(|e| {
            let path = e.file.replace('\\', "/");
            let suffix = loc.strip_prefix(&path)?.strip_prefix(" -")?;
            Some((e, suffix.trim()))
        })
        .max_by_key(|(e, _)| e.file.len())
    else {
        return (id.into(), None);
    };
    let include = include_offset(&first.original, item);
    let offset = if let Some(at) = include {
        at
    } else if line <= 1 {
        0
    } else {
        let Some((pos, _)) = first.original.match_indices('\n').nth(line - 2) else {
            return (id.into(), None);
        };
        pos + 1
    };
    let mut n = line as isize;
    for e in c
        .edits
        .iter()
        .filter(|e| e.file == first.file && e.range.end <= offset)
    {
        n += e.replacement.matches('\n').count() as isize
            - e.before().matches('\n').count() as isize;
    }
    (
        format!("{prefix} (line {n}){suffix} [doc {tail}"),
        include.map(|_| prefix),
    )
}

/// The names that earlier tests have after an edit. The examples of an
/// included file either all follow the attribute or all stay where they are.
/// `seen` decides, as the names that ran after the edit. Deciding for each
/// name alone could take one example for its neighbor.
fn translated_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    seen: &BTreeSet<&str>,
    c: &Candidate,
) -> BTreeMap<&'a str, String> {
    let moved: Vec<_> = ids.map(|id| (id, translated_id(id, c))).collect();
    let mut fits = BTreeMap::<&str, (bool, bool)>::new();
    for (id, (new, item)) in &moved {
        if let Some(item) = item {
            let (follow, stay) = fits.entry(item).or_insert((true, true));
            *follow &= seen.contains(new.as_str());
            *stay &= seen.contains(id);
        }
    }
    let stays = |item: &str| fits.get(item) == Some(&(false, true));
    moved
        .iter()
        .map(|(id, (new, item))| match item {
            Some(item) if stays(item) => (*id, (*id).to_owned()),
            _ => (*id, new.clone()),
        })
        .collect()
}

pub(super) fn delta(
    before: &Value,
    after: &Value,
    c: &Candidate,
    checked_features: &Value,
) -> Value {
    let previous = list(&before["failures"]);
    let current = list(&after["failures"]);
    let passing = list(&after["passing"])
        .iter()
        .map(name)
        .collect::<BTreeSet<_>>();
    let executed = passing
        .iter()
        .copied()
        .chain(current.iter().map(name))
        .collect::<BTreeSet<_>>();
    let earlier = list(&before["passing"]).iter().chain(previous).map(name);
    let ids = translated_ids(earlier, &executed, c);
    let moved = |n: &Value| ids[name(n)].clone();
    let old = previous.iter().map(moved).collect::<BTreeSet<_>>();
    let details = list(&after["failure_details"]);
    let (existing, new): (Vec<_>, Vec<_>) =
        details.iter().partition(|v| old.contains(name(&v["id"])));
    let previously_passing = list(&before["passing"])
        .iter()
        .map(moved)
        .collect::<BTreeSet<_>>();
    // Retain schema 4's conservative blocker even when a test first ran after
    // fixing the build. Don't describe an unobserved before-state as passing.
    let new = new
        .into_iter()
        .map(|item| {
            let mut item = item.clone();
            item["baseline_passed"] = json!(previously_passing.contains(name(&item["id"])));
            item
        })
        .collect::<Vec<_>>();
    let uncompared = new.iter().filter(|v| v["baseline_passed"] != true).count();
    let missing = list(&before["passing"])
        .iter()
        .chain(previous)
        .filter(|id| {
            name(id)
                .split_once("::")
                .is_some_and(|(pkg, _)| list(&after["selected"]).iter().any(|s| s == pkg))
        })
        .map(moved)
        .filter(|n| !executed.contains(n.as_str()))
        .collect::<Vec<_>>();
    let mut errors = list(&before["errors"])
        .iter()
        .chain(list(&after["errors"]))
        .cloned()
        .collect::<Vec<_>>();
    // A reduced selection may still compile an excluded member as a
    // dependency without one of its requested features. A passing test
    // under those conditions does not verify the compiler-checked edit.
    let mut lost = vec![];
    if let Some(observed) = after["active_features"].as_object() {
        for (pkg, enabled) in observed {
            for feature in list(&checked_features[pkg]) {
                if !list(enabled).contains(feature) {
                    lost.push(format!("{pkg}/{}", name(feature)));
                }
            }
        }
    }
    if !lost.is_empty() {
        errors.push(json!(format!("Tests lost compiler features: {}. Rerun with --test-scope selected or enable the features through a selected package.",lost.join(", "))));
    }
    if !missing.is_empty() && errors.is_empty() {
        errors.push(json!(format!(
            "{} previously executed tests were missing after the edit, including {}",
            missing.len(),
            missing[0]
        )));
    }
    // Test coverage of a previously broken member is still useful, but
    // it cannot establish that the edited behavior matches a baseline.
    let after_only = list(&after["exercised"])
        .iter()
        .filter(|pkg| {
            list(&after["edited"]).contains(pkg) && !list(&before["exercised"]).contains(pkg)
        })
        .collect::<Vec<_>>();
    json!({"passed":after["passed"],"ignored":after["ignored"],"before":before["summary"],"after":after["summary"],
        "edited_tested_after_only":after_only,
        "uncompared_failures":uncompared,"new_failures":new.len(),"new_failure_details":new,"existing_failure_details":existing,
        "newly_passing":old.iter().filter(|id|passing.contains(id.as_str())).count(),
        "incomplete":before["incomplete"]==true || after["incomplete"]==true || !missing.is_empty() || !lost.is_empty(),
        "active_features":after["active_features"],"lost_features":lost,
        "missing":missing,"before_failures":previous,"after_failures":current,
        "before_skipped":before["skipped"],"after_skipped":after["skipped"],
        "before_errors":before["errors"],"after_errors":after["errors"],"errors":errors,
        "scope":after["scope"],"by_kind":after["by_kind"],"targets":after["targets"],"custom":after["custom"],
        "selected":after["selected"],"ran":after["ran"],"exercised":after["exercised"],"empty_edited":after["empty_edited"],"protected":after["protected"],"notes":after["notes"],"doc_requested":after["doc_requested"],
        "timed_out":before["timed_out"]==true || after["timed_out"]==true,
        "outside_selection":after["outside_selection"],"untested_dependents":after["untested_dependents"],"edited":after["edited"]})
}

pub(super) fn label(delta: &Value) -> String {
    cargo_borrowmap::actions::test_label(delta, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn included_examples_keep_their_identity_under_both_line_counts() {
        // The edit removes two lines above the attribute.
        let source = "fn a() {\n1;\n2;\n}\n#[doc = include_str!(\"x.md\")]\nmod guide {}\n";
        let e = super::super::edit("src/lib.rs", &source.into(), 9..15, "").unwrap();
        let c = Candidate::one(super::super::Kind::RemoveCopy, "", e);
        let id = |n: usize| format!("p::src/lib.rs - guide (line {n}) [doc src/lib.rs · p]");
        let map = |before: [usize; 2], after: &[usize]| {
            let (before, after) = (before.map(id), after.iter().map(|n| id(*n)));
            let after: Vec<_> = after.collect();
            let seen = after.iter().map(String::as_str).collect();
            let ids = translated_ids(before.iter().map(String::as_str), &seen, &c);
            [0, 1].map(|i| ids[before[i].as_str()].clone())
        };
        // Relative to the attribute, and then as lines of the Markdown file.
        // Example 10 must not take the place of example 8 in the second.
        assert_eq!(map([12, 14], &[10, 12]), [id(10), id(12)]);
        assert_eq!(map([8, 10], &[8, 10]), [id(8), id(10)]);
        // An example that did not run is missing. No other one replaces it.
        assert_eq!(map([12, 14], &[10]), [id(10), id(12)]);
    }
}
