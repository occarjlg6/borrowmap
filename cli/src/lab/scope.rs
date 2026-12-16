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

// A member and a registry package may have the same name. The path in
// Cargo metadata is definitive for path edges. For ambiguous non-path
// edges, use Cargo's resolved lock graph, including [patch] redirects.
// Missing, old, or incomplete data retains the conservative name match.
type Edges = BTreeMap<String, Packages>;

fn lock_edges(text: &str, members: &[Value]) -> Option<Edges> {
    let doc = toml_edit::Document::parse(text).ok()?;
    if !matches!(doc.get("version")?.as_integer()?, 3 | 4) {
        return None;
    }
    let packages = doc.get("package")?.as_array_of_tables()?;
    let mut ids = vec![];
    let mut sources = BTreeMap::new();
    for p in packages {
        let n = p.get("name")?.as_str()?;
        let v = p.get("version")?.as_str()?;
        let id = (n, v, p.get("source").and_then(|s| s.as_str()));
        if id.2.is_none() && members.iter().any(|m| m["name"] == n && m["version"] == v) {
            sources.insert(n, ids.len());
        }
        ids.push(id);
    }
    if sources.len() != members.len() {
        return None;
    }
    let mut by_name = BTreeMap::<_, Vec<_>>::new();
    for (idx, id) in ids.iter().enumerate() {
        by_name.entry(id.0).or_default().push(idx);
    }
    let mut reverse = vec![vec![]; ids.len()];
    for (index, p) in packages.iter().enumerate() {
        let Some(deps) = p.get("dependencies") else {
            continue;
        };
        for dep in deps.as_array()? {
            let raw = dep.as_str()?;
            let mut fields = raw.splitn(3, ' ');
            let n = fields.next()?;
            let v = fields.next();
            let origin = fields.next().map(|s| s.trim_matches(['(', ')']));
            let mut found = false;
            for &idx in by_name.get(n)? {
                let (_, version, source) = ids[idx];
                if v.is_some_and(|s| s != version) {
                    continue;
                }
                if let Some(o) = origin {
                    if !source.is_some_and(|s| s == o || s.split('#').next() == Some(o)) {
                        continue;
                    }
                }
                reverse[idx].push(index);
                found = true;
            }
            if !found {
                return None;
            }
        }
    }
    let mut branches = Edges::new();
    for (&n, &root) in &sources {
        let mut todo = vec![root];
        let mut visited = BTreeSet::new();
        let related = branches.entry(n.to_owned()).or_default();
        while let Some(node) = todo.pop() {
            if !visited.insert(node) {
                continue;
            }
            let name = ids[node].0;
            if sources.get(name) == Some(&node) && node != root {
                related.insert(name.to_owned());
            }
            todo.extend_from_slice(&reverse[node]);
        }
    }
    Some(branches)
}

pub(super) fn reverse(root: &Path, meta: &Value) -> Edges {
    let members = list(&meta["packages"]);
    let mut edges = Edges::new();
    let mut uncertain = vec![];
    for p in members {
        for d in list(&p["dependencies"]) {
            for m in members.iter().filter(|m| member_dep(d, m)) {
                let a = name(&m["name"]).to_string();
                let b = name(&p["name"]).to_string();
                if d["path"].is_string() {
                    edges.entry(a).or_default().insert(b);
                } else {
                    uncertain.push((a, b));
                }
            }
        }
    }
    if !uncertain.is_empty()
        || fs::read_to_string(root.join("Cargo.toml"))
            .is_ok_and(|s| s.contains("[patch") || s.contains("[replace"))
    {
        let resolved = fs::read_to_string(root.join("Cargo.lock"))
            .ok()
            .and_then(|s| lock_edges(&s, members));
        if let Some(known) = resolved {
            for (p, consumers) in known {
                edges.entry(p).or_default().extend(consumers);
            }
        } else {
            for (a, b) in uncertain {
                edges.entry(a).or_default().insert(b);
            }
        }
    }
    edges
}

// A generated `-p syn` can point at two different packages, even
// when only one is a workspace member. A published dependency can also
// have *the same version* as the local checkout. In that case Cargo
// requires the local package's complete, source-qualified ID.
fn colliding_specs(text: &str, members: &[Value]) -> Option<BTreeMap<String, String>> {
    let lock = toml_edit::Document::parse(text).ok()?;
    let mut versions = BTreeMap::<_, Vec<_>>::new();
    for pkg in lock.get("package")?.as_array_of_tables()? {
        versions
            .entry(pkg.get("name")?.as_str()?)
            .or_default()
            .push(pkg.get("version")?.as_str()?);
    }
    let mut specs = BTreeMap::new();
    for member in members {
        let n = name(&member["name"]);
        let v = name(&member["version"]);
        let Some(entries) = versions.get(n).filter(|entries| entries.len() > 1) else {
            continue;
        };
        let spec = if entries.iter().filter(|&&other| other == v).count() > 1 {
            name(&member["id"]).to_owned()
        } else {
            format!("{n}@{v}")
        };
        specs.insert(n.to_owned(), spec);
    }
    Some(specs)
}

impl Lab<'_> {
    fn members(&self) -> &[Value] {
        list(&self.meta["packages"])
    }

    pub(super) fn member_spec(&self, pkg: &str) -> String {
        self.package_specs
            .get_or_init(|| {
                // The baseline can create the first lockfile in the mirror.
                // Delay resolution until an internal selection is needed.
                fs::read_to_string(self.scratch.join("Cargo.lock"))
                    .ok()
                    .and_then(|text| colliding_specs(&text, self.members()))
                    .unwrap_or_default()
            })
            .get(pkg)
            .cloned()
            .unwrap_or_else(|| pkg.to_owned())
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
        self.dependents(active)
    }

    pub(super) fn dependents(&self, mut active: Packages) -> Packages {
        let edges = self
            .reverse
            .get_or_init(|| reverse(self.scratch, self.meta));
        let mut todo = Vec::from_iter(active.iter().cloned());
        while let Some(pkg) = todo.pop() {
            for member in edges.get(&pkg).into_iter().flatten() {
                if active.insert(member.clone()) {
                    todo.push(member.clone());
                }
            }
        }
        active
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
                let info = crate::metadata(&path, &self.opt.run)?;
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
                "--workspace" | "--all" | "--lib" | "--bins" | "--examples" | "--benches" => {}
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
            args.extend(["-p".into(), self.member_spec(&p)]);
        }
        let exec = self.invoke(&args, "Verify workspace dependents")?;
        collect(&exec.out, self.meta, self.scratch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_names_and_versions_are_not_member_edges() {
        let members =
            json!([{"name":"consumer","version":"0.1.0"},{"name":"lib","version":"1.0.0"}]);
        let lock = r#"version=4
[[package]]
name="consumer"
version="0.1.0"
dependencies=["lib 2.0.0"]
[[package]]
name="lib"
version="1.0.0"
[[package]]
name="lib"
version="2.0.0"
source="registry+https://registry.invalid/index"
"#;
        let edges = lock_edges(lock, list(&members)).unwrap();
        assert!(edges["lib"].is_empty());
        let local = lock.replace("lib 2.0.0", "lib 1.0.0");
        assert!(lock_edges(&local, list(&members)).unwrap()["lib"].contains("consumer"));
        let registry = lock.replace("2.0.0", "1.0.0").replace(
            "lib 1.0.0",
            "lib 1.0.0 (registry+https://registry.invalid/index)",
        );
        assert!(lock_edges(&registry, list(&members)).unwrap()["lib"].is_empty());
        assert!(lock_edges("version=12", list(&members)).is_none());
    }
    #[test]
    fn redirected_transitive_edge_is_visible_through_a_registry_package() {
        let members = json!([{"name":"app","version":"0.1.0"},{"name":"lib","version":"1.0.0"}]);
        let lock = r#"version=3
[[package]]
name="app"
version="0.1.0"
dependencies=["middleware"]
[[package]]
name="middleware"
version="1.0.0"
source="registry+https://registry.invalid/index"
dependencies=["lib"]
[[package]]
name="lib"
version="1.0.0"
"#;
        assert!(lock_edges(lock, list(&members)).unwrap()["lib"].contains("app"));
    }
}
