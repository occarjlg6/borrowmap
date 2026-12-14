//! Compiler-backed repair search. A candidate is a hypothesis until checked.
mod audit;
mod lens;
mod local;
mod proof;
mod rank;
mod scope;
mod structural;
mod testing;

use crate::Result;
use crate::{collect, terminal, Options};
use cargo_borrowmap::list;
use cargo_borrowmap::{apply, workspace};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::process::Output;
use std::time::Instant;

fn source(root: &Path, file: &str) -> Option<String> {
    let src = workspace::source(root, file)?;
    // syn drops a BOM and the shebang before parsing. Do not apply byte spans
    // calculated from a different buffer to these files.
    if src.starts_with('\u{feff}') || (src.starts_with("#!") && !src.starts_with("#![")) {
        return None;
    }
    Some(src)
}

fn excerpt(
    file: &str,
    src: &str,
    role: &str,
    label: &str,
    line: usize,
    col: usize,
    end_col: usize,
) -> Value {
    let text = src.lines().nth(line.saturating_sub(1)).unwrap_or_default();
    let context = src
        .lines()
        .enumerate()
        .skip(line.saturating_sub(2))
        .take(3)
        .map(|(i, s)| json!({"line":i+1,"text":s}))
        .collect::<Vec<_>>();
    json!({"file":file,"role":role,"label":label,"line":line,"end_line":line,
        "col":col,"end_col":end_col,"text":text,"context":context,"primary":role=="assertion"})
}

#[derive(Clone)]
struct Candidate {
    title: String,
    family: u8,
    origin: String,
    edits: Vec<Value>,
}

fn edit(file: &str, src: &str, range: Range<usize>, replacement: &str) -> Option<Value> {
    let before = src.get(range.clone())?;
    Some(json!({"file":file,"start":range.start,"end":range.end,
        "before":before,"replacement":replacement,"original":src}))
}

impl Candidate {
    fn one(title: &str, e: Value) -> Self {
        Self {
            title: title.into(),
            family: 3,
            origin: "borrowmap".into(),
            edits: vec![e],
        }
    }
    fn family(mut self, n: u8) -> Self {
        self.family = n;
        self
    }
    fn parse(root: &Path, value: &Value) -> Option<Self> {
        let edits = list(&value["edits"]);
        if edits.is_empty() || edits.len() > 16 {
            return None;
        }
        let mut candidate = Self {
            title: value["title"].as_str().unwrap_or("Your edit").into(),
            family: 0,
            origin: "rustc".into(),
            edits: vec![],
        };
        for item in edits {
            let file = item["file"].as_str()?;
            let src = source(root, file)?;
            let start = usize::try_from(item["start"].as_u64()?).ok()?;
            let end = usize::try_from(item["end"].as_u64()?).ok()?;
            let replacement = item["replacement"].as_str()?;
            if replacement.len() > 1024 * 1024
                || src.get(start..end) != Some(item["before"].as_str()?)
            {
                return None;
            }
            candidate
                .edits
                .push(edit(file, &src, start..end, replacement)?);
        }
        Some(candidate)
    }
    fn changes(&self) -> Result<BTreeMap<String, String>> {
        let mut map = BTreeMap::new();
        let mut sorted = self.edits.iter().collect::<Vec<_>>();
        sorted.sort_by_key(|e| {
            (
                e["file"].as_str().unwrap(),
                std::cmp::Reverse(e["start"].as_u64().unwrap()),
            )
        });
        let mut prev = None;
        for e in sorted {
            let file = e["file"].as_str().unwrap();
            let start = e["start"].as_u64().unwrap() as usize;
            let end = e["end"].as_u64().unwrap() as usize;
            if prev.is_some_and(|(path, i)| path == file && (end > i || start == i)) {
                return Err("Overlapping edits".into());
            }
            let src = map
                .entry(file.to_string())
                .or_insert_with(|| e["original"].as_str().unwrap().to_string());
            if src.get(start..end) != e["before"].as_str() {
                return Err(format!("Source changed while preparing an edit in {file}"));
            }
            src.replace_range(start..end, e["replacement"].as_str().unwrap());
            prev = Some((file, start));
        }
        Ok(map)
    }
    fn patch(&self) -> String {
        let mut result = String::new();
        for (file, after) in self.changes().unwrap() {
            let before = self.edits.iter().find(|e| e["file"] == file).unwrap()["original"]
                .as_str()
                .unwrap();
            if before == after {
                continue;
            }
            // Split on untouched lines between far-apart edits. A signature
            // and its caller may be thousands of lines apart. Avoid copying
            // the entire intervening source into the report.
            let mut edits = self
                .edits
                .iter()
                .filter(|e| e["file"] == file)
                .collect::<Vec<_>>();
            edits.sort_by_key(|e| e["start"].as_u64());
            let mut cuts = vec![];
            let mut delta = 0isize;
            for pair in edits.windows(2) {
                let e = pair[0];
                delta += name(&e["replacement"]).len() as isize - name(&e["before"]).len() as isize;
                let end = e["end"].as_u64().unwrap() as usize;
                let next = pair[1]["start"].as_u64().unwrap() as usize;
                let mut breaks = before[end..next].match_indices('\n');
                if let Some((mid, _)) = breaks.nth(1) {
                    if breaks.nth(1).is_some() {
                        let cut = end + mid + 1;
                        cuts.push((cut, cut.checked_add_signed(delta).unwrap()));
                    }
                }
            }
            cuts.push((before.len(), after.len()));
            result.push_str(&format!("--- a/{file}\n+++ b/{file}\n"));
            let (mut prev, mut new_prev, mut old_start, mut new_start) = (0, 0, 0, 0);
            for (cut, new_cut) in cuts {
                let old = before[prev..cut].split_inclusive('\n').collect::<Vec<_>>();
                let new = after[new_prev..new_cut]
                    .split_inclusive('\n')
                    .collect::<Vec<_>>();
                let prefix = old.iter().zip(&new).take_while(|(l, r)| l == r).count();
                let suffix = old[prefix..]
                    .iter()
                    .rev()
                    .zip(new[prefix..].iter().rev())
                    .take_while(|(l, r)| l == r)
                    .count();
                let first = prefix.saturating_sub(1);
                let trailing = suffix.saturating_sub(1);
                let old_count = old.len() - first - trailing;
                let new_count = new.len() - first - trailing;
                result.push_str(&format!(
                    "@@ -{},{old_count} +{},{new_count} @@\n",
                    old_start + first + usize::from(old_count > 0),
                    new_start + first + usize::from(new_count > 0)
                ));
                for (marker, rows) in [
                    (' ', &old[first..prefix]),
                    ('-', &old[prefix..old.len() - suffix]),
                    ('+', &new[prefix..new.len() - suffix]),
                    (' ', &old[old.len() - suffix..old.len() - trailing]),
                ] {
                    for s in rows {
                        result.push(marker);
                        result.push_str(s);
                        if !s.ends_with('\n') {
                            result.push_str("\n\\ No newline at end of file\n");
                        }
                    }
                }
                old_start += old.len();
                new_start += new.len();
                prev = cut;
                new_prev = new_cut;
            }
        }
        result
    }
}

// Cargo writes only in the mirror. A failed trial must return to the same
// source before the following check, even when a command failed to spawn.
pub(crate) struct Lab<'a> {
    root: &'a Path,
    scratch: &'a Path,
    cwd: &'a Path,
    meta: &'a Value,
    opt: &'a Options,
    trace: Vec<Value>,
    flags: Vec<String>,
    selected: Vec<String>,
    narrow: bool,
}
struct Execution {
    out: Output,
}
impl Execution {
    fn diagnostics(&self) -> impl Iterator<Item = Value> + '_ {
        self.out.stdout.split(|b| *b == b'\n').filter_map(|line| {
            let mut m: Value = serde_json::from_slice(line).ok()?;
            (m["reason"] == "compiler-message" && m["message"]["level"] == "error")
                .then(|| m["message"].take())
        })
    }
}
fn name(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn primary(case: &Value) -> &Value {
    list(&case["pins"])
        .iter()
        .find(|p| p["primary"] == true)
        .unwrap_or(&Value::Null)
}

impl<'a> Lab<'a> {
    pub fn new(
        root: &'a Path,
        scratch: &'a Path,
        cwd: &'a Path,
        meta: &'a Value,
        opt: &'a Options,
    ) -> Self {
        let mut flags = vec!["check".to_owned(), "--message-format=json".to_owned()];
        if !opt.flags.iter().any(|a| a == "--keep-going") {
            flags.push("--keep-going".into());
        }
        flags.extend_from_slice(&opt.flags);
        let pkgs = list(&meta["packages"]);
        let mut selected = vec![];
        let mut excludes = vec![];
        for (i, f) in opt.flags.iter().enumerate() {
            let arg = opt.flags.get(i + 1);
            match f.as_str() {
                "-p" | "--package" => selected.extend(arg.cloned()),
                "--exclude" => excludes.extend(arg.cloned()),
                _ if f.starts_with("--package=") => selected.push(f[10..].to_string()),
                _ if f.starts_with("-p") && f.len() > 2 => selected.push(f[2..].to_string()),
                _ if f.starts_with("--exclude=") => excludes.push(f[10..].to_string()),
                _ => {}
            }
        }
        let whole = opt.flags.iter().any(|a| a == "--workspace" || a == "--all");
        if selected.is_empty() {
            let local = pkgs
                .iter()
                .filter(|p| {
                    cwd != scratch
                        && cwd.starts_with(
                            Path::new(name(&p["manifest_path"]))
                                .parent()
                                .unwrap_or(scratch),
                        )
                })
                .max_by_key(|p| name(&p["manifest_path"]).len());
            for p in pkgs {
                if whole
                    || local.map_or_else(
                        || list(&meta["workspace_default_members"]).contains(&p["id"]),
                        |l| l == p,
                    )
                {
                    selected.push(name(&p["name"]).to_string())
                }
            }
        }
        selected.retain(|p| !excludes.contains(p));
        let narrow = selected.len() > 1
            && cwd == scratch
            && opt.flags.iter().all(|a| {
                matches!(
                    a.as_str(),
                    "--workspace"
                        | "--offline"
                        | "--locked"
                        | "--frozen"
                        | "--keep-going"
                        | "--all-targets"
                        | "--all-features"
                        | "--no-default-features"
                )
            });
        Self {
            root,
            scratch,
            cwd,
            meta,
            opt,
            flags,
            selected,
            narrow,
            trace: vec![],
        }
    }
    pub fn baseline_command(&self) -> String {
        format!("cargo {}", self.flags.join(" "))
    }
    fn check(&mut self, packages: Vec<&str>, purpose: &str) -> Result<Execution> {
        let mut args = self.flags.clone();
        if self.narrow
            && !packages.is_empty()
            && packages.len() < self.selected.len()
            && packages
                .iter()
                .all(|p| self.selected.iter().any(|s| s == p))
        {
            args.retain(|a| a != "--workspace");
            for p in packages {
                args.extend(["-p".into(), p.into()])
            }
        }
        self.invoke(&args, purpose)
    }
    fn invoke(&mut self, args: &[String], purpose: &str) -> Result<Execution> {
        let now = Instant::now();
        let out = crate::cargo(self.cwd)
            .args(args)
            .env("CARGO_TARGET_DIR", self.scratch.join("target"))
            .output()
            .map_err(|e| format!("Cannot run cargo check: {e}"))?;
        self.trace.push(json!({"command":format!("cargo {}",args.join(" ")),"purpose":purpose,"ms":now.elapsed().as_millis(),"ok":out.status.success()}));
        Ok(Execution { out })
    }
    pub fn analyze(&mut self) -> Result<Value> {
        let exec = self.check(vec![], "Baseline")?;
        collect(&exec.out, self.meta, self.scratch)
    }
    fn with_edits<T>(
        &mut self,
        c: &Candidate,
        check: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut undo = vec![];
        let result = (|| {
            for (file, after) in c.changes()? {
                let prior = c.edits.iter().find(|e| e["file"] == file).unwrap()["original"]
                    .as_str()
                    .ok_or("Missing original")?;
                if source(self.scratch, &file).as_deref() != Some(prior) {
                    return Err(format!("Source changed before trial: {file}"));
                }
                workspace::replace(self.scratch, &file, &after)?;
                undo.push((file, prior));
            }
            check(self)
        })();
        for (file, prior) in undo {
            workspace::replace(self.scratch, &file, prior)?
        }
        result
    }
    fn trial(&mut self, c: &Candidate, pkgs: Vec<&str>, purpose: &str) -> Result<Execution> {
        self.with_edits(c, |ctx| ctx.check(pkgs, purpose))
    }
    fn package(&self, file: &str) -> Option<&str> {
        let path = self.scratch.join(file);
        list(&self.meta["packages"])
            .iter()
            .filter_map(|p| {
                Some((
                    Path::new(p["manifest_path"].as_str()?).parent()?,
                    p["name"].as_str()?,
                ))
            })
            .filter(|(dir, _)| path.starts_with(dir))
            .max_by_key(|(dir, _)| dir.as_os_str().len())
            .map(|(_, n)| n)
    }
}

struct Job {
    c: Candidate,
    idx: usize,
    fix: Value,
    priority: u8,
}
impl Job {
    fn new(c: Candidate, idx: usize, patch: String, case: &Value) -> Self {
        let (class, mut cost, priority) = rank::classify(&c);
        if let Some(api) = c.edits.iter().find_map(|e| e["api"].as_str()) {
            cost = cost.replace("public API change", &format!("API of {api} changes"));
        }
        // Preserve rustc's type spelling for a moved value. Only associate
        // it with a clone inserted at the matching source location.
        if class == 4 && c.edits.len() == 1 && name(&c.edits[0]["replacement"]) == ".clone()" {
            let e = &c.edits[0];
            if let Some(ty) = list(&case["pins"]).iter().find_map(|p| {
                if p["file"] != e["file"] || p["byte_end"] != e["start"] {
                    return None;
                }
                let (_, ty) = name(&p["label"]).split_once("type \x60")?;
                let (ty, _) = ty.split_once('\x60')?;
                Some(ty)
            }) {
                cost = format!("clone {ty} · may allocate");
            }
        }
        let mut edits = c.edits.clone();
        for e in &mut edits {
            let obj = e.as_object_mut().unwrap();
            for key in ["original", "fn_start", "signature", "api", "opaque"] {
                obj.remove(key);
            }
        }
        let fix = json!({"title":c.title,"origin":c.origin,"cost":cost,"class":class,"family":c.family,
     "patch":patch,"edits":edits,"tests":null});
        Self {
            c,
            idx,
            fix,
            priority,
        }
    }
    fn independent(&self) -> Option<(String, u64)> {
        let e = self.c.edits.first()?;
        let key = (name(&e["file"]).to_owned(), e["fn_start"].as_u64()?);
        self.c
            .edits
            .iter()
            .all(|e| {
                e["file"] == key.0
                    && e["fn_start"] == key.1
                    && rank::signature(e).is_none()
                    && e["opaque"] != true
            })
            .then_some(key)
    }
}

impl Lab<'_> {
    fn cases(
        &mut self,
        report: &mut Value,
        cache: &mut BTreeMap<String, Vec<rank::Function>>,
    ) -> Result<Vec<Job>> {
        let mut jobs = vec![];
        let mut audit_options = vec![];
        if self.opt.audit {
            if report["ok"] != true {
                return Err(
                    "Audit requires a clean cargo check. Run cargo borrowmap first.".into(),
                );
            }
            let (cases, opts): (Vec<_>, Vec<_>) = audit::candidates(
                self.root,
                self.meta,
                self.opt.diff.as_deref(),
                self.opt.public,
            )?
            .into_iter()
            .filter(|(case, _)| self.selected.iter().any(|pkg| case["package"] == *pkg))
            .unzip();
            audit_options = opts;
            report["cases"] = Value::Array(cases);
            report["audit"] = json!(true);
        }
        for (idx, case) in report["cases"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let pin = primary(case);
            let file = name(&pin["file"]).to_string();
            let start = pin["byte_start"].as_u64().unwrap_or_default() as usize;
            let funcs = cache.entry(file.clone()).or_insert_with(|| {
                source(self.scratch, &file).map_or_else(Vec::new, |src| rank::functions(&src))
            });
            if let Some(f) = rank::find(funcs, start) {
                case["function"] = json!(f.name)
            }
            let mut options = vec![];
            if self.opt.audit {
                options.push(audit_options[idx].clone())
            } else {
                for hint in list(&case["suggestions"]) {
                    if let Some(c) = Candidate::parse(self.scratch, hint) {
                        options.push(c)
                    }
                }
                if self.opt.max >= 2 {
                    lens::inspect(self, case, &mut options)?;
                }
                if self.opt.max >= 1 {
                    local::generate(self.scratch, case, &mut options);
                }
                if self.opt.max >= 6 {
                    structural::generate(self.scratch, case, &mut options);
                }
            }
            if idx == 0 && !self.opt.json && !self.opt.audit {
                terminal::cause(self.root, case, self.opt.short);
            }
            let mut seen = BTreeSet::new();
            for mut c in options {
                if c.family > self.opt.max || c.edits.is_empty() || c.changes().is_err() {
                    continue;
                }
                if self.opt.audit
                    && c.edits.iter().any(|e| {
                        source(self.scratch, name(&e["file"])).as_deref() != e["original"].as_str()
                    })
                {
                    return Err("Workspace changed during the audit. Run it again.".into());
                }
                let patch = c.patch();
                if patch.is_empty() || !seen.insert(patch.clone()) {
                    continue;
                }
                rank::prepare(self, &mut c, cache);
                jobs.push(Job::new(c, idx, patch, case));
            }
        }
        jobs.sort_by_key(|j| (j.idx, j.priority, j.c.edits.len(), j.c.family));
        Ok(jobs)
    }

    // Combine local body edits in different functions. A new diagnostic makes
    // the joint trial ambiguous. Recheck smaller groups before assigning blame.
    fn execute(
        &mut self,
        ids: &[usize],
        jobs: &mut [Job],
        report: &Value,
        cache: &BTreeMap<String, Vec<rank::Function>>,
    ) -> Result<()> {
        let first = &jobs[ids[0]];
        let mut c = first.c.clone();

        for &id in &ids[1..] {
            let j = &jobs[id];
            c.edits.extend(j.c.edits.clone());
        }
        let purpose = if ids.len() == 1 {
            first.c.title.clone()
        } else {
            format!("{} independent functions", ids.len())
        };
        let scope = self.scope(&c);
        let all = scope.all();
        let checked = self.with_edits(&c, |ctx| {
            let exec = ctx.check(
                scope.selected.iter().map(String::as_str).collect(),
                &purpose,
            )?;
            let after = collect(&exec.out, ctx.meta, ctx.scratch)?;
            let extra = if scope.expand {
                Some(ctx.consumers(&scope))
            } else {
                None
            };
            Ok((after, extra))
        });
        let mut verdicts = vec![];
        if let Ok((after, extra)) = &checked {
            for &id in ids {
                let target = &report["cases"][jobs[id].idx];
                let judge = |a: &Value| proof::judge(report, a, target, &c, cache, ids.len() > 1);
                let mut v = judge(after);
                let mut evidence = after;
                if let Some(Ok(expanded)) = extra {
                    evidence = expanded;
                    let broader = judge(expanded);
                    // A change has to succeed with both feature selections.
                    if v["check"] == "ok"
                        && (broader["check"] != "ok"
                            || broader["remaining"].as_u64() > v["remaining"].as_u64())
                    {
                        v = broader;
                    }
                }
                let verified: Vec<_> = scope
                    .affected
                    .iter()
                    .filter(|p| {
                        list(&evidence["compiled_packages"]).iter().any(|n| n == *p)
                            && !list(&evidence["failed_packages"]).iter().any(|n| n == *p)
                    })
                    .collect();
                let missing: Vec<_> = scope
                    .affected
                    .iter()
                    .filter(|p| {
                        !verified.contains(p)
                            && !list(&evidence["failed_packages"]).iter().any(|n| n == *p)
                    })
                    .collect();
                v["verified_dependents"] = json!(verified);
                v["unchecked_dependents"] = json!(missing);
                v["scope"] = json!(all.iter().cloned().collect::<Vec<_>>().join(", "));
                v["batch"] = json!(ids.len());
                v["verified_solo"] = json!(ids.len() == 1);
                if v["check"] == "ok" {
                    if let Some(Err(error)) = extra {
                        v["check"] = json!("unverified");
                        v["proof"] = json!("could not verify workspace dependents");
                        v["error"] = json!(error);
                    } else if !missing.is_empty() {
                        v["check"] = json!("unverified");
                        v["proof"] = json!("some workspace dependents were not compiled");
                    } else if ids.len() > 1 {
                        v["batch_remaining"] = v["remaining"].take();
                        let count = proof::outside_function(report, target, cache);
                        v["remaining"] = json!(count);
                        v["remaining_basis"] = json!("baseline_outside_function");
                        v["proof"] = json!(format!(
                            "target resolved in batch · {count} other baseline error{}",
                            if count == 1 { "" } else { "s" }
                        ));
                    } else if scope.narrow(self) {
                        let outside = proof::outside_packages(report, &scope.selected);
                        let count = v["remaining"].as_u64().unwrap_or(0) + outside as u64;
                        v["remaining"] = json!(count);
                        v["remaining_basis"] = json!("checked_plus_unchecked_baseline");
                        v["proof"] = json!(if count == 0 {
                            format!("rustc ok · {}", name(&v["scope"]))
                        } else {
                            format!(
                                "resolved · {count} other error{} ({outside} outside check)",
                                if count == 1 { "" } else { "s" }
                            )
                        });
                    } else {
                        v["remaining_basis"] = json!("observed");
                    }
                }
                verdicts.push(v);
            }
        }
        if ids.len() > 1 && (checked.is_err() || verdicts.iter().all(|v| v["check"] == "retry")) {
            let (l, r) = ids.split_at(ids.len() / 2);
            self.execute(l, jobs, report, cache)?;
            return self.execute(r, jobs, report, cache);
        }
        let _ = checked?;
        let mut retry = vec![];
        for (id, v) in ids.iter().zip(verdicts) {
            if v["check"] == "retry" {
                retry.push(*id);
                continue;
            }
            jobs[*id]
                .fix
                .as_object_mut()
                .unwrap()
                .extend(v.as_object().unwrap().clone());
        }
        if !retry.is_empty() {
            return self.execute(&retry, jobs, report, cache);
        }
        Ok(())
    }
    pub fn investigate(&mut self, report: &mut Value) -> Result<()> {
        let mut cache = BTreeMap::new();
        let mut jobs = self.cases(report, &mut cache)?;
        let mut seen = 0;
        let selected = self.selected.clone();
        if self.opt.tests {
            let skipped = list(&report["failed_packages"])
                .iter()
                .map(|s| name(s).to_owned())
                .collect();
            report["tests"] = testing::run(self, None, &skipped, &selected)?;
        }
        let active = proof::live(self, &jobs, report, &cache)?;
        let mut queues: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (n, j) in jobs.iter_mut().enumerate() {
            if active[n] {
                queues.entry(j.idx).or_default().push(n);
            } else {
                j.fix["check"] = json!("unverified");
                j.fix["proof"] = json!("could not confirm this site is compiled");
            }
        }
        let total = list(&report["cases"]).len();
        let baseline = report.clone();
        for i in 0..total {
            let mut case = report["cases"][i].take();
            if !self.opt.json && !self.opt.audit && i != 0 {
                terminal::cause(self.root, &case, self.opt.short);
            }
            let mut accepted = 0;
            let mut fixes = vec![];
            for index in jobs
                .iter()
                .enumerate()
                .filter(|(_, j)| j.idx == i)
                .map(|(k, _)| k)
                .collect::<Vec<_>>()
            {
                if jobs[index].fix["check"].is_null() {
                    let mut group = vec![index];
                    if let Some(key) = jobs[index].independent() {
                        let mut functions = BTreeSet::from([key]);
                        for (_, q) in queues.range((i + 1)..) {
                            if let Some(k) = q.iter().copied().find(|k| {
                                jobs[*k].fix["check"].is_null()
                                    && jobs[*k].independent().is_some_and(|x| functions.insert(x))
                            }) {
                                group.push(k);
                            }
                            if group.len() >= 32 {
                                break;
                            }
                        }
                    }
                    self.execute(&group, &mut jobs, &baseline, &cache)?;
                }
                let job = &mut jobs[index];
                let mut fix = job.fix.take();
                if job.c.title == "Loosen the signature" && case["lens"].is_object() {
                    case["lens"]["experiment"] = json!(if fix["check"] == "ok" {
                        "accepted"
                    } else {
                        "rejected"
                    });
                }
                if fix["check"] == "ok" {
                    accepted += 1;
                    if self.opt.tests {
                        let after = self.with_edits(&job.c, |ctx| {
                            testing::run(ctx, Some(&job.c), &BTreeSet::new(), &selected)
                        })?;
                        fix["tests"] = testing::delta(&report["tests"], &after);
                    }
                    if self.opt.audit && case["category"] != "copy" {
                        fix["edits"] = json!([]);
                        fix["patch"] = json!("");
                    } else if fix["tests"]["new_failures"].as_u64().unwrap_or(0) == 0
                        && fix["tests"]["incomplete"] != true
                    {
                        seen += 1;
                        fix["number"] = json!(seen);
                    }
                    if !self.opt.json {
                        if accepted == 1 {
                            if self.opt.audit {
                                terminal::cause(self.root, &case, self.opt.short)
                            }
                            if !self.opt.audit || case["category"] == "copy" {
                                terminal::heading(self.opt.short)
                            }
                        }
                        terminal::fix(self.root, &fix, self.opt.short);
                    }
                }
                fixes.push(fix);
            }
            fixes.sort_by_key(|fix| fix["check"] != "ok");
            case["fixes"] = Value::Array(fixes);
            if accepted == 0 {
                case["guidance"] = json!(structural::guidance(&case));
            }
            if !self.opt.json && (!self.opt.audit || accepted > 0) {
                terminal::finish(&case, self.opt.short)
            }
            report["cases"][i] = case;
        }
        if self.opt.audit {
            report["examined"] = json!(total);
            report["cases"]
                .as_array_mut()
                .unwrap()
                .retain(|case| case["fixes"][0]["check"] == "ok");
        }
        report["trace"] = json!(self.trace);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distant_edits_have_separate_hunks_and_translated_line_numbers() {
        let src = "old\nkeep\n1\n2\nPRIVATE TEXT\n4\n5\nkeep\nold\n";
        let mut c = Candidate::one("edit", edit("a.rs", src, 0..3, "a\nb").unwrap());
        let i = src.rfind("old").unwrap();
        c.edits.push(edit("a.rs", src, i..i + 3, "new").unwrap());
        let patch = c.patch();
        assert!(!patch.contains("PRIVATE"));
        assert!(patch.contains("@@ -1,2 +1,3 @@"), "{patch}");
        assert!(patch.contains("@@ -8,2 +9,2 @@"), "{patch}");
    }
}
