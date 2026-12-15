//! Feature unification can hide an error when a consumer is built together
//! with a feature-enabled library. Check affected packages independently
//! with their defaults. These are compiler checks, never extra test runs.
use super::*;

impl Lab<'_> {
    fn explicit_features(&self) -> bool {
        self.flags.iter().any(|a| {
            a.starts_with("-F")
                || a.starts_with("--features=")
                || matches!(
                    a.as_str(),
                    "--features" | "--all-features" | "--no-default-features"
                )
        })
    }

    fn default_flags(&self, pkg: &str) -> Vec<String> {
        let mut args = vec![];
        let mut it = self.flags.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "-F" | "--features" | "-p" | "--package" | "--exclude" | "--bin" | "--example"
                | "--bench" | "--test" => {
                    it.next();
                }
                "--workspace"
                | "--all"
                | "--lib"
                | "--bins"
                | "--examples"
                | "--benches"
                | "--no-default-features"
                | "--all-features" => {}
                s if s.starts_with("-F")
                    || s.starts_with("-p")
                    || matches!(
                        s.split_once('=').map(|p| p.0),
                        Some(
                            "--features"
                                | "--package"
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
        args.extend(["-p".into(), self.member_spec(pkg)]);
        args
    }

    /// The original error only vouches for the enabled arm. Do not edit the
    /// complementary statement unless rustc reports a probe inside it with
    /// default features. Without that proof leave its original clone alone.
    pub(super) fn confirm_alternate(&mut self, c: &mut Candidate) -> Result<()> {
        let Some(i) = c
            .edits
            .iter()
            .position(|e| e.before().ends_with(".clone()"))
        else {
            return Ok(());
        };
        let e = &c.edits[i];
        let pkg = self
            .package(&e.file)
            .ok_or("Unknown package for feature switch")?;
        let args = self.default_flags(pkg);
        let token = "__borrowmap_alternate_site";
        let mut marker = e.clone();
        marker.replacement = format!("{token}!()");
        let probe = Candidate::one(Kind::Compiler, "probe alternate branch", marker);
        let active = if self.explicit_features() {
            self.with_edits(&probe, |ctx| {
                let run = ctx.invoke(&args, "Locate alternate branch with default features")?;
                let hit = run.diagnostics().any(|m| {
                    name(&m["message"]).contains(token)
                        && list(&m["spans"]).iter().any(|s| {
                            s["is_primary"] == true
                                && s["byte_start"] == e.range.start
                                && Path::new(name(&s["file_name"])).ends_with(&e.file)
                        })
                });
                Ok(hit)
            })?
        } else {
            false
        };
        if active {
            c.edits[i].confirmed = true;
        } else {
            c.edits.remove(i);
        }
        Ok(())
    }

    pub(super) fn verify_defaults(
        &mut self,
        c: &Candidate,
        scope: &scope::Scope,
    ) -> Result<Vec<Value>> {
        let mut results = vec![];
        // A feature switch may exist solely in a caller. The edited
        // library can have neither cfg attributes nor features of its own.
        let gated = c.edits.iter().any(|e| {
            e.original.contains("cfg") && e.original.contains("feature")
                || e.signature.is_some()
                    && list(&self.meta["packages"]).iter().any(|p| {
                        let member = name(&p["name"]);
                        (self.package(&e.file) == Some(member)
                            || (e.signature == Some(true) && scope.affected.contains(member)))
                            && p["features"].as_object().is_some_and(|f| !f.is_empty())
                    })
        });
        if !gated || (!self.explicit_features() && scope.affected.len() < 2) {
            return Ok(results);
        }
        // A consumer must resolve features independently. Hold the
        // identical source constant across those Cargo invocations so
        // dependency freshness isn't destroyed by rewriting it per crate.
        let check = |ctx: &mut Lab<'_>, phase: &str, pkg: &str, args: &[String]| {
            let out = ctx.invoke(args, &format!("{phase} · {pkg} with default features"))?;
            collect(&out.out, ctx.meta, ctx.scratch)
        };
        let observed = self.with_edits(c, |ctx| {
            let mut runs = Vec::new();
            for pkg in &scope.affected {
                let args = ctx.default_flags(pkg);
                let after = check(ctx, "Check", pkg, &args);
                crate::runner::checkpoint()?;
                runs.push((pkg, args, after));
            }
            Ok(runs)
        })?;
        for (pkg, args, after) in observed {
            let mut evidence = json!({"package":pkg,"features":"default","command":format!("cargo {}",args.join(" "))});
            match after {
                Ok(a) if a["ok"] == true && !list(&a["warnings"]).iter().any(proof::harmful) => {
                    evidence["result"] = json!("passed")
                }
                other => {
                    if !self.defaults.contains_key(&args) {
                        let before = check(self, "Baseline", pkg, &args);
                        crate::runner::checkpoint()?;
                        self.defaults.insert(args.clone(), before);
                    }
                    match (&self.defaults[&args], &other) {
                        (Ok(before), Ok(after)) => {
                            let error = proof::issues(after)
                                .find(|a| !proof::issues(before).any(|b| proof::same(b, a, c)));
                            let warnings = proof::warnings(before, after, c);
                            if let Some(error) = error {
                                evidence["result"] = json!("regression");
                                evidence["error"] = json!(format!(
                                    "{} · {}",
                                    name(&error["code"]),
                                    name(&error["title"])
                                ));
                                evidence["location"] = primary(error).clone();
                            } else if let Some(w) = warnings.iter().find(|w| proof::harmful(w)) {
                                evidence["result"] = json!("regression");
                                evidence["error"] = w["message"].clone();
                            } else if after["ok"] == true {
                                evidence["result"] = json!("passed");
                            } else {
                                evidence["result"] = json!("existing_errors");
                            }
                        }
                        (_, Err(e)) | (Err(e), _) => {
                            evidence["result"] = json!("incomplete");
                            evidence["error"] = json!(e);
                        }
                    }
                }
            }
            results.push(evidence);
        }
        Ok(results)
    }
}

pub(super) fn record(v: &mut Value, checks: &[Value], batch: bool) {
    if checks.is_empty() {
        return;
    }
    v["configuration_checks"] = json!(checks);
    if let Some(f) = checks
        .iter()
        .find(|r| r["result"] == "regression" || r["result"] == "incomplete")
    {
        v["check"] = json!(if batch { "retry" } else { "unverified" });
        v["proof"] = json!(format!(
            "default features · {} · {}",
            name(&f["package"]),
            name(&f["result"])
        ));
        v["error"] = f["error"].clone();
    }
}
