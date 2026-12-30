//! Plan build selections. Only Cargo plus the activity probes can say which
//! sites are compiled. Source conditions here are hints for ordering builds.
use super::*;
use syn::{punctuated::Punctuated, visit::Visit, Meta, Token};

pub(super) struct Row {
    pub name: String,
    pub opt: Options,
    pub description: Value,
}
pub(super) struct Plan {
    pub rows: Vec<Row>,
    pub description: Value,
    pub checks: u64,
    pub seconds: u64,
}

#[derive(Default)]
struct Hints {
    other_conditions: BTreeSet<String>,
    single: BTreeSet<String>,
    positive: BTreeSet<String>,
    negative: BTreeSet<String>,
    required_any: BTreeSet<BTreeSet<String>>,
    groups: BTreeSet<BTreeSet<String>>,
    conflicts: BTreeSet<BTreeSet<String>>,
}

fn members(m: &syn::MetaList) -> Punctuated<Meta, Token![,]> {
    m.parse_args_with(Punctuated::parse_terminated)
        .unwrap_or_default()
}
impl Hints {
    fn inspect(&mut self, m: &Meta, negative: bool) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        match m {
            Meta::NameValue(pair) if pair.path.is_ident("feature") => {
                if let syn::Expr::Lit(expr) = &pair.value {
                    if let syn::Lit::Str(s) = &expr.lit {
                        self.single.insert(s.value());
                        if negative {
                            self.negative.insert(s.value());
                        } else {
                            self.positive.insert(s.value());
                            names.insert(s.value());
                        }
                    }
                }
            }
            Meta::List(list) if list.path.is_ident("cfg_attr") => {
                let mut nested = members(list).into_iter();
                if let Some(condition) = nested.next() {
                    names.extend(self.inspect(&condition, negative));
                }
                for sub in nested {
                    if sub.path().is_ident("cfg") || sub.path().is_ident("cfg_attr") {
                        names.extend(self.inspect(&sub, negative));
                    }
                }
                if names.len() > 1 {
                    self.groups.insert(names.clone());
                }
            }
            Meta::List(list) => {
                let neg = negative ^ list.path.is_ident("not");
                let conjunction =
                    (!neg && list.path.is_ident("all")) || (neg && list.path.is_ident("any"));
                for sub in members(list) {
                    let item = self.inspect(&sub, neg);
                    if conjunction || list.path.is_ident("not") || list.path.is_ident("cfg") {
                        names.extend(item);
                    }
                }
                if conjunction && names.len() > 1 {
                    self.groups.insert(names.clone());
                }
            }
            _ => {
                if let Some(name) = m.path().get_ident() {
                    self.other_conditions.insert(name.to_string());
                }
            }
        };
        names
    }
}
impl<'ast> Visit<'ast> for Hints {
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if m.path.is_ident("cfg") {
            if let Ok(condition) = m.parse_body::<Meta>() {
                self.inspect(&condition, false);
            }
        }
    }

    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        if !item.mac.path.is_ident("compile_error") {
            syn::visit::visit_item_macro(self, item);
            return;
        }
        // Avoid deliberately proposing a direct feature conflict. This is
        // only an ordering hint. Preserve explicitly requested combinations.
        for attr in &item.attrs {
            let Ok(Meta::List(inner)) = attr.parse_args::<Meta>() else {
                continue;
            };
            if !attr.path().is_ident("cfg") {
                continue;
            }
            // A disabled-default row may need at least one named feature.
            // This is a hint only. Parent modules and dependency forwarding
            // can make a syntactically guarded compile_error! unreachable.
            if inner.path.is_ident("not") {
                let outer = members(&inner);
                if let Some(Meta::List(any)) = outer.first().filter(|_| outer.len() == 1) {
                    if any.path.is_ident("any") {
                        let terms = members(any);
                        let names: BTreeSet<_> = terms
                            .iter()
                            .filter_map(|term| {
                                let Meta::NameValue(pair) = term else {
                                    return None;
                                };
                                let syn::Expr::Lit(expr) = &pair.value else {
                                    return None;
                                };
                                let syn::Lit::Str(value) = &expr.lit else {
                                    return None;
                                };
                                pair.path.is_ident("feature").then(|| value.value())
                            })
                            .collect();
                        if !names.is_empty() && names.len() == terms.len() {
                            self.required_any.insert(names);
                        }
                    }
                }
                continue;
            }
            if !inner.path.is_ident("all") {
                continue;
            }
            let elements = members(&inner);
            let mut names = BTreeSet::new();
            for atom in &elements {
                if let Meta::NameValue(_) = atom {
                    names.extend(self.inspect(atom, false));
                }
            }
            if names.len() > 1 && names.len() == elements.len() {
                self.conflicts.insert(names);
            }
        }
    }
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        if attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr") {
            self.inspect(&attr.meta, false);
        }
    }
}

fn collect_hints(
    root: &Path,
    meta: &Value,
    selected: &BTreeSet<&str>,
    run: &runner::Run,
    notes: &mut Vec<String>,
) -> Result<BTreeMap<String, Hints>> {
    let mut hints = BTreeMap::<String, Hints>::new();
    let mut dirs = list(&meta["packages"])
        .iter()
        .filter_map(|p| {
            let dir = Path::new(p["manifest_path"].as_str()?)
                .parent()?
                .strip_prefix(root)
                .ok()?;
            Some((dir, p["name"].as_str()?))
        })
        .collect::<Vec<_>>();
    dirs.sort_by_key(|(d, _)| std::cmp::Reverse(d.components().count()));
    let mut paths = vec![];
    lab::audit::files(root, root, &mut paths)?;
    paths.sort();
    let mut budget = 16 * 1024 * 1024u64;
    let mut skipped = 0;
    for file in paths {
        run.checkpoint()?;
        let Some((_, pkg)) = dirs
            .iter()
            .find(|(path, _)| Path::new(&file).starts_with(path))
        else {
            continue;
        };
        if !selected.contains(pkg) {
            continue;
        }
        let size = root
            .join(&file)
            .symlink_metadata()
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        if size > budget || size > 2 * 1024 * 1024 {
            skipped += 1;
            continue;
        }
        budget -= size;
        let Some(src) = workspace::source(root, &file) else {
            skipped += 1;
            continue;
        };
        if !src.contains("cfg") {
            continue;
        }
        if let Ok(ast) = syn::parse_file(&src) {
            hints.entry((*pkg).to_owned()).or_default().visit_file(&ast);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        notes.push(format!(
            "{skipped} source files skipped while collecting configuration hints."
        ));
    }
    let other = hints
        .values()
        .flat_map(|h| &h.other_conditions)
        .collect::<BTreeSet<_>>();
    if !other.is_empty() {
        let names = other
            .iter()
            .take(6)
            .map(|name| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        notes.push(format!("Non-feature cfg conditions include {names}. These are fixed by the target, compiler or build. Check other supported environments separately."));
    }
    Ok(hints)
}

fn requested(flags: &[String]) -> BTreeSet<&str> {
    let mut keys = BTreeSet::new();
    let mut it = flags.iter().map(String::as_str);
    while let Some(f) = it.next() {
        let v = if matches!(f, "--features" | "-F") {
            it.next()
        } else {
            f.strip_prefix("-F")
                .or_else(|| f.strip_prefix("--features="))
        };
        if let Some(v) = v {
            keys.extend(
                v.trim_start_matches('=')
                    .split([',', ' '])
                    .filter(|s| !s.is_empty()),
            );
        }
    }
    keys
}

// Expand only aliases between declared features of one package. Dependency
// features and optional edges belong to Cargo's resolver. Cycles are legal.
fn expand_local(enabled: &mut BTreeSet<String>, edges: &BTreeMap<String, Vec<String>>) {
    let mut stack: Vec<_> = enabled.iter().cloned().collect();
    while let Some(key) = stack.pop() {
        for feature in edges.get(&key).into_iter().flatten() {
            if enabled.insert(feature.clone()) {
                stack.push(feature.clone());
            }
        }
    }
}

// Sort by why a build was proposed, then by package and feature. Keep
// explicit selectors intact, even when this prevents exploring a branch.
fn proposals(
    root: &Path,
    meta: &Value,
    selection: &Value,
    opt: &Options,
    notes: &mut Vec<String>,
) -> Result<Vec<(Vec<String>, String)>> {
    let mut out = vec![(vec![], "Requested build".to_string())];
    if selection["exact"] != true {
        notes.push("Package selector is ambiguous. Only the requested build is planned.".into());
        return Ok(out);
    }
    if opt.flags.iter().any(|f| f == "--all-features") {
        notes.push("Keeping --all-features. Omit it to explore individual features.".into());
        return Ok(out);
    }
    let selected = list(&selection["selected"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let hints = collect_hints(root, meta, &selected, &opt.run, notes)?;
    let already = requested(&opt.flags);
    let mut additions = BTreeMap::<Vec<String>, (u8, String)>::new();
    let mut defaults = false;
    let mut implied = BTreeSet::<String>::new();
    let mut conflicts = vec![];
    let mut requirements = vec![];
    let mut aliases = BTreeMap::<String, Vec<String>>::new();
    let mut paired = BTreeSet::new();
    let mut present = BTreeSet::<String>::new();
    for p in list(&meta["packages"]) {
        let Some(pkg) = p["name"].as_str().filter(|s| selected.contains(s)) else {
            continue;
        };
        let Some(declared) = p["features"].as_object() else {
            continue;
        };
        defaults |= declared.contains_key("default");
        if declared.contains_key("default") {
            implied.insert(format!("{pkg}/default"));
        }
        for (key, atoms) in declared {
            let local = list(atoms)
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| declared.contains_key(*name))
                .map(|name| format!("{pkg}/{name}"))
                .collect::<Vec<_>>();
            if !local.is_empty() {
                aliases.insert(format!("{pkg}/{key}"), local);
            }
        }
        if let Some(h) = hints.get(pkg) {
            for feature in h.positive.intersection(&h.negative) {
                if feature != "default" && declared.contains_key(feature) {
                    paired.insert(format!("{pkg}/{feature}"));
                }
            }
            for group in &h.required_any {
                requirements.push(
                    group
                        .iter()
                        .map(|s| format!("{pkg}/{s}"))
                        .collect::<BTreeSet<_>>(),
                );
            }
            for group in &h.conflicts {
                conflicts.push(
                    group
                        .iter()
                        .map(|s| format!("{pkg}/{s}"))
                        .collect::<BTreeSet<_>>(),
                );
            }
        }
        for f in &already {
            if f.contains('/') {
                present.insert((*f).to_string());
            } else if selected.len() == 1 {
                present.insert(format!("{pkg}/{f}"));
            }
        }
        let mut offer = |priority: u8, names: &BTreeSet<String>, reason: &str| {
            if names
                .iter()
                .any(|name| name == "default" || !declared.contains_key(name))
            {
                return;
            }
            let missing = names
                .iter()
                .filter_map(|name| {
                    let full = format!("{pkg}/{name}");
                    if already.contains(full.as_str())
                        || (selected.len() == 1 && already.contains(name.as_str()))
                    {
                        None
                    } else {
                        Some(full)
                    }
                })
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                let entry = additions
                    .entry(missing)
                    .or_insert((priority, reason.into()));
                if priority < entry.0 {
                    *entry = (priority, reason.into());
                }
            }
        };
        let hint = hints.get(pkg);
        for group in hint.into_iter().flat_map(|h| &h.groups) {
            offer(0, group, "Features used together in cfg");
        }
        for target in list(&p["targets"]) {
            let group = list(&target["required-features"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            offer(1, &group, "Feature required by a target");
        }
        for name in declared.keys() {
            let (rank, why) = if hint.is_some_and(|h| h.single.contains(name)) {
                (2, "Feature named in cfg")
            } else {
                (3, "Declared feature")
            };
            offer(rank, &BTreeSet::from([name.clone()]), why);
        }
    }
    let toggle = defaults && !opt.flags.iter().any(|f| f == "--no-default-features");
    expand_local(&mut present, &aliases);
    if toggle {
        expand_local(&mut implied, &aliases);
    } else {
        implied.clear();
    }

    // Spend an early row on opposite cfg arms before repeating each
    // selection with defaults toggled. The sample is bounded, deterministic
    // and still has to pass its own baseline. Never force --all-features.
    let mut sample = vec![];
    let mut enabled: BTreeSet<_> = present.union(&implied).cloned().collect();
    for name in paired {
        if enabled.contains(&name) {
            continue;
        }
        let mut trial = enabled.clone();
        trial.insert(name.clone());
        expand_local(&mut trial, &aliases);
        if !conflicts.iter().any(|c| c.is_subset(&trial)) {
            enabled = trial;
            sample.push(name);
        }
        if sample.len() == 8 {
            break;
        }
    }
    let mut seen = BTreeSet::new();
    if !sample.is_empty() {
        let flags = vec!["--features".into(), sample.join(",")];
        seen.insert(flags.clone());
        out.push((
            flags,
            "Sample features used in both positive and negative cfg conditions".into(),
        ));
    }
    let mut later = vec![];
    let mut guarded = vec![];
    if toggle {
        let disabled = vec!["--no-default-features".into()];
        if requirements.iter().any(|group| group.is_disjoint(&present)) {
            guarded.push((
                disabled,
                "Defaults off may trigger a required-feature compile_error!".into(),
            ));
        } else {
            out.push((disabled, "Build without package defaults".into()));
        }
    }
    let mut ordered = additions
        .into_iter()
        .map(|(names, (rank, reason))| (rank, names.join(","), reason))
        .collect::<Vec<_>>();
    ordered.sort();
    let mut suppressed = BTreeSet::new();
    for (_, names, why) in &ordered {
        let nameset = names
            .split(',')
            .map(str::to_string)
            .collect::<BTreeSet<_>>();
        for without in [false, true] {
            if without && !toggle {
                continue;
            }
            let mut full = present.clone();
            let mut flags = vec![];
            if without {
                flags.push("--no-default-features".into());
            } else {
                full.extend(implied.iter().cloned());
            }
            // Drop explicitly requested or default-implied features only
            // from our additions. Preserve the user's own flag sequence.
            let missing = nameset.difference(&full).cloned().collect::<Vec<_>>();
            if missing.is_empty() {
                continue;
            }
            flags.extend(["--features".into(), missing.join(",")]);
            if !seen.insert(flags.clone()) {
                continue;
            }
            full.extend(nameset.iter().cloned());
            if !requirements.is_empty() || !conflicts.is_empty() {
                expand_local(&mut full, &aliases);
            }
            if let Some(conflict) = conflicts.iter().find(|c| c.is_subset(&full)) {
                suppressed.insert(conflict.iter().cloned().collect::<Vec<_>>().join(" + "));
                continue;
            }
            if requirements.iter().any(|group| group.is_disjoint(&full)) {
                guarded.push((
                    flags,
                    "May trigger a required-feature compile_error!".into(),
                ));
            } else if without {
                later.push((flags, "Try this selection without package defaults".into()));
            } else {
                out.push((flags, why.clone()));
            }
        }
    }
    out.extend(later);
    if !guarded.is_empty() {
        notes.push("Moved potentially unsupported feature selections to the end based on compile_error! guards. Cargo still decides what builds.".into());
        out.extend(guarded);
    }
    for group in suppressed {
        notes.push(format!("Skipped a proposed combination guarded by compile_error! ({group}). Explicit selections are always kept."));
    }
    Ok(out)
}

pub(super) fn prepare(start: &Path, root: &Path, meta: &Value, opt: &Options) -> Result<Plan> {
    let selection = lab::Lab::new(root, root, start, meta, opt).selection(&Value::Null);
    let mut notes=vec!["Feature builds are sampled. Targets and package selectors stay fixed. Cargo resolves feature forwarding.".to_string()];
    let checks = opt.max_trials.unwrap_or(512);
    let seconds = opt.matrix_timeout.unwrap_or(180);
    let max = opt.max_configs.unwrap_or(8);
    let choices = proposals(root, meta, &selection, opt, &mut notes)?;
    let omitted_count = choices.len().saturating_sub(max);
    let mut omitted = vec![];
    let mut rows = vec![];
    for (idx, (extra, reason)) in choices.into_iter().take(max + 128).enumerate() {
        let mut row = opt.clone();
        row.matrix = false;
        row.plan = false;
        row.max_configs = None;
        row.max_trials = None;
        row.matrix_timeout = None;
        row.flags.extend(extra);
        let name = format!("m{}", idx + 1);
        let command = row.plain_command();
        let check = lab::Lab::new(root, root, start, meta, &row).baseline_command();
        let description =
            json!({"name":name,"reason":reason,"flags":row.flags,"command":command,"check":check});
        if idx < max {
            rows.push(Row {
                name,
                opt: row,
                description,
            });
        } else {
            omitted.push(description);
        }
    }
    let description = json!({"kind":"borrowmap-matrix-plan","selection":selection,"rows":rows.iter().map(|r|&r.description).collect::<Vec<_>>(),
        "omitted":omitted,"omitted_count":omitted_count,"notes":notes,
        "limits":{"configurations":max,"seconds":seconds,"cargo_checks":checks},"verify_tests":opt.tests,"review_only":true});
    Ok(Plan {
        rows,
        description,
        checks,
        seconds,
    })
}
