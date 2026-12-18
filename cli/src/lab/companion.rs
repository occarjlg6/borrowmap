//! Two different reasons Cargo might never reach a consumer. Keep them
//! separate. A joint patch earns a single number for the entire change.
//! A failure that first appears downstream requires independent evidence.
use super::*;

pub(super) struct Observation {
    pub comparison: Value,
    pub errors: Vec<Value>,
}

impl Lab<'_> {
    /// Allow a single retry with the best body-only choice from each
    /// independent function in a broken member. All targeted diagnostics
    /// have to disappear in the same trial, with the consumers compiled.
    pub(super) fn companions(
        &mut self,
        jobs: &mut Vec<Job>,
        report: &Value,
        cache: &BTreeMap<String, Vec<rank::Function>>,
    ) -> Result<()> {
        if self.opt.audit {
            return Ok(());
        }
        let mut choices = BTreeMap::<String, BTreeMap<usize, usize>>::new();
        for (i, j) in jobs.iter().enumerate() {
            if j.fix["advisory"].is_string()
                || j.independent().is_none()
                || j.fix["remaining"].as_u64().unwrap_or_default() == 0
            {
                continue;
            }
            let blocked = j.fix["proof"] == "some workspace dependents were not compiled";
            // Tests need a build, so an explicit --verify-tests looks for one
            // patch that clears every error. The full-screen review instead
            // tests the fix for the last error, when the project builds.
            let joint = self.opt.tests && !self.opt.lazy_tests;
            if !blocked && !(j.fix["check"] == "ok" && (joint || self.impact(&j.c).len() > 1)) {
                continue;
            }
            let package = name(&report["cases"][j.idx]["package"]);
            let best = choices
                .entry(package.to_string())
                .or_default()
                .entry(j.idx)
                .or_insert(i);
            let order = |j: &Job| (j.fix["tier"] == "review", j.priority, j.c.edits.len());
            if order(j) < order(&jobs[*best]) {
                *best = i;
            }
        }
        for group in choices.values() {
            if !(2..=16).contains(&group.len()) {
                continue;
            }
            let functions = group
                .values()
                .filter_map(|&i| jobs[i].independent())
                .collect::<BTreeSet<_>>();
            if functions.len() != group.len() {
                continue;
            }
            let parts = group.values().map(|&i| &jobs[i]).collect::<Vec<_>>();
            let costliest = parts.iter().max_by_key(|j| j.priority).unwrap();
            let c = Candidate {
                title: format!("Fix {} errors together", parts.len()),
                kind: costliest.c.kind,
                family: parts.iter().map(|j| j.c.family).max().unwrap(),
                origin: "borrowmap".into(),
                edits: parts
                    .iter()
                    .flat_map(|j| j.c.edits.iter().cloned())
                    .collect(),
            };
            if c.edits.len() > 16 || c.changes().is_err() {
                continue;
            }
            let patch = c.patch();
            let mut joint = Job::new(c, parts[0].idx, patch, &Value::Null);
            joint.related = group.keys().copied().collect();
            joint.fix["components"] = json!(parts
                .iter()
                .map(|j| json!({
                    "title":j.fix["title"],"kind":j.fix["kind"],"cost":j.fix["cost"],
                    "diagnostic":report["cases"][j.idx]["id"],"dimensions":j.fix["dimensions"]
                }))
                .collect::<Vec<_>>());
            joint.fix["cost"] = json!(parts
                .iter()
                .map(|j| name(&j.fix["cost"]))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join(" + "));
            joint.fix["risks"] = json!(parts
                .iter()
                .flat_map(|j| list(&j.fix["risks"]))
                .map(name)
                .collect::<BTreeSet<_>>());
            // The component metadata preserves each cost. Never present
            // this combined, multi-function edit as a solo local change.
            joint.fix["tier"] = json!("review");
            joint.fix["kind"] = json!("Combined");
            if parts.iter().any(|j| j.fix["class"] == 4) {
                joint.fix["dimensions"]["allocation"] = json!("May allocate");
            }
            self.execute(&[0], std::slice::from_mut(&mut joint), report, cache)?;
            if joint.fix["check"] != "ok" || joint.fix["advisory"].is_string() {
                continue;
            }
            // A batch result is evidence for the group, not proof that
            // applying one part alone could compile the same dependents.
            for j in jobs.iter_mut().filter(|j| {
                group.contains_key(&j.idx)
                    && j.fix["verified_solo"] == false
                    && j.fix["check"] == "ok"
            }) {
                j.fix["check"] = json!("unverified");
                j.fix["proof"] = json!("Checked together only. Use the combined patch.");
            }
            jobs.push(joint);
        }
        Ok(())
    }

    /// The original failing member may have hidden a consumer diagnostic.
    /// For ordinary bodies, replace just those bodies with diverging stubs
    /// in a fresh trial of the *original* source. Never execute these stubs.
    /// A matching code, message, package and source offset in this control
    /// is independent evidence. Missing baseline coverage alone is not.
    pub(super) fn observe(
        &mut self,
        before: &Value,
        candidate: &Candidate,
        scope: &scope::Scope,
        cache: &BTreeMap<String, Vec<rank::Function>>,
        after: &Value,
        expanded: Option<&Value>,
    ) -> Result<Option<Observation>> {
        let hidden = proof::issues(expanded.unwrap_or(after))
            .filter(|x| {
                let pkg = &x["package"];
                !list(&before["failed_packages"]).contains(pkg)
                    && !list(&before["compiled_packages"]).contains(pkg)
                    && scope.affected.contains(name(pkg))
                    && self.package(name(&primary(x)["file"])) == pkg.as_str()
                    && candidate
                        .edits
                        .iter()
                        .all(|e| self.package(&e.file) != pkg.as_str())
            })
            .collect::<Vec<_>>();
        if hidden.is_empty() || self.opt.audit {
            return Ok(None);
        }
        let mut edits = BTreeMap::new();
        for e in &candidate.edits {
            let Some(f) = cache
                .get(&e.file)
                .and_then(|fs| rank::find(fs, e.range.start))
            else {
                return Ok(None);
            };
            if e.opaque
                || e.signature.is_some()
                || e.range.end >= f.end
                || cache[&e.file].iter().any(|g| {
                    g.contains(e.range.start)
                        && (g.opaque || syntax::uses(&e.original[g.start..g.body], "const"))
                })
            {
                return Ok(None);
            }
            let Some(pkg) = self.package(&e.file) else {
                return Ok(None);
            };
            if list(&self.meta["packages"])
                .iter()
                .filter(|p| p["name"] == pkg)
                .any(|p| {
                    list(&p["targets"]).iter().any(|t| {
                        list(&t["kind"])
                            .iter()
                            .any(|k| k == "proc-macro" || k == "custom-build")
                    })
                })
            {
                return Ok(None);
            }
            let Some(stub) = edit(
                &e.file,
                &e.original,
                f.body..f.end,
                "{ ::core::unimplemented!() }",
            ) else {
                return Ok(None);
            };
            edits.insert((e.file.clone(), f.start), stub);
        }
        let control = Candidate {
            title: "Check downstream error independently".into(),
            kind: Kind::Compiler,
            family: 0,
            origin: "borrowmap".into(),
            edits: edits.into_values().collect(),
        };
        if control.changes().is_err() {
            return Ok(None);
        }
        let (plain, extra) = self.experiment(&control, scope, &control.title)?;
        let other = extra
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .unwrap_or(&plain);
        let mut comparison = json!({"cases":before["cases"],"other":before["other"]});
        let mut evidence = vec![];
        for h in hidden {
            if !proof::issues(other).any(|m| proof::same(m, h, candidate)) {
                continue;
            }
            evidence.push(json!({"package":h["package"],"code":h["code"],"title":h["title"],"location":primary(h)}));
            comparison["other"].as_array_mut().unwrap().push(h.clone());
        }
        Ok((!evidence.is_empty()).then_some(Observation {
            comparison,
            errors: evidence,
        }))
    }
}
