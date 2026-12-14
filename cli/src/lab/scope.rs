//! Cargo package selection for trials. Never silently replace the user's
//! feature graph with a different one when proving a library change.
use super::*;

pub(super) type Packages = BTreeSet<String>;

pub(super) struct Scope {
    /// Members checked by the ordinary trial (possibly a closed subset).
    pub selected: Packages,
    /// All edited members and their transitive workspace consumers.
    pub affected: Packages,
    /// A second check is required outside the original target selection.
    pub expand: bool,
}

impl Scope {
    pub fn all(&self) -> Packages {
        self.selected.union(&self.affected).cloned().collect()
    }
    pub fn narrow(&self, ctx: &Lab<'_>) -> bool {
        ctx.narrow && self.selected.len() < ctx.selected.len()
    }
}

fn member_dep(dep: &Value, pkg: &Value) -> bool {
    if let Some(path) = dep["path"].as_str() {
        return Path::new(name(&pkg["manifest_path"])).parent() == Some(Path::new(path));
    }
    // A [patch] can redirect an apparent registry dependency back to
    // the workspace. The real package name survives Cargo dependency aliases.
    dep["name"] == pkg["name"]
}

impl Lab<'_> {
    fn members(&self) -> &[Value] {
        list(&self.meta["packages"])
    }

    pub(super) fn impact(&self, c: &Candidate) -> Packages {
        let mut active = Packages::new();
        for e in &c.edits {
            let Some(pkg) = self.package(&e.file) else {
                // A shared file included from outside member roots.
                return self
                    .members()
                    .iter()
                    .map(|p| name(&p["name"]).to_owned())
                    .collect();
            };
            active.insert(pkg.to_owned());
        }
        loop {
            let n = active.len();
            for p in self.members() {
                if active.contains(name(&p["name"])) {
                    continue;
                }
                if list(&p["dependencies"]).iter().any(|d| {
                    self.members()
                        .iter()
                        .any(|m| active.contains(name(&m["name"])) && member_dep(d, m))
                }) {
                    active.insert(name(&p["name"]).to_owned());
                }
            }
            if active.len() == n {
                return active;
            }
        }
    }

    // With --no-deps, registry transitive feature sets are unknown. Only
    // narrow when the full dependency closure is known, or independent.
    // Extra features on *any* shared path dependency keep the full selection.
    fn features_independent(&self, selected: &Packages) -> bool {
        let mut reachable = selected.clone();
        let mut external = false;
        let mut guaranteed = BTreeMap::<String, Packages>::new();
        loop {
            let n = reachable.len();
            for p in self.members() {
                if !reachable.contains(name(&p["name"])) {
                    continue;
                }
                for d in list(&p["dependencies"]) {
                    let Some(dep) = self
                        .members()
                        .iter()
                        .find(|m| member_dep(d, m) && d["path"].is_string())
                    else {
                        external = true;
                        continue;
                    };
                    let key = name(&dep["name"]).to_owned();
                    reachable.insert(key.clone());
                    if d["optional"] == true || !d["target"].is_null() || !d["kind"].is_null() {
                        continue;
                    }
                    let set = guaranteed.entry(key).or_default();
                    if d["uses_default_features"] == true {
                        set.insert("default".into());
                    }
                    set.extend(list(&d["features"]).iter().map(|f| name(f).to_owned()));
                }
            }
            if reachable.len() == n {
                break;
            }
        }
        for p in self.members() {
            if selected.contains(name(&p["name"])) {
                continue;
            }
            if reachable.contains(name(&p["name"])) {
                // Selecting a dependency as a top-level package also enables
                // its defaults, which an edge with default-features=false may lack.
                if self.selected.iter().any(|n| *n == p["name"])
                    && (p["features"]["default"].is_array()
                        || self.opt.flags.iter().any(|a| a == "--all-features"))
                {
                    return false;
                }
                continue;
            }
            for d in list(&p["dependencies"]) {
                let key = name(&d["name"]);
                if external
                    && !self
                        .members()
                        .iter()
                        .any(|m| member_dep(d, m) && d["path"].is_string())
                {
                    return false;
                }
                if !reachable.contains(key) {
                    continue;
                }
                let Some(on) = guaranteed.get(key) else {
                    return false;
                };
                if (d["uses_default_features"] == true && !on.contains("default"))
                    || list(&d["features"]).iter().any(|f| !on.contains(name(f)))
                    || !d["target"].is_null()
                    || !d["kind"].is_null()
                    || p["features"]
                        .as_object()
                        .is_some_and(|fs| fs.values().flat_map(list).any(|s| name(s).contains('/')))
                {
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn scope(&self, c: &Candidate) -> Scope {
        let affected = self.impact(c);
        let all: Packages = self.selected.iter().cloned().collect();
        let restricted = self.flags.iter().any(|a| {
            matches!(
                a.split('=').next(),
                Some(
                    "--lib"
                        | "--bin"
                        | "--bins"
                        | "--test"
                        | "--tests"
                        | "--example"
                        | "--examples"
                        | "--bench"
                        | "--benches"
                )
            )
        });
        let expand = !affected.is_subset(&all)
            || (restricted
                && (affected.len() > 1 || c.edits.iter().any(|e| e.signature.is_some())));
        let selected = if self.narrow
            && !expand
            && affected.len() < all.len()
            && self.features_independent(&affected)
        {
            affected.clone()
        } else {
            all
        };
        Scope {
            selected,
            affected,
            expand,
        }
    }
    pub(super) fn experiment(
        &mut self,
        candidate: &Candidate,
        scope: &Scope,
        purpose: &str,
    ) -> Result<(Value, Option<Result<Value>>)> {
        let run = |lab: &mut Lab<'_>| {
            lab.with_edits(candidate, |ctx| {
                let exec =
                    ctx.check(scope.selected.iter().map(String::as_str).collect(), purpose)?;
                let after = collect(&exec.out, ctx.meta, ctx.scratch)?;
                let extra = scope.expand.then(|| ctx.consumers(scope));
                Ok((after, extra))
            })
        };
        // An upstream experiment followed by a restore invalidates the
        // original library twice. Isolate small, self-contained workspaces
        // rather than manipulating source mtimes or trusting stale artifacts.
        let local = self.narrow
            && scope.affected.len() > 1
            && !self.scratch.join(".cargo").exists()
            && self.members().iter().all(|p| {
                list(&p["dependencies"]).iter().all(|d| {
                    d["path"]
                        .as_str()
                        .is_some_and(|path| Path::new(path).starts_with(self.scratch))
                }) && list(&p["targets"]).iter().all(|t| {
                    !list(&t["kind"])
                        .iter()
                        .any(|k| k == "custom-build" || k == "proc-macro")
                })
            });
        if local {
            if let Ok(path) = workspace::consumer_copy(self.scratch, self.meta) {
                let info = crate::metadata(&path)?;
                if Path::new(name(&info["workspace_root"])) != path {
                    return Err("Workspace check resolved outside the trial directory".into());
                }
                let mut trial = Lab::new(self.root, &path, &path, &info, self.opt);
                let result = run(&mut trial);
                self.trace.append(&mut trial.trace);
                return result;
            }
        }
        run(self)
    }

    /// Preserve the user's exact target/feature check first. Check the
    /// consumers as a second selection (never run their tests implicitly).
    pub(super) fn consumers(&mut self, scope: &Scope) -> Result<Value> {
        let mut args = vec![];
        let mut it = self.flags.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "-p" | "--package" | "--exclude" | "--bin" | "--example" | "--bench" | "--test" => {
                    it.next();
                }
                "--workspace" | "--all" | "--lib" | "--bins" | "--examples" | "--benches"
                | "--tests" => {}
                s if s.starts_with("-p")
                    || matches!(
                        s.split_once('=').map(|p| p.0),
                        Some(
                            "--package"
                                | "--exclude"
                                | "--bin"
                                | "--example"
                                | "--bench"
                                | "--test"
                        )
                    ) => {}
                _ => args.push(a.clone()),
            }
        }
        for p in scope.all() {
            args.extend(["-p".into(), p]);
        }
        let exec = self.invoke(&args, "Verify workspace dependents")?;
        collect(&exec.out, self.meta, self.scratch)
    }
}
