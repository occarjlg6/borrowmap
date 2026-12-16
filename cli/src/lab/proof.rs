//! Match errors across byte edits, never by their ordinal in Cargo output.
use super::*;
use syn::{spanned::Spanned, visit::Visit};

// A cfg-disabled statement must not receive credit for compiling. Inject
// unique missing macro names after its attributes. Probe all sites together,
// retaining only errors emitted at the exact altered locations.
#[derive(Default)]
struct Sites {
    calls: BTreeMap<usize, usize>,
    bodies: BTreeMap<usize, usize>,
    items: Vec<(Range<usize>, usize)>,
}
impl<'ast> Visit<'ast> for Sites {
    fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
        self.calls.insert(
            c.method.span().byte_range().start,
            c.paren_token.span.open().byte_range().end,
        );
        syn::visit::visit_expr_method_call(self, c);
    }
    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = c.func.as_ref() {
            if let Some(last) = p.path.segments.last() {
                self.calls.insert(
                    last.ident.span().byte_range().start,
                    c.paren_token.span.open().byte_range().end,
                );
            }
        }
        syn::visit::visit_expr_call(self, c);
    }
    fn visit_block(&mut self, b: &'ast syn::Block) {
        // Keep any inner attributes before the marker.
        let at = b.stmts.first().map_or_else(
            || b.brace_token.span.close().byte_range().start,
            |stmt| stmt.span().byte_range().start,
        );
        self.bodies
            .insert(b.brace_token.span.open().byte_range().start, at);
        syn::visit::visit_block(self, b);
    }
    fn visit_stmt(&mut self, s: &'ast syn::Stmt) {
        let span = s.span().byte_range();
        let offset = match s {
            syn::Stmt::Local(l) => l.let_token.span.byte_range().start,
            syn::Stmt::Expr(_, _) | syn::Stmt::Macro(_) => span.start,
            _ => return syn::visit::visit_stmt(self, s),
        };
        self.items.push((span, offset));
        syn::visit::visit_stmt(self, s);
    }
}
type Key = (String, usize);
pub(super) fn live(
    ctx: &mut Lab<'_>,
    jobs: &[Job],
    report: &Value,
    cache: &BTreeMap<String, Vec<rank::Function>>,
) -> Result<Vec<bool>> {
    let mut files = BTreeMap::new();
    let mut probes: BTreeMap<Key, Edit> = BTreeMap::new();
    let mut used = vec![];
    let mut hit = BTreeSet::new();
    for j in jobs {
        let mut sites = vec![];
        let mut eligible = !j.c.edits.is_empty();
        for e in &j.c.edits {
            let file = e.file.as_str();
            let src = &e.original;
            let start = e.range.start;
            let map = files.entry(file.to_string()).or_insert_with(|| {
                let mut m = Sites::default();
                if let Ok(ast) = syntax::parse(src) {
                    m.visit_file(&ast)
                }
                m
            });
            let statement = map
                .items
                .iter()
                .filter(|(r, _)| r.contains(&start))
                .min_by_key(|(r, _)| r.len());
            // An audit's missing macro goes inside this call's argument
            // list. A cfg on an enclosing arm, element or block then disables
            // exactly the same probe as the proposed omission.
            let case = &report["cases"][j.idx];
            let within = ctx.opt.audit && case["category"] == "copy";
            let at = if within {
                let Some(at) = case["pins"][0]["byte_start"]
                    .as_u64()
                    .and_then(|n| map.calls.get(&(n as usize)))
                else {
                    eligible = false;
                    break;
                };
                *at
            } else if ctx.opt.audit {
                let Some(offset) =
                    rank::find(&cache[file], start).and_then(|f| map.bodies.get(&f.body))
                else {
                    eligible = false;
                    break;
                };
                *offset
            } else {
                statement
                    .map(|(_, n)| *n)
                    .or_else(|| rank::find(&cache[file], start).map(|f| f.body + 1))
                    .unwrap_or(start)
            };
            // A marker in front of an outer attribute could compile even when
            // the statement was excluded. Accept a byte-exact compiler span
            // inside an attributed statement only for that edit. Do not lend
            // its evidence to a different edit with the same insertion site.
            let covers = |p: &Value| {
                if p["file"] != file || p["role"] == "suggestion" {
                    return None;
                }
                let a = usize::try_from(p["byte_start"].as_u64()?).ok()?;
                let b = usize::try_from(p["byte_end"].as_u64()?).ok()?;
                Some((a, b))
            };
            let pins = list(&report["cases"][j.idx]["pins"]);
            if !ctx.opt.audit && src.get(at..).is_none_or(|s| s.starts_with('#')) {
                if !ctx.opt.audit
                    && pins.iter().filter_map(covers).any(|(a, b)| {
                        a <= start
                            && e.range.end <= b
                            && a < b
                            && statement.is_some_and(|(r, _)| r.contains(&a) && b <= r.end)
                    })
                {
                    continue;
                }
                eligible = false;
                break;
            }
            let key = (file.to_owned(), at);
            // For a failing build, rustc has already proved that a reported
            // expression is active. Reuse that evidence for the same statement.
            // An audit has no diagnostic evidence and must always run the probe.
            let end = e.range.end;
            if e.confirmed
                || !ctx.opt.audit
                    && pins.iter().filter_map(covers).any(|(a, b)| {
                        (a <= start && end <= b)
                            || statement.is_some_and(|(r, _)| {
                                r.contains(&a)
                                    && end <= r.end
                                    && src.get(r.clone()).is_some_and(|s| !s.contains("#["))
                            })
                    })
            {
                hit.insert(key.clone());
            } else if !probes.contains_key(&key) {
                let suffix = if within { ", " } else { "; " };
                let marker = format!("__borrowmap_site_{}!(){suffix}", probes.len());
                let Some(patch) = edit(file, src, at..at, &marker) else {
                    eligible = false;
                    break;
                };
                probes.insert(key.clone(), patch);
            }
            sites.push(key)
        }
        used.push((eligible, sites));
    }

    // Limit batches so rustc's diagnostic limits do not hide later locations.
    let mut batches = vec![probes.into_iter().collect::<Vec<_>>()];
    while let Some(entries) = batches.pop() {
        for chunk in entries.chunks(48) {
            let c = Candidate {
                edits: chunk.iter().map(|(_, e)| e.clone()).collect(),
                kind: Kind::Compiler,
                family: 0,
                title: String::new(),
                origin: String::new(),
            };
            let run = ctx.probe(&c, "Check that edited sites are active")?;
            for m in run.diagnostics() {
                let msg = name(&m["message"]);
                for ((file, offset), e) in chunk {
                    let token = e.replacement.split('!').next().unwrap();
                    if !msg.contains(&format!("'{token}'"))
                        && !msg.contains(&format!("{bt}{token}{bt}", bt = char::from(96)))
                    {
                        continue;
                    }
                    let expected = offset
                        + chunk
                            .iter()
                            .filter(|((f, o), _)| f == file && o < offset)
                            .map(|(_, p)| p.replacement.len())
                            .sum::<usize>();
                    if list(&m["spans"]).iter().any(|s| {
                        s["is_primary"] == true
                            && s["byte_start"] == expected
                            && Path::new(name(&s["file_name"])).ends_with(file)
                    }) {
                        hit.insert((file.clone(), *offset));
                    }
                }
            }
            // A deliberately broken dependency suppresses every diagnostic from
            // the crates above it. Repeat just the missed probes, by package.
            let pkgs = chunk
                .iter()
                .map(|((f, _), _)| ctx.package(f))
                .collect::<BTreeSet<_>>();
            if pkgs.len() > 1 {
                for pkg in pkgs {
                    let missed = chunk
                        .iter()
                        .filter(|(k, _)| !hit.contains(k) && ctx.package(&k.0) == pkg)
                        .cloned()
                        .collect::<Vec<_>>();
                    if !missed.is_empty() {
                        batches.push(missed);
                    }
                }
            }
        }
    }
    Ok(used
        .into_iter()
        .map(|(eligible, keys)| eligible && keys.iter().all(|k| hit.contains(k)))
        .collect())
}

pub(super) fn translated(file: &str, n: usize, c: &Candidate) -> usize {
    let mut shift = 0i64;
    for e in c.edits.iter().filter(|e| e.file == file) {
        let start = e.range.start;
        let end = e.range.end;
        if n >= end {
            shift += e.replacement.len() as i64 - (end - start) as i64
        } else if n > start {
            shift -= (n - start) as i64;
        }
    }
    (n as i64 + shift).max(0) as usize
}
pub(super) fn issues(report: &Value) -> impl Iterator<Item = &Value> {
    // Audit candidates also live in cases. They are hypotheses about
    // compiling code and must never count as outstanding diagnostics.
    list(&report["cases"])
        .iter()
        .filter(|c| c["kind"] != "audit")
        .chain(list(&report["other"]))
}
// A joint check cannot establish a solo error count. Report original
// diagnostics outside this function separately from observed batch errors.
pub(super) fn outside_function(
    report: &Value,
    target: &Value,
    funcs: &BTreeMap<String, Vec<rank::Function>>,
) -> usize {
    let p = primary(target);
    let file = name(&p["file"]);
    let f = funcs
        .get(file)
        .and_then(|fs| rank::find(fs, p["byte_start"].as_u64()? as usize));
    issues(report)
        .filter(|a| {
            let q = primary(a);
            q["file"] != file
                || !f.is_some_and(|f| {
                    q["byte_start"]
                        .as_u64()
                        .is_some_and(|n| f.contains(n as usize))
                })
        })
        .count()
}

pub(super) fn outside_packages(report: &Value, scope: &scope::Packages) -> usize {
    issues(report)
        .filter(|v| !scope.contains(name(&v["package"])))
        .count()
}
pub(super) fn same(a: &Value, b: &Value, c: &Candidate) -> bool {
    if a["package"] != b["package"] || a["code"] != b["code"] || a["title"] != b["title"] {
        return false;
    }
    let (a, b) = (primary(a), primary(b));
    a["file"] == b["file"]
        && b["byte_start"]
            == translated(
                name(&a["file"]),
                a["byte_start"].as_u64().unwrap_or_default() as usize,
                c,
            )
}
pub(super) fn judge(
    before: &Value,
    after: &Value,
    target: &Value,
    c: &Candidate,
    funcs: &BTreeMap<String, Vec<rank::Function>>,
    batch: bool,
) -> Value {
    let mut existing = issues(before).collect::<Vec<_>>();
    let mut fresh = vec![];
    let mut remains = None;
    for a in issues(after) {
        if let Some(i) = existing.iter().position(|b| same(b, a, c)) {
            let old = existing.remove(i);
            if old["id"] == target["id"] {
                remains = Some(a)
            }
        } else {
            fresh.push(a)
        }
    }
    let p = primary(target);
    let file = name(&p["file"]);
    let f = funcs
        .get(file)
        .and_then(|fs| rank::find(fs, p["byte_start"].as_u64().unwrap_or_default() as usize));
    let local = |v: &&Value| {
        let q = primary(v);
        let at = q["byte_start"].as_u64().unwrap_or_default() as usize;
        q["file"] == file
            && f.is_some_and(|f| {
                translated(file, f.start, c) <= at && at < translated(file, f.end, c)
            })
    };
    if remains.is_none() {
        remains = fresh
            .iter()
            .find(|a| local(a) && a["title"] == target["title"] && a["code"] == target["code"])
            .copied()
    }
    // A type error can hide borrow errors in unrelated functions. Reject
    // locally failing candidates now. Recheck all apparently successful
    // edits without them before accepting even one of those edits.
    if batch && !fresh.is_empty() {
        fresh.retain(local);
        if fresh.is_empty() && remains.is_none() {
            return json!({"check":"retry"});
        }
    }
    let count = issues(after).count();
    let status = if remains.is_some() {
        "rejected"
    } else if fresh.is_empty() {
        "ok"
    } else if fresh.iter().all(local) {
        "partial"
    } else {
        "rejected"
    };
    let proof = match status {
        "ok" if count == 0 => "rustc ok".to_string(),
        "ok" => format!(
            "resolved · {count} other error{}",
            if count == 1 { "" } else { "s" }
        ),
        "partial" => "new error in same function".to_string(),
        _ if remains.is_some() => "original error remains".to_string(),
        _ if fresh.iter().any(|v| {
            !list(&before["failed_packages"]).contains(&v["package"])
                && !list(&before["compiled_packages"]).contains(&v["package"])
        }) =>
        {
            "first observed error in a previously unchecked package".to_string()
        }
        _ => "new error elsewhere".to_string(),
    };
    let error = fresh
        .iter()
        .find(|v| local(v))
        .copied()
        .or(remains)
        .or_else(|| fresh.first().copied());
    json!({"check":status,"proof":proof,"error":error.map(|a|&a["rendered"]),"new_errors":fresh.iter().map(|f|json!({"code":f["code"],"title":f["title"],"location":primary(f)})).collect::<Vec<_>>(),"remaining":count})
}

/// A clean compile can still leave an explicit release ineffective. Compare
/// individual warning sites, since another instance of the same lint may
/// already exist elsewhere. Keep unrelated newly visible warnings for review.
pub(super) fn warnings(before: &Value, after: &Value, c: &Candidate) -> Vec<Value> {
    list(&after["warnings"])
        .iter()
        .filter(|w| {
            !list(&before["warnings"]).iter().any(|b| {
                b["package"] == w["package"]
                    && b["code"] == w["code"]
                    && b["file"] == w["file"]
                    && w["byte_start"]
                        == translated(
                            name(&b["file"]),
                            b["byte_start"].as_u64().unwrap_or_default() as usize,
                            c,
                        )
            })
        })
        .cloned()
        .collect()
}

pub(super) fn harmful(w: &Value) -> bool {
    matches!(
        name(&w["code"]),
        "dropping_references"
            | "dropping_copy_types"
            | "forgetting_references"
            | "forgetting_copy_types"
            | "unused_must_use"
            | "noop_method_call"
            | "dangling_pointers_from_temporaries"
            | "invalid_value"
            | "unconditional_recursion"
            | "let_underscore_lock"
            | "unused_results"
            | "map_unit_fn"
    )
}

/// A successful build can expose unrelated lints that a borrow error had
/// hidden. Withhold a diff only where the compiler points to the changed
/// operation or the specific helper it bypasses. Spans refer to the whole
/// compiler trial, which may contain edits to several different functions.
pub(super) fn warning_advice(
    choice: &Candidate,
    trial: &Candidate,
    warning: &Value,
) -> Option<&'static str> {
    let file = warning["file"].as_str()?;
    let at = usize::try_from(warning["byte_start"].as_u64()?).ok()?;
    match name(&warning["code"]) {
        "unused_assignments" => {
            for e in choice.edits.iter().filter(|e| e.file == file) {
                let end = translated(file, e.range.end, trial);
                if (end.saturating_sub(e.replacement.len())..end).contains(&at) {
                    return Some("[unused_assignments] The edited code writes a value that is never read. Check the order of the write and the last read.");
                }
            }
        }
        "dead_code" => {
            for e in choice.edits.iter().filter(|e| e.file == file) {
                let Ok(call) = syn::parse_str::<syn::ExprMethodCall>(e.before()) else {
                    continue;
                };
                let method = call.method.to_string();
                let files = trial.changes().ok()?;
                let site = files.get(file)?.get(at..)?;
                if site
                    .strip_prefix(&method)
                    .is_some_and(|tail| tail.trim_start().starts_with(['(', '<']))
                {
                    return Some("[dead_code] The method this change bypasses is now unused. Review how to keep its behavior in one place.");
                }
            }
        }
        _ => {}
    }
    None
}

/// A checked patch does not imply an available action. When every patch
/// lost its number, direct the reader to the first blocker without implying
/// the other alternatives failed for the same reason.
pub(super) fn review_guidance(fix: &Value) -> Option<String> {
    let id = fix["review_id"].as_str()?;
    let tests = &fix["tests"];
    let reason = if let Some(advice) = fix["advisory"].as_str() {
        advice.to_owned()
    } else if tests["timed_out"] == true {
        "Verification timed out. Isolate slow tests or increase --test-timeout before trying again."
            .into()
    } else if let Some(feature) = tests["lost_features"][0].as_str() {
        if tests["scope"] == "affected" {
            format!("Tests lost {feature}. Try --test-scope selected with the same Cargo features.")
        } else {
            format!("Tests lost {feature}. Enable that feature through a package in the test selection.")
        }
    } else if let Some(pkg) = tests["outside_selection"][0].as_str() {
        format!(
            "Include the edited package {pkg} in the test selection before relying on this change."
        )
    } else if let Some(failure) = tests["new_failure_details"][0]["name"].as_str() {
        format!("Check the behavior expected by {failure}. It failed after this edit.")
    } else if let Some(pkg) = list(&tests["protected"])
        .iter()
        .find(|p| list(&tests["edited"]).contains(*p))
        .and_then(Value::as_str)
    {
        format!("Review the workspace test policy for {pkg} and verify the affected code in a suitable environment.")
    } else if let Some(missing) = tests["missing"][0].as_str() {
        format!("Check why {missing} did not run after this edit.")
    } else {
        "Inspect the incomplete test results and resolve the verification error before editing."
            .into()
    };
    Some(format!("Review {id} manually. {reason}"))
}
