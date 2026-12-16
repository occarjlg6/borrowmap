//! Resolve one Cargo selection per phase. Keep the original flags intact for
//! full runs. Only project feature names when the package set changes.
use super::*;
use crate::args::TestScope;

pub(super) fn validate_scope(flags: &[String], selected: &[String], meta: &Value) -> Result<()> {
    // A package glob or partial version must not turn into a broader run.
    let ids = list(&meta["workspace_members"]);
    let members = list(&meta["packages"])
        .iter()
        .filter(|p| ids.contains(&p["id"]))
        .filter_map(|p| p["name"].as_str())
        .collect::<BTreeSet<_>>();
    for (i, flag) in flags.iter().enumerate() {
        let excluded = if flag == "--exclude" {
            flags.get(i + 1).map(String::as_str)
        } else {
            flag.strip_prefix("--exclude=")
        };
        if excluded.is_some_and(|s| !members.contains(s) || selected.iter().any(|p| p == s)) {
            return Err(
                "Use exact workspace package names with --verify-tests and --exclude.".into(),
            );
        }
    }
    if selected.is_empty() || selected.iter().any(|s| !members.contains(s.as_str())) {
        return Err("Use exact workspace package names with --verify-tests and --package.".into());
    }
    Ok(())
}

pub(super) fn requested(ctx: &Lab, candidate: Option<&Candidate>) -> Packages {
    let selected: Packages = ctx.selected.iter().cloned().collect();
    match (ctx.opt.test_scope, candidate) {
        (TestScope::Workspace, _) => {
            let excluded = ctx
                .opt
                .flags
                .iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    if f == "--exclude" {
                        ctx.opt.flags.get(i + 1).map(String::as_str)
                    } else {
                        f.strip_prefix("--exclude=")
                    }
                })
                .collect::<BTreeSet<_>>();
            list(&ctx.meta["packages"])
                .iter()
                .filter_map(|p| {
                    let s = name(&p["name"]);
                    (!excluded.contains(s)).then(|| s.to_owned())
                })
                .collect()
        }
        (TestScope::Affected, Some(c)) => selected.intersection(&ctx.impact(c)).cloned().collect(),
        _ => selected,
    }
}

// Cargo interprets "dep/feat" as a workspace package feature or as
// a dependency feature of a selected member. Retain both spellings when
// they can apply. Cargo still resolves the actual features for the set.
fn applies(feature: &str, packages: &[&Value]) -> bool {
    if let Some((owner, _)) = feature.split_once('/') {
        let owner = owner.trim_end_matches('?');
        return packages.iter().any(|p| {
            p["name"] == owner
                || list(&p["dependencies"])
                    .iter()
                    .any(|dep| dep["rename"].as_str().unwrap_or(name(&dep["name"])) == owner)
        });
    }
    packages
        .iter()
        .any(|p| p["features"].get(feature).is_some())
}

pub(super) struct Plan {
    pub commands: Vec<(Vec<String>, Packages)>,
    pub notes: Vec<String>,
    pub doc: bool,
}

impl Plan {
    pub fn new(ctx: &Lab, run: &Packages) -> Result<Self> {
        // Cargo prints only the library name in a Doc-tests header. Keep the
        // normal unified invocation unless two selected targets share a name.
        // Each split doc pass has a precise package set for Suite::record.
        let mut names = BTreeMap::<String, usize>::new();
        let mut groups = Vec::<Packages>::new();
        for p in list(&ctx.meta["packages"])
            .iter()
            .filter(|p| run.contains(name(&p["name"])))
        {
            for target in list(&p["targets"]).iter().filter(|t| t["doctest"] == true) {
                let key = name(&target["name"]).replace('-', "_");
                let ix = names.entry(key).or_default();
                if *ix == groups.len() {
                    groups.push(Packages::new());
                }
                groups[*ix].insert(name(&p["name"]).to_owned());
                *ix += 1;
            }
        }
        let split = groups.len() > 1;
        let mut plan = Self::compose(ctx, run, split)?;
        if split && plan.doc {
            plan.commands
                .retain(|(args, _)| !args.last().is_some_and(|s| s == "--doc"));
            plan.notes
                .push("Doctests grouped by package to distinguish identical library names.".into());
            for group in groups {
                let docs = Self::compose(ctx, &group, true)?;
                plan.notes.extend(docs.notes);
                plan.commands.extend(
                    docs.commands
                        .into_iter()
                        .filter(|(args, _)| args.last().is_some_and(|s| s == "--doc")),
                );
            }
        }
        Ok(plan)
    }

    fn compose(ctx: &Lab, run: &Packages, split: bool) -> Result<Self> {
        let pkgs = list(&ctx.meta["packages"])
            .iter()
            .filter(|p| run.contains(name(&p["name"])))
            .collect::<Vec<_>>();
        let mut args = vec![
            "test".to_owned(),
            "--no-fail-fast".to_owned(),
            "--message-format=json".to_owned(),
        ];
        let change = run != &ctx.selected.iter().cloned().collect::<Packages>();
        let mut selectors = vec![];
        let mut notes = vec![];
        let mut it = ctx.opt.flags.iter().map(String::as_str);
        while let Some(a) = it.next() {
            match a {
                "--quiet" | "-q" | "--verbose" | "-v" | "-vv" | "--keep-going" => {}
                "--color" => {
                    it.next();
                }
                _ if a.starts_with("--color=") => {}
                "--workspace" | "--all" if change => {}
                "-p" | "--package" | "--exclude" if change => {
                    it.next();
                }
                _ if change
                    && (a.starts_with("-p")
                        || a.starts_with("--package=")
                        || a.starts_with("--exclude=")) => {}
                "-F" | "--features" if change => {
                    if let Some(features) = it.next() {
                        Self::features(features, &pkgs, &mut args, &mut notes);
                    }
                }
                _ if change && (a.starts_with("-F") || a.starts_with("--features=")) => {
                    let features = a
                        .strip_prefix("--features=")
                        .unwrap_or_else(|| a[2..].trim_start_matches('='));
                    Self::features(features, &pkgs, &mut args, &mut notes);
                }
                "--bin" | "--test" | "--example" | "--bench" => {
                    selectors.push(a.to_owned());
                    selectors.push(it.next().ok_or("Missing Cargo target")?.to_owned());
                }
                "--lib" | "--bins" | "--tests" | "--examples" | "--benches" | "--all-targets" => {
                    selectors.push(a.to_owned())
                }
                _ if matches!(
                    a.split_once('=').map(|p| p.0),
                    Some("--bin" | "--test" | "--example" | "--bench")
                ) =>
                {
                    selectors.push(a.to_owned())
                }
                _ => args.push(a.to_owned()),
            }
        }
        if change {
            for p in run {
                args.extend(["-p".to_owned(), ctx.member_spec(p)]);
            }
        }
        let targets = || pkgs.iter().flat_map(|p| list(&p["targets"]));
        let doc = targets().any(|t| t["doctest"] == true);
        let mut commands = vec![];
        let mut include_doc = false;
        if ctx.opt.unit_only {
            if selectors
                .iter()
                .any(|s| !matches!(s.as_str(), "--all-targets" | "--tests"))
            {
                return Err(
                    "Use --unit-only with default targets, --tests or --all-targets.".into(),
                );
            }
            if targets().any(|t| {
                matches!(
                    name(&t["kind"][0]),
                    "lib" | "rlib" | "staticlib" | "cdylib" | "dylib" | "proc-macro"
                )
            }) {
                args.push("--lib".into());
            }
            if targets().any(|t| t["kind"][0] == "bin") {
                args.push("--bins".into());
            }
            if !matches!(args.last().map(String::as_str), Some("--lib" | "--bins")) {
                return Err("No unit test targets in this selection.".into());
            }
            notes.push("Unit tests only. Integration tests and doctests omitted.".into());
            commands.push(args);
        } else if selectors.is_empty() && !split && !targets().any(|t| t["kind"][0] == "example") {
            // One ordinary Cargo invocation preserves feature unification,
            // test=false, required-features and doctests.
            include_doc = doc;
            commands.push(args);
        } else {
            if selectors.is_empty() {
                // cargo test also builds examples with test=false. A broken,
                // unrequested example must not mask every real test result.
                selectors.push("--tests".to_owned());
                if targets().any(|t| t["kind"][0] == "example") {
                    notes.push(
                        "Checking test targets. Use --all-targets to include example builds."
                            .into(),
                    );
                }
            }
            let broad = selectors
                .iter()
                .any(|a| matches!(a.as_str(), "--tests" | "--all-targets"));
            let mut selected = args.clone();
            selected.extend(selectors);
            commands.push(selected);
            if doc && broad {
                // cargo test --tests and --all-targets both omit doctests.
                args.push("--doc".into());
                include_doc = true;
                commands.push(args);
            } else if !broad {
                notes.push("Specific Cargo targets only. Doctests omitted.".into());
            }
        }
        Ok(Self {
            commands: commands
                .into_iter()
                .map(|args| (args, run.clone()))
                .collect(),
            notes,
            doc: include_doc,
        })
    }

    fn features(raw: &str, pkgs: &[&Value], args: &mut Vec<String>, notes: &mut Vec<String>) {
        let mut kept = vec![];
        for f in raw
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
        {
            if applies(f, pkgs) {
                kept.push(f);
            } else {
                notes.push(format!(
                    "Feature {f} belongs to a package outside this test pass."
                ));
            }
        }
        if !kept.is_empty() {
            args.extend(["--features".into(), kept.join(",")]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_broaden_an_exclusion() {
        let meta = json!({"packages":[{"name":"web","id":"a"},{"name":"worker","id":"b"},{"name":"dependency","id":"c"}],
            "workspace_members":["a","b"]});
        let selected = vec!["web".into()];
        let flags = vec!["--workspace".into(), "--exclude".into(), "worker".into()];
        assert!(validate_scope(&flags, &selected, &meta).is_ok());
        assert!(validate_scope(&flags, &["worker".into()], &meta).is_err());
        assert!(validate_scope(&["--exclude=wo*".into()], &selected, &meta).is_err());
        assert!(validate_scope(&[], &["dependency".into()], &meta).is_err());
        assert!(validate_scope(&[], &[], &meta).is_err());
    }
}
