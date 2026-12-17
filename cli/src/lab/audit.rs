//! Generate omissions to ask the compiler about. A finding only describes
//! this build, not the behaviour of Clone, Drop or an external caller.
use super::*;
use proc_macro2::Span;
use std::process::Command;
use syn::{
    spanned::Spanned, visit::Visit, Expr, FnArg, Signature, Type, TypeParamBound, Visibility,
};

type Lines = BTreeMap<String, Vec<Range<usize>>>;

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .current_dir(root)
        .arg("--literal-pathspecs")
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run git for --diff ({e})"))?;
    if !output.status.success() {
        return Err(format!(
            "Cannot compute --diff ({})",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

/// Git diff excludes untracked files. Report the size of that blind spot
/// without copying their paths into the saved report.
pub(super) fn untracked(root: &Path) -> Result<usize> {
    let out = git(
        root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ],
    )?;
    Ok(out
        .split(|b| *b == 0)
        .filter(|path| {
            path.ends_with(b".rs") && !path.split(|b| *b == b'/').any(|p| p == b"target")
        })
        .count())
}

// Read only the new side of zero-context hunks. An entirely removed
// section has zero new lines and cannot contain any finding.
fn hunk(header: &str) -> Option<Range<usize>> {
    let right = header
        .strip_prefix("@@ -")?
        .split_once(" +")?
        .1
        .split_once(" @@")?
        .0;
    let (line, n) = right.split_once(',').unwrap_or((right, "1"));
    let start: usize = line.parse().ok()?;
    Some(start..start.checked_add(n.parse().ok()?)?)
}
fn changed(root: &Path, revision: &str) -> Result<Lines> {
    if revision.is_empty() || revision.starts_with('-') {
        return Err("Supply a Git revision to --diff".into());
    }
    let id = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )?;
    let id = std::str::from_utf8(&id).map_err(|e| e.to_string())?.trim();
    if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Git did not resolve --diff to a commit".into());
    }
    let common = [
        "diff",
        "--relative",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--inter-hunk-context=0",
    ];
    let paths = git(
        root,
        &[&common[..], &["--name-only", "-z", id, "--", "."]].concat(),
    )?;
    let mut files = Lines::new();
    for bytes in paths.split(|b| *b == 0) {
        let Ok(file) = std::str::from_utf8(bytes) else {
            continue;
        };
        if !file.ends_with(".rs") || !root.join(file).is_file() {
            continue;
        }
        let diff = git(root, &[&common[..], &["-U0", id, "--", file]].concat())?;
        let ranges = String::from_utf8_lossy(&diff)
            .lines()
            .filter_map(hunk)
            .filter(|r| !r.is_empty())
            .collect::<Vec<_>>();
        if !ranges.is_empty() {
            files.insert(file.to_owned(), ranges);
        }
    }
    Ok(files)
}

pub(crate) fn files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let e = entry.map_err(|e| e.to_string())?;
        let ty = e.file_type().map_err(|e| e.to_string())?;
        if ty.is_dir() && e.file_name() != "target" && e.file_name() != ".git" {
            files(root, &e.path(), out)?;
        } else if ty.is_file() && e.path().extension().is_some_and(|s| s == "rs") {
            if let Some(file) = e.path().strip_prefix(root).ok().and_then(Path::to_str) {
                out.push(workspace::report_path(file));
            }
        }
    }
    Ok(())
}

pub(super) fn candidates(
    root: &Path,
    meta: &Value,
    diff: Option<&str>,
    public: bool,
) -> Result<Vec<(Value, Candidate)>> {
    let filter = diff.map(|r| changed(root, r)).transpose()?;
    let mut paths = Vec::new();
    if let Some(lines) = &filter {
        paths.extend(lines.keys().cloned());
    } else {
        files(root, root, &mut paths)?;
        paths.sort();
    }
    let meta_root = Path::new(
        meta["workspace_root"]
            .as_str()
            .ok_or("Missing workspace root")?,
    );
    let mut members = list(&meta["packages"])
        .iter()
        .filter_map(|p| {
            let dir = Path::new(p["manifest_path"].as_str()?)
                .parent()?
                .strip_prefix(meta_root)
                .ok()?;
            Some((dir, p["name"].as_str()?))
        })
        .collect::<Vec<_>>();
    members.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.components().count()));
    let mut out = vec![];
    let mut budget = 128 * 1024 * 1024usize;
    for file in paths {
        let Some((_, package)) = members
            .iter()
            .find(|(dir, _)| Path::new(&file).starts_with(dir))
        else {
            continue;
        };
        if root
            .join(&file)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 2 * 1024 * 1024)
        {
            return Err(format!("Audit cannot read {file} (over 2 MiB). Split this file or use --diff REV to limit the audit to other changed files."));
        }
        let Some(src) = source(root, &file) else {
            continue;
        };
        let Ok(ast) = syntax::parse(&src) else {
            continue;
        };
        // Use the same enclosing-module and target decision as the ranker.
        // An unresolved library module or re-export remains potentially public.
        let mut scan = Scan {
            public: true,
            ..Scan::default()
        };
        scan.visit_file(&ast);
        let functions = rank::functions(&src);
        let library = rank::library(meta, Some(package), &file);
        for site in &mut scan.sites {
            if site.category == "public"
                && (!library || rank::find(&functions, site.range.start).is_some_and(|f| !f.public))
            {
                site.category = "private";
            }
        }
        scan.sites
            .retain(|site| public || site.category != "public");
        if !scan.sites.is_empty() {
            budget=budget.checked_sub(src.len()).ok_or_else(||format!("Audit reached 128 MiB of unique files at {file}. Limit the search with --diff REV."))?;
        }
        for mut site in scan.sites {
            if site.category != "copy"
                && src.get(site.range.clone()) == Some("mut")
                && src[site.range.end..].starts_with(' ')
            {
                site.range.end += 1;
            }
            let at = site.token.start();
            if let Some(lines) = filter.as_ref().and_then(|f| f.get(&file)) {
                if !lines.iter().any(|r| r.contains(&at.line)) {
                    continue;
                }
            }
            let Some(snippet) = src.get(site.range.clone()) else {
                continue;
            };
            if snippet.contains("//") || snippet.contains("/*") {
                continue;
            }
            let replacement = match site.keep {
                None => String::new(),
                Some((range, parens)) => {
                    let Some(inner) = src.get(range) else {
                        continue;
                    };
                    if parens {
                        format!("({inner})")
                    } else {
                        inner.to_string()
                    }
                }
            };
            let Some(e) = edit(&file, &src, site.range, &replacement) else {
                continue;
            };
            let mut pin = excerpt(
                &file,
                &src,
                "conflict",
                &site.title,
                at.line,
                at.column + 1,
                site.token.end().column + 1,
            );
            pin["primary"] = json!(true);
            pin["byte_start"] = json!(site.token.byte_range().start);
            pin["byte_end"] = json!(site.token.byte_range().end);
            let mut case = json!({"kind":"audit","category":site.category,"code":"Audit","title":site.title,
              "id":format!("{}:{}:{}:Audit",file,at.line,at.column+1),"package":package,"pins":[pin],"fixes":[],"suggestions":[]});
            let impact = scan.context.get(&site.token.byte_range().start);
            case["impact"] = json!(impact.map_or("direct", |s| s.0));
            if let Some((_, reason)) = impact {
                case["impact_reason"] = json!(reason);
            }
            let family = if site.category == "copy" { 1 } else { 3 };
            out.push((
                case,
                Candidate::one(
                    if family == 1 {
                        Kind::RemoveCopy
                    } else {
                        Kind::Signature
                    },
                    &site.title,
                    e,
                )
                .family(family),
            ));
        }
    }
    // Keep source order within a group. This never changes the compiler
    // evidence, whether the user may apply a change or how it is checked.
    out.sort_by_key(|(case, _)| priority(case));
    Ok(out)
}

pub(crate) fn priority(case: &Value) -> u8 {
    match case["impact"].as_str() {
        Some("indirect") => 1,
        Some("low") => 2,
        _ => 0,
    }
}

struct Site {
    title: String,
    category: &'static str,
    token: Span,
    range: Range<usize>,
    keep: Option<(Range<usize>, bool)>,
}
#[derive(Default)]
struct Scan {
    public: bool,
    sites: Vec<Site>,
    context: BTreeMap<usize, (&'static str, &'static str)>,
}

// A probe in the function body cannot tell whether an individual parameter
// was compiled. Keep skipping conditionally shaped parameters. Calls in
// expressions get separate, exact compiler probes in proof::live.
#[derive(Default)]
struct Conditional(bool);
impl<'ast> Visit<'ast> for Conditional {
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        self.0 |= attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr");
    }
    fn visit_expr(&mut self, _: &'ast Expr) {}
    fn visit_stmt(&mut self, _: &'ast syn::Stmt) {}
}

// Removing the sole occurrence of a locally declared lifetime merely
// changes spelling. Keep explicit ties to other inputs, outputs, bounds,
// and lifetimes from an enclosing impl.
#[derive(Default)]
struct Lifetimes(BTreeMap<String, usize>);
impl<'ast> Visit<'ast> for Lifetimes {
    fn visit_lifetime(&mut self, lt: &'ast syn::Lifetime) {
        *self.0.entry(lt.ident.to_string()).or_default() += 1;
    }
}

impl Scan {
    fn signature(&mut self, sig: &Signature, vis: &Visibility, block: &syn::Block) {
        // Public contracts are reviewed separately. Never mutate the
        // signature of a trait implementation or externally linked function.
        let mut conditional = Conditional::default();
        conditional.visit_signature(sig);
        if sig.abi.is_some() || conditional.0 {
            return;
        }
        let category = if matches!(vis, Visibility::Public(_)) {
            if !self.public {
                return;
            }
            "public"
        } else {
            "private"
        };
        let mut times = Lifetimes::default();
        times.visit_signature(sig);
        let first = self.sites.len();
        let mut offer = |label: &str, token: Span, range: Range<usize>| {
            self.sites.push(Site {
                title: format!("{} · {label}", sig.ident),
                category,
                token,
                range,
                keep: None,
            })
        };
        for param in &sig.inputs {
            if let FnArg::Typed(a) = param {
                if matches!(a.pat.as_ref(), syn::Pat::Wild(_)) {
                    if let Type::Reference(r) = a.ty.as_ref() {
                        if let Some(token) = r.mutability {
                            self.context.insert(token.span.byte_range().start, ("low",
                                "The argument is ignored. The signature may match a callback contract."));
                        }
                    }
                }
            }
            let (lt, mutable) = match param {
                FnArg::Receiver(r) => {
                    let Some((_, ref lt)) = r.reference else {
                        continue;
                    };
                    (lt.as_ref(), r.mutability)
                }
                FnArg::Typed(a) => {
                    let Type::Reference(r) = a.ty.as_ref() else {
                        continue;
                    };
                    (r.lifetime.as_ref(), r.mutability)
                }
            };
            if let Some(token) = mutable {
                let label = match (param, lt) {
                    (FnArg::Receiver(_), None) => "Replace &mut self with &self",
                    (FnArg::Receiver(_), _) => "Borrow self without mut",
                    (FnArg::Typed(_), _) => "Borrow the argument without mut",
                };
                offer(label, token.span, token.span.byte_range());
            }
            if let Some(t) = lt.filter(|t| t.ident != "_") {
                if times.0.get(&t.ident.to_string()) == Some(&2)
                    && sig
                        .generics
                        .lifetimes()
                        .any(|d| d.lifetime.ident == t.ident)
                {
                    continue;
                }
                offer(
                    "Try eliding this input lifetime",
                    t.span(),
                    t.span().byte_range(),
                );
            }
        }
        let bounds = |out: &mut Vec<Site>,
                      bounds: &syn::punctuated::Punctuated<TypeParamBound, syn::Token![+]>,
                      colon: Option<Span>| {
            for (i, pair) in bounds.pairs().enumerate() {
                let TypeParamBound::Lifetime(lt) = pair.value() else {
                    continue;
                };
                if lt.ident != "static" {
                    continue;
                }
                let token = lt.span();
                let mut range = token.byte_range();
                if let Some(plus) = pair.punct() {
                    range.end = plus.span.byte_range().end;
                } else if i > 0 {
                    let Some(prev) = bounds.pairs().nth(i - 1) else {
                        continue;
                    };
                    let Some(plus) = prev.punct() else { continue };
                    range.start = plus.span.byte_range().start;
                } else if let Some(colon) = colon {
                    range.start = colon.byte_range().start;
                } else {
                    continue;
                }
                out.push(Site {
                    title: format!("{} · Try removing the 'static bound", sig.ident),
                    category,
                    token,
                    range,
                    keep: None,
                });
            }
        };
        for arg in &sig.inputs {
            if let FnArg::Typed(a) = arg {
                if let Type::ImplTrait(t) = a.ty.as_ref() {
                    bounds(&mut self.sites, &t.bounds, None);
                }
            }
        }
        for t in sig.generics.type_params() {
            bounds(&mut self.sites, &t.bounds, t.colon_token.map(|t| t.span));
        }
        if let Some(w) = &sig.generics.where_clause {
            for (i, pair) in w.predicates.pairs().enumerate() {
                let syn::WherePredicate::Type(t) = pair.value() else {
                    continue;
                };
                if t.bounds.len() != 1 {
                    bounds(&mut self.sites, &t.bounds, None);
                    continue;
                }
                let Some(TypeParamBound::Lifetime(lt)) = t.bounds.first() else {
                    continue;
                };
                if lt.ident != "static" {
                    continue;
                }
                let range = if w.predicates.len() == 1 {
                    w.span().byte_range()
                } else if let Some(comma) = pair.punct() {
                    t.span().byte_range().start..comma.span.byte_range().end
                } else {
                    let Some(prev) = w.predicates.pairs().nth(i - 1) else {
                        continue;
                    };
                    let Some(comma) = prev.punct() else { continue };
                    comma.span.byte_range().start..t.span().byte_range().end
                };
                self.sites.push(Site {
                    title: format!("{} · Try removing the 'static bound", sig.ident),
                    category,
                    token: lt.span(),
                    range,
                    keep: None,
                });
            }
        }
        if block.stmts.is_empty() {
            for site in &self.sites[first..] {
                self.context.insert(site.token.byte_range().start, ("low",
                    "This function has an empty body. Check whether its signature matches a callback."));
            }
        }
    }

    fn arguments<'a>(&mut self, args: impl Iterator<Item = &'a Expr>) {
        for arg in args {
            if let Expr::MethodCall(call) = arg {
                if matches!(
                    call.method.to_string().as_str(),
                    "to_owned" | "to_string" | "to_vec" | "into_owned"
                ) {
                    self.context.insert(call.method.span().byte_range().start, ("indirect",
                        "The callee may still convert this argument. Check its implementation before claiming a saving."));
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Scan {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.signature(&f.sig, &f.vis, &f.block);
        self.visit_block(&f.block);
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        for member in &i.items {
            if let syn::ImplItem::Fn(f) = member {
                if i.trait_.is_none() {
                    self.signature(&f.sig, &f.vis, &f.block);
                }
                self.visit_block(&f.block);
            }
        }
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.arguments(call.args.iter());
        let method = call.method.to_string();
        if call.args.is_empty()
            && call.turbofish.is_none()
            && matches!(
                method.as_str(),
                "clone" | "to_owned" | "to_string" | "to_vec" | "into_owned"
            )
        {
            self.sites.push(Site {
                title: format!("Remove explicit .{method}()"),
                category: "copy",
                token: call.method.span(),
                keep: None,
                range: call.dot_token.span.byte_range().start..call.span().byte_range().end,
            });
        }
        syn::visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        self.arguments(call.args.iter());
        if let (Expr::Path(p), Some(Expr::Reference(r))) = (call.func.as_ref(), call.args.first()) {
            let mut parts = p.path.segments.iter().rev();
            if call.args.len() == 1
                && r.mutability.is_none()
                && parts.next().is_some_and(|s| s.ident == "clone")
                && parts
                    .next()
                    .is_some_and(|s| matches!(s.ident.to_string().as_str(), "Arc" | "Rc" | "Clone"))
            {
                // Preserve precedence when moving a compound receiver out
                // of a call, without keeping any trailing argument comma.
                let parens = !matches!(
                    r.expr.as_ref(),
                    Expr::Path(_)
                        | Expr::Field(_)
                        | Expr::Index(_)
                        | Expr::Paren(_)
                        | Expr::Call(_)
                        | Expr::MethodCall(_)
                );
                self.sites.push(Site {
                    title: "Remove the explicit clone".into(),
                    category: "copy",
                    token: p.path.segments.last().unwrap().ident.span(),
                    range: p.span().byte_range().start..call.span().byte_range().end,
                    keep: Some((r.expr.span().byte_range(), parens)),
                });
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_lines_are_from_new_side() {
        assert_eq!(hunk("@@ -12 +25 @@ fn f()"), Some(25..26));
        assert_eq!(hunk("@@ -1,0 +3,4 @@"), Some(3..7));
        assert_eq!(hunk("@@ -6,8 +12,0 @@"), Some(12..12));
        assert!(hunk("+@@ -12 +25 @@").is_none());
        assert!(changed(Path::new("."), "--help").is_err());
    }

    #[test]
    fn signature_candidates_respect_trait_and_visibility_boundaries() {
        let src = r#"
            fn tied<'a>(s:&'a str, _ignore:&'a str)->&'a str{s}
            pub fn visible(t:&mut String){}
            fn spelling<'a>(s:&'a str){}
            fn hidden<T:'static + Send>(t:T){}
            fn constrained<T>(t:T) where T:'static {}
            fn task(t:impl Fn() + 'static){}
            impl Trait for Foo { fn modify(&mut self){} }
            impl Foo { pub(crate) fn read(&mut self){} }
            extern "C" fn linked(t:&mut u32){}
        "#;
        let mut scan = Scan::default();
        scan.visit_file(&syntax::parse(src).unwrap());
        let edits = scan
            .sites
            .iter()
            .map(|s| &src[s.range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(
            edits,
            [
                "'a",
                "'a",
                "'static +",
                "where T:'static",
                "+ 'static",
                "mut"
            ]
        );
        assert!(scan.sites.iter().all(|s| s.category == "private"));
    }

    #[test]
    fn cfg_calls_require_own_probes_but_cfg_parameters_are_skipped() {
        let src = r#"
            fn f(#[cfg(any())] arg:&mut String){}
            fn g(#[cfg_attr(all(),cfg(any()))] callback:impl Fn() + 'static){}
            fn h(x:String, y:String) {
                let _ = [#[cfg(any())] x.clone(), y.clone()];
                let _ = match x {
                    #[cfg(any())] _ => Clone::clone(&x),
                    _ => x,
                };
            }"#;
        let mut scan = Scan::default();
        scan.visit_file(&syntax::parse(src).unwrap());
        assert_eq!(scan.sites.len(), 3);
        assert!(scan.sites.iter().all(|s| s.category == "copy"));
    }

    #[test]
    fn copy_candidates_preserve_inner_expression_and_ignore_arguments() {
        let src =
            "fn f(){let s = Arc::clone(&κ,); let t = foo.to_owned(); let u = map.clone(arg);}";
        let mut scan = Scan::default();
        scan.visit_file(&syntax::parse(src).unwrap());
        assert_eq!(scan.sites.len(), 2);
        let explicit = &scan.sites[0];
        let (inner, parens) = explicit.keep.as_ref().unwrap();
        assert!(!parens);
        assert_eq!(&src[inner.clone()], "κ");
        assert_eq!(&src[explicit.range.clone()], "Arc::clone(&κ,)");
        assert_eq!(&src[scan.sites[1].range.clone()], ".to_owned()");
    }
}
