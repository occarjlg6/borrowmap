//! Compiler-backed repair search. A candidate is a hypothesis until checked.
mod audit;
mod companion;
mod config;
mod guards;
mod idioms;
mod lens;
mod local;
mod parameter;
mod proof;
mod rank;
mod references;
mod scope;
mod structural;
mod syntax;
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

use rank::CandidateKind as Kind;
use std::sync::Arc;

type Source = Arc<str>;

fn source(root: &Path, file: &str) -> Option<Source> {
    workspace::source(root, file).map(Arc::from)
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
    let context = cargo_borrowmap::excerpt(src, line);
    json!({"file":file,"role":role,"label":label,"line":line,"end_line":line,
        "col":col,"end_col":end_col,"text":text,"context":context,"primary":role=="assertion"})
}

#[derive(Clone)]
struct Candidate {
    title: String,
    family: u8,
    origin: String,
    edits: Vec<Edit>,
    kind: Kind,
}

// A file has a single immutable backing allocation, even for an audit
// with hundreds of candidates. Only the changed slices enter the report.
#[derive(Clone)]
struct Edit {
    file: String,
    original: Source,
    range: Range<usize>,
    replacement: String,
    hash: String,
    fn_start: Option<usize>,
    signature: Option<bool>,
    api: Option<String>,
    opaque: bool,
    confirmed: bool,
}

fn edit(file: &str, src: &Source, range: Range<usize>, replacement: &str) -> Option<Edit> {
    src.get(range.clone())?;
    Some(Edit {
        file: file.into(),
        original: Arc::clone(src),
        range,
        replacement: replacement.into(),
        hash: String::new(),
        fn_start: None,
        signature: None,
        api: None,
        opaque: false,
        confirmed: false,
    })
}
impl Edit {
    fn before(&self) -> &str {
        &self.original[self.range.clone()]
    }
    fn report(&self) -> Value {
        let prefix = &self.original[..self.range.start];
        let line = prefix.matches('\n').count() + 1;
        let col = prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .trim_start_matches('\u{feff}')
            .chars()
            .count()
            + 1;
        json!({"file":self.file,"start":self.range.start,"end":self.range.end,
            "before":self.before(),"replacement":self.replacement,"hash":self.hash,"line":line,"col":col})
    }
}

impl Candidate {
    fn one(kind: Kind, title: &str, e: Edit) -> Self {
        Self {
            title: title.into(),
            family: 3,
            origin: "borrowmap".into(),
            kind,
            edits: vec![e],
        }
    }
    fn family(mut self, n: u8) -> Self {
        self.family = n;
        self
    }
    fn parse(ctx: &mut Lab, value: &Value) -> Option<Self> {
        let edits = list(&value["edits"]);
        if edits.is_empty() || edits.len() > 16 {
            return None;
        }
        let mut candidate = Self {
            title: value["title"].as_str().unwrap_or("Your edit").into(),
            family: 0,
            origin: "rustc".into(),
            kind: Kind::Compiler,
            edits: vec![],
        };
        for item in edits {
            let file = item["file"].as_str()?;
            let src = ctx.original(file)?;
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
        candidate.kind = Kind::compiler(&candidate.edits);
        Some(candidate)
    }
    fn changes(&self) -> Result<BTreeMap<String, String>> {
        let mut map = BTreeMap::new();
        let mut sorted = self.edits.iter().collect::<Vec<_>>();
        sorted.sort_by_key(|e| (e.file.as_str(), std::cmp::Reverse(e.range.start)));
        let mut prev = None;
        for e in sorted {
            let file = e.file.as_str();
            let start = e.range.start;
            let end = e.range.end;
            if prev.is_some_and(|(path, i)| path == file && (end > i || start == i)) {
                return Err("Overlapping edits".into());
            }
            let src = map
                .entry(file.to_string())
                .or_insert_with(|| e.original.to_string());
            if src.get(start..end) != Some(e.before()) {
                return Err(format!("Source changed while preparing an edit in {file}"));
            }
            src.replace_range(start..end, &e.replacement);
            prev = Some((file, start));
        }
        Ok(map)
    }
    fn patch(&self) -> String {
        let mut result = String::new();
        for (file, after) in self.changes().unwrap() {
            let before = self
                .edits
                .iter()
                .find(|e| e.file == file)
                .unwrap()
                .original
                .as_ref();
            if before == after {
                continue;
            }
            // Split on untouched lines between far-apart edits. A signature
            // and its caller may be thousands of lines apart. Avoid copying
            // the entire intervening source into the report.
            let mut edits = self
                .edits
                .iter()
                .filter(|e| e.file == file)
                .collect::<Vec<_>>();
            edits.sort_by_key(|e| e.range.start);
            let mut cuts = vec![];
            let mut delta = 0isize;
            for pair in edits.windows(2) {
                let e = pair[0];
                delta += e.replacement.len() as isize - e.before().len() as isize;
                let end = e.range.end;
                let next = pair[1].range.start;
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

// Trial edits live only in the mirror. A failed trial must return to the same
// source before the following check, even when a command failed to spawn.
pub(crate) struct Lab<'a> {
    root: &'a Path,
    scratch: &'a Path,
    cwd: &'a Path,
    meta: &'a Value,
    opt: &'a Options,
    trace: Vec<Value>,
    sources: BTreeMap<String, Source>,
    probes: lens::Probes,
    hashes: BTreeMap<String, String>,
    flags: Vec<String>,
    test_timeout_hit: bool,
    defaults: BTreeMap<Vec<String>, Result<Value>>,
    selected: Vec<String>,
    narrow: bool,
    reverse: std::cell::OnceCell<BTreeMap<String, scope::Packages>>,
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
    let pins = list(&case["pins"]);
    pins.iter()
        .find(|p| p["macro_call"] == true)
        .or_else(|| pins.iter().find(|p| p["primary"] == true))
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
        // Preserve the user's versioned selector for Cargo, while comparing
        // it to workspace package names in the member graph.
        for value in selected.iter_mut().chain(excludes.iter_mut()) {
            if let Some((id, v)) = value.split_once('@') {
                if pkgs.iter().any(|p| p["name"] == id && p["version"] == v) {
                    *value = id.to_owned();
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
            test_timeout_hit: false,
            defaults: BTreeMap::new(),
            selected,
            narrow,
            reverse: std::cell::OnceCell::new(),
            trace: vec![],
            sources: BTreeMap::new(),
            probes: BTreeMap::new(),
            hashes: BTreeMap::new(),
        }
    }
    fn original(&mut self, file: &str) -> Option<Source> {
        if let Some(src) = self.sources.get(file) {
            return Some(Arc::clone(src));
        }
        let src = source(self.scratch, file)?;
        self.sources.insert(file.into(), Arc::clone(&src));
        Some(src)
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
        let mut command = crate::cargo(self.cwd);
        command.args(args);
        if self.root != self.scratch {
            command.env("CARGO_TARGET_DIR", self.scratch.join("target"));
        }
        let out = crate::runner::run(command, purpose, self.opt.json || self.opt.short, None)
            .map_err(|e| format!("Cannot run cargo check: {e}"))?;
        self.trace.push(json!({"command":format!("cargo {}",args.join(" ")),"purpose":purpose,"ms":now.elapsed().as_millis(),"ok":out.status.success()}));
        Ok(Execution { out })
    }
    pub fn warm_baseline(&mut self) -> Result<(Value, Output, Vec<Value>)> {
        // Never allow Cargo to create or alter the real lockfile.
        if !self
            .flags
            .iter()
            .any(|a| matches!(a.as_str(), "--locked" | "--frozen"))
        {
            self.flags.push("--locked".into());
        }
        let exec = self.check(vec![], "Check workspace")?;
        let report = collect(&exec.out, self.meta, self.scratch)?;
        Ok((report, exec.out, std::mem::take(&mut self.trace)))
    }
    pub fn inherit(&mut self, trace: Vec<Value>) {
        self.trace = trace;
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
                let prior = c
                    .edits
                    .iter()
                    .find(|e| e.file == file)
                    .unwrap()
                    .original
                    .as_ref();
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
    fn probe(&mut self, c: &Candidate, purpose: &str) -> Result<Execution> {
        let scope = self.scope(c);
        let pkgs = scope.selected.iter().map(String::as_str).collect();
        self.with_edits(c, |ctx| ctx.check(pkgs, purpose))
    }
    fn supports(&self, file: &str, minor: u32) -> bool {
        let package = self.package(file);
        list(&self.meta["packages"])
            .iter()
            .find(|p| p["name"].as_str() == package)
            .and_then(|p| p["rust_version"].as_str())
            .and_then(|s| s.strip_prefix("1."))
            .and_then(|s| s.split('.').next()?.parse::<u32>().ok())
            .is_none_or(|v| v >= minor)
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
    related: Vec<usize>,
}
impl Job {
    fn new(c: Candidate, idx: usize, patch: String, case: &Value) -> Self {
        let assessment = rank::assess(&c);
        let class = assessment.class;
        let mut cost = assessment.cost.clone();
        let priority = assessment.priority;
        // Preserve rustc's type spelling for a moved value. Only associate
        // it with a clone inserted at the matching source location.
        if class == 4 && c.edits.len() == 1 && c.edits[0].replacement == ".clone()" {
            let e = &c.edits[0];
            if let Some(ty) = list(&case["pins"]).iter().find_map(|p| {
                if p["file"] != e.file || p["byte_end"] != e.range.start {
                    return None;
                }
                let (_, ty) = name(&p["label"]).split_once("type \x60")?;
                let (ty, _) = ty.split_once('\x60')?;
                Some(ty)
            }) {
                cost = format!("clone {ty} · may allocate");
            }
        }
        let edits = c.edits.iter().map(Edit::report).collect::<Vec<_>>();
        let title = if c.origin == "rustc" {
            match c.kind {
                Kind::Clone => "Clone the moved value".to_owned(),
                Kind::Owned => "Make an owned copy".to_owned(),
                Kind::Binding => "Make the binding mutable".to_owned(),
                _ => {
                    let mut chars = c.title.chars();
                    chars
                        .next()
                        .map(|a| a.to_uppercase().collect::<String>() + chars.as_str())
                        .unwrap_or_default()
                }
            }
        } else {
            c.title.clone()
        };
        let files = c.edits.iter().map(|e| &e.file).collect::<BTreeSet<_>>();
        let fix = json!({
            "title":title, "patch_id":apply::hash(patch.as_bytes()), "origin":c.origin,
            "cost":cost, "class":class, "family":c.family, "patch":patch, "edits":edits,
            "modified_files":files, "tests":null, "kind":format!("{:?}",c.kind),
            "tier":assessment.tier.label(), "risks":assessment.risks,
            "dimensions":assessment.dimensions.report()
        });
        Self {
            c,
            idx,
            fix,
            priority,
            related: vec![idx],
        }
    }
    fn independent(&self) -> Option<(String, usize)> {
        if self.related.len() != 1 {
            return None;
        }
        let e = self.c.edits.first()?;
        let key = (e.file.clone(), e.fn_start?);
        self.c
            .edits
            .iter()
            .all(|e| {
                e.file == key.0 && e.fn_start == Some(key.1) && e.signature.is_none() && !e.opaque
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
        let mut guards = BTreeMap::new();
        if !self.opt.audit && self.opt.max >= 2 {
            lens::preload(self, list(&report["cases"]))?;
        }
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
            if let Some(rev) = &self.opt.diff {
                report["audit_diff"] = json!({"revision":rev,"tracked_only":true,"untracked_rust":audit::untracked(self.root)?});
            }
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
                self.original(&file)
                    .map_or_else(Vec::new, |src| rank::functions(&src))
            });
            if let Some(f) = rank::find(funcs, start) {
                case["function"] = json!(f.name)
            }
            let mut options = vec![];
            if self.opt.audit {
                options.push(audit_options[idx].clone())
            } else {
                for hint in list(&case["suggestions"]) {
                    if let Some(c) = Candidate::parse(self, hint) {
                        options.push(c)
                    }
                }
                if self.opt.max >= 2 {
                    lens::inspect(self, case, &mut options)?;
                    options.extend(parameter::helper(self, case)?);
                    options.extend(parameter::callback(self, case));
                }
                if self.opt.max >= 1 {
                    local::generate(self, case, &mut options);
                }
                if self.opt.max >= 6 {
                    idioms::generate(self, case, &mut options);
                    references::generate(self, case, &mut options);
                    structural::generate(self, case, &mut options);
                }
            }
            if idx == 0 && !self.opt.json && !self.opt.audit {
                terminal::relation(case, self.opt.short);
            }
            let mut seen = BTreeSet::new();
            for mut c in options {
                if c.family > self.opt.max || c.edits.is_empty() || c.changes().is_err() {
                    continue;
                }
                if self.opt.audit
                    && c.edits
                        .iter()
                        .any(|e| self.original(&e.file).as_deref() != Some(e.original.as_ref()))
                {
                    return Err("Workspace changed during the audit. Run it again.".into());
                }
                if c.kind == Kind::Measure {
                    self.confirm_alternate(&mut c)?;
                }
                // Guard ranges are applied right to left within each file.
                c.edits.sort_by_key(|e| e.range.start);
                if let Some(reason) = guards::rejected(&c, &mut guards) {
                    case["guard"] = json!(reason);
                    continue;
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
        // Bound speculative builds per finding. Preserve every diagnostic
        // and make truncation explicit rather than implying exhaustive search.
        let mut planned = vec![0; list(&report["cases"]).len()];
        jobs.retain(|job| {
            planned[job.idx] += 1;
            planned[job.idx] <= 6
        });
        for (i, n) in planned.into_iter().enumerate() {
            if n > 6 {
                report["cases"][i]["omitted_candidates"] = json!(n - 6);
            }
        }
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
        let checked = self.experiment(&c, &scope, &purpose);
        let mut verdicts = vec![];
        if let Ok((after, extra)) = &checked {
            let observed = if ids.len() == 1 {
                self.observe(
                    report,
                    &c,
                    &scope,
                    cache,
                    after,
                    extra.as_ref().and_then(|r| r.as_ref().ok()),
                )?
            } else {
                None
            };
            let before = observed.as_ref().map_or(report, |o| &o.comparison);
            let mut configurations = None;
            for &id in ids {
                let target = &report["cases"][jobs[id].idx];
                let judge = |a: &Value| proof::judge(before, a, target, &c, cache, ids.len() > 1);
                let mut v = judge(after);
                // One byte-identical patch can target multiple diagnostics.
                // Require evidence for each before sharing its apply number.
                for idx in &jobs[id].related[1..] {
                    if v["check"] != "ok" {
                        break;
                    }
                    let sibling = &report["cases"][*idx];
                    for result in
                        std::iter::once(after).chain(extra.as_ref().and_then(|r| r.as_ref().ok()))
                    {
                        let other = proof::judge(before, result, sibling, &c, cache, false);
                        if other["check"] != "ok" {
                            v = other;
                            break;
                        }
                    }
                }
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
                if v["check"] == "ok" {
                    let mut warnings = proof::warnings(report, after, &c);
                    if let Some(Ok(expanded)) = extra {
                        for warning in proof::warnings(report, expanded, &c) {
                            if !warnings.contains(&warning) {
                                warnings.push(warning);
                            }
                        }
                    }
                    if ids.len() > 1 && warnings.iter().any(proof::harmful) {
                        // An edit in a different function may have caused the
                        // warning. Check each apparent success individually.
                        v["check"] = json!("retry");
                    } else if let Some(w) = warnings.iter().find(|w| proof::harmful(w)) {
                        v["check"] = json!("unverified");
                        v["proof"] = json!(format!("rustc warning · {}", name(&w["code"])));
                        v["error"] = w["message"].clone();
                    }
                    if !warnings.is_empty() {
                        v["new_warnings"] = json!(warnings);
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
                v["failed_dependents"] = json!(scope
                    .affected
                    .iter()
                    .filter(|p| list(&evidence["failed_packages"]).iter().any(|n| n == *p))
                    .collect::<Vec<_>>());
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
                if v["check"] == "ok" {
                    if let Some(obs) = &observed {
                        v["newly_visible"] = json!(obs.errors);
                        v["tier"] = json!("review");
                        v["proof"] = json!(format!(
                            "resolved here · {} other error{} including {} downstream",
                            v["remaining"],
                            if v["remaining"] == 1 { "" } else { "s" },
                            obs.errors.len()
                        ));
                    }
                    if configurations.is_none() {
                        configurations = Some(self.verify_defaults(&c, &scope)?);
                    }
                    config::record(&mut v, configurations.as_ref().unwrap(), ids.len() > 1);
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
    pub fn verify_plan(&mut self, plan: &apply::Plan) -> Result<()> {
        let mut candidate = Candidate {
            kind: Kind::Compiler,
            edits: vec![],
            origin: String::new(),
            family: 0,
            title: "combined changes".into(),
        };
        for choice in plan.choices() {
            let change = Candidate::parse(self, choice).ok_or("Invalid or stale report edits")?;
            candidate.edits.extend(change.edits);
        }
        let mut cache = BTreeMap::new();
        rank::prepare(self, &mut candidate, &mut cache);
        let mut job = Job::new(
            candidate,
            *plan.targets.first().ok_or("No targets")?,
            String::new(),
            &Value::Null,
        );
        job.related = plan.targets.iter().copied().collect();
        self.execute(&[0], std::slice::from_mut(&mut job), &plan.report, &cache)?;
        if job.fix["check"] != "ok" {
            return Err(format!(
                "The selected edits did not pass together. {}. {} No sources changed.",
                name(&job.fix["proof"]),
                name(&job.fix["error"])
            ));
        }
        if self.opt.tests {
            let after = self.with_edits(&job.c, |ctx| {
                testing::run(
                    ctx,
                    Some(&job.c),
                    &BTreeSet::new(),
                    None,
                    "Test combined changes",
                )
            })?;
            let result = testing::delta(&plan.report["tests"], &after, &job.c);
            if result["incomplete"] == true || result["new_failures"].as_u64().unwrap_or(0) > 0 {
                return Err(format!(
                    "Combined changes failed verification. {}. No sources changed.",
                    testing::label(&result)
                ));
            }
        }
        Ok(())
    }
    pub fn investigate(&mut self, report: &mut Value) -> Result<()> {
        let mut cache = BTreeMap::new();
        let mut jobs = self.cases(report, &mut cache)?;
        let mut seen = 0;
        if self.opt.tests {
            let skipped = list(&report["failed_packages"])
                .iter()
                .map(|s| name(s).to_owned())
                .collect();
            let skipped = self.dependents(skipped);
            let affected = (self.opt.test_scope == crate::args::TestScope::Affected).then(|| {
                jobs.iter()
                    .flat_map(|job| self.impact(&job.c))
                    .collect::<scope::Packages>()
            });
            report["tests"] = testing::run(
                self,
                None,
                &skipped,
                affected.as_ref(),
                "Tests before edits",
            )?;
        }
        let active = proof::live(self, &jobs, report, &cache)?;
        let mut unique: BTreeMap<String, usize> = BTreeMap::new();
        let mut work: Vec<Job> = Vec::new();
        for (mut job, live) in jobs.drain(..).zip(active) {
            if !live {
                job.fix["check"] = json!("unverified");
                job.fix["proof"] = json!("could not confirm this site is compiled");
            } else {
                let key = name(&job.fix["patch_id"]).to_owned();
                if let Some(&k) = unique.get(&key) {
                    work[k].related.push(job.idx);
                    continue;
                }
                unique.insert(key, work.len());
            }
            work.push(job);
        }
        // Trial order is independent of presentation. Touching a shared
        // library invalidates downstream Cargo artifacts even after rollback.
        // Complete leaf-only work before mutating shared dependencies.
        let mut order = (0..work.len()).collect::<Vec<_>>();
        let depth = work
            .iter()
            .map(|j| self.impact(&j.c).len())
            .collect::<Vec<_>>();
        order.sort_by_key(|i| depth[*i]);
        for (pos, &index) in order.iter().enumerate() {
            if !work[index].fix["check"].is_null() {
                continue;
            }
            let mut group = vec![index];
            if let Some(key) = work[index].independent() {
                let mut functions = BTreeSet::from([key]);
                let mut targets = BTreeSet::from([work[index].idx]);
                for &k in &order[pos + 1..] {
                    if group.len() >= 32 || depth[k] != depth[index] {
                        break;
                    }
                    if work[k].fix["check"].is_null()
                        && !targets.contains(&work[k].idx)
                        && work[k].independent().is_some_and(|x| functions.insert(x))
                    {
                        targets.insert(work[k].idx);
                        group.push(k);
                    }
                }
            }
            self.execute(&group, &mut work, report, &cache)?;
        }
        self.companions(&mut work, report, &cache)?;
        let total = list(&report["cases"]).len();
        let mut results = vec![Vec::<(u8, Value)>::new(); total];
        let test_count = work.iter().filter(|j| j.fix["check"] == "ok").count();
        let mut tested = 0;
        for job in work {
            let mut fix = job.fix;
            let accepted = fix["check"] == "ok";
            if fix["newly_visible"].is_array() {
                fix["risks"].as_array_mut().unwrap().push(json!("A dependent still fails. The same error appeared with the original function signatures and stub bodies."));
            }
            for warning in list(&fix["new_warnings"]).to_vec() {
                // Type checking can hide lints in unrelated, unchanged
                // code. Preserve their evidence without claiming causality.
                if name(&warning["code"]) == "dead_code" {
                    continue;
                }
                if accepted {
                    fix["tier"] = json!("review");
                }
                let risk = format!(
                    "Newly reported [{}] {}",
                    name(&warning["code"]),
                    name(&warning["message"])
                );
                fix["risks"].as_array_mut().unwrap().push(json!(risk));
            }
            let mut blocked = !accepted;
            let ids = job
                .related
                .iter()
                .map(|&i| report["cases"][i]["id"].clone())
                .collect::<Vec<_>>();
            fix["addresses"] = json!(ids);
            if accepted && self.opt.tests {
                tested += 1;
                let phase = format!("Test {tested}/{test_count} · {}", job.c.title);
                let after = self.with_edits(&job.c, |ctx| {
                    testing::run(ctx, Some(&job.c), &BTreeSet::new(), None, &phase)
                })?;
                let delta = testing::delta(&report["tests"], &after, &job.c);
                blocked =
                    delta["new_failures"].as_u64().unwrap_or(0) > 0 || delta["incomplete"] == true;
                let label = testing::label(&delta);
                fix["proof"] = json!(format!("{} · {label}", name(&fix["proof"])));
                fix["tests"] = delta;
            }
            if self.opt.audit && report["cases"][job.idx]["category"] != "copy" {
                // Signature audit is deliberately advisory.
                fix["edits"] = json!([]);
                fix["advisory"]=json!("Signature audits are suggestions for manual review. Other callers may rely on the current interface.");
                blocked = true;
            }
            if blocked {
                fix["tier"] = json!(rank::SafetyTier::Blocked.label());
            }
            for &idx in &job.related {
                let case = &mut report["cases"][idx];
                if job.c.title == "Loosen the signature" && case["lens"].is_object() {
                    case["lens"]["experiment"] =
                        json!(if accepted { "accepted" } else { "rejected" });
                }
                results[idx].push((job.priority, fix.clone()));
            }
        }
        let mut numbers = BTreeMap::new();
        let mut review_ids = BTreeMap::new();
        let token = name(&report["report_id"]).to_owned();
        for (i, mut fixes) in results.into_iter().enumerate() {
            let case = &mut report["cases"][i];
            fixes.sort_by_key(|(priority, f)| {
                (
                    f["check"] != "ok",
                    f["tier"] == "blocked",
                    f["tier"] == "review",
                    *priority,
                )
            });
            for (_, f) in &mut fixes {
                if f["tier"] != "blocked" {
                    let n = numbers
                        .entry(name(&f["patch_id"]).to_owned())
                        .or_insert_with(|| {
                            seen += 1;
                            seen
                        });
                    f["number"] = json!(*n);
                } else if f["check"] == "ok" && f["patch"].as_str().is_some_and(|p| !p.is_empty()) {
                    let next = review_ids.len() + 1;
                    let id = review_ids
                        .entry(name(&f["patch_id"]).to_string())
                        .or_insert(next);
                    f["review_id"] = json!(format!("r{id}"));
                }
            }
            let accepted = fixes.iter().take_while(|(_, f)| f["check"] == "ok").count();
            case["fixes"] = Value::Array(fixes.into_iter().map(|(_, f)| f).collect());
            if accepted == 0 {
                case["guidance"] = case["guard"]
                    .as_str()
                    .map(|s| json!(s))
                    .unwrap_or_else(|| json!(structural::guidance(self, case)));
            }
            if !self.opt.json && (!self.opt.audit || accepted > 0) {
                if self.opt.audit || i != 0 {
                    terminal::cause(self.root, case, self.opt.short);
                }
                if accepted > 0 && (!self.opt.audit || case["category"] == "copy") {
                    terminal::heading(self.opt.short);
                }
                let mut last = None;
                for (idx, f) in list(&case["fixes"])[..accepted].iter().enumerate() {
                    let tier = name(&f["tier"]);
                    if last != Some(tier) {
                        terminal::section(tier, self.opt.short);
                        last = Some(tier);
                    }
                    terminal::fix(self.root, f, self.opt.short, idx == 0);
                }
                terminal::finish(case, self.opt.short, &token);
            }
        }
        if self.opt.audit {
            report["examined"] = json!(total);
            let inactive = list(&report["cases"])
                .iter()
                .filter(|case| {
                    case["fixes"][0]["proof"] == "could not confirm this site is compiled"
                })
                .count();
            let found = list(&report["cases"])
                .iter()
                .filter(|case| case["fixes"][0]["check"] == "ok")
                .count();
            report["audit_counts"] = json!({"sites":total,"findings":found,"unconfirmed":inactive,"other":total-found-inactive});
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
        let src: Source = Arc::from(src);
        let mut c = Candidate::one(
            Kind::Compiler,
            "edit",
            edit("a.rs", &src, 0..3, "a\nb").unwrap(),
        );
        let i = src.rfind("old").unwrap();
        c.edits.push(edit("a.rs", &src, i..i + 3, "new").unwrap());
        let patch = c.patch();
        assert!(!patch.contains("PRIVATE"));
        assert!(patch.contains("@@ -1,2 +1,3 @@"), "{patch}");
        assert!(patch.contains("@@ -8,2 +9,2 @@"), "{patch}");
    }
}
