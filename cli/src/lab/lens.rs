//! The callee is resolved by rustc. An arity error points at the declaration,
//! and a mismatch on the function item makes elided lifetimes explicit.
use super::*;
use proc_macro2::Span;
use syn::{spanned::Spanned, visit::Visit, Expr, FnArg, Signature, Type};

fn at(span: Span, line: usize, col: usize) -> bool {
    let (a, b) = (span.start(), span.end());
    (a.line, a.column + 1) <= (line, col) && (line, col) < (b.line, b.column + 1)
}

struct Call<'a> {
    expr: &'a Expr,
    callee: String,
    arg: usize,
    arity: String,
    method: bool,
    local: Option<&'a syn::Local>,
}

struct Finder<'a> {
    src: &'a str,
    line: usize,
    col: usize,
    local: Option<&'a syn::Local>,
    input_error: bool,
    call: Option<Call<'a>>,
}

impl<'a> Visit<'a> for Finder<'a> {
    fn visit_block(&mut self, block: &'a syn::Block) {
        if at(block.brace_token.span.join(), self.line, self.col) {
            syn::visit::visit_block(self, block);
        }
    }
    fn visit_local(&mut self, local: &'a syn::Local) {
        let prior = self.local.replace(local);
        syn::visit::visit_local(self, local);
        self.local = prior;
    }
    fn visit_expr(&mut self, expr: &'a Expr) {
        if !at(expr.span(), self.line, self.col) {
            return;
        }
        let found = match expr {
            Expr::Call(c) if matches!(c.func.as_ref(), Expr::Path(_)) => {
                let name = &self.src[c.func.span().byte_range()];
                c.args
                    .iter()
                    .position(|a| at(a.span(), self.line, self.col))
                    // E0521 can cover the entire single-argument call.
                    .or_else(|| (self.input_error && c.args.len() == 1).then_some(0))
                    .map(|arg| Call {
                        expr,
                        callee: name.to_owned(),
                        arg,
                        arity: format!("{name}()"),
                        method: false,
                        local: self.local,
                    })
            }
            Expr::MethodCall(m) => {
                let start = m.receiver.span().byte_range().start;
                let end = m.turbofish.as_ref().map_or_else(
                    || m.method.span().byte_range().end,
                    |t| t.span().byte_range().end,
                );
                let args = if m.args.is_empty() { "()" } else { "" };
                std::iter::once(m.receiver.as_ref())
                    .chain(&m.args)
                    .position(|a| at(a.span(), self.line, self.col))
                    .map(|arg| Call {
                        expr,
                        callee: m.method.to_string(),
                        arg,
                        arity: format!("{}({args})", &self.src[start..end]),
                        method: true,
                        local: self.local,
                    })
            }
            _ => None,
        };
        // Prefer the outer call contributing the whole result. An inner
        // conversion often just prepares an argument for that call.
        if found.is_some() {
            self.call = found;
            // For an error at the receiver rather than the result, inspect
            // the actual method on the binding, e.g. cursor.next().len().
            if let Expr::MethodCall(m) = expr {
                if self.input_error && matches!(m.receiver.as_ref(), Expr::MethodCall(_)) {
                    self.visit_expr(&m.receiver);
                }
            }
        } else {
            syn::visit::visit_expr(self, expr)
        }
    }
}

struct Lifetimes(Vec<String>);
impl<'a> Visit<'a> for Lifetimes {
    fn visit_lifetime(&mut self, lt: &'a syn::Lifetime) {
        self.0.push(lt.ident.to_string())
    }
    fn visit_type_reference(&mut self, t: &'a syn::TypeReference) {
        if t.lifetime.is_none() {
            self.0.push("_".into());
        }
        syn::visit::visit_type_reference(self, t);
    }
    fn visit_type_bare_fn(&mut self, _: &'a syn::TypeBareFn) {}
}
fn lifetimes(ty: &Type) -> Vec<String> {
    let mut l = Lifetimes(vec![]);
    l.visit_type(ty);
    l.0
}
// Rust Reference, Lifetime elision, function item rules. Do not equate
// distinct elided inputs. A receiver has precedence on an elided output.
fn relevant<'a>(
    inputs: impl Iterator<Item = &'a Type>,
    output: &syn::ReturnType,
    receiver: bool,
) -> Vec<usize> {
    let syn::ReturnType::Type(_, ty) = output else {
        return vec![];
    };
    let names = lifetimes(ty);
    let params = inputs.map(lifetimes).collect::<Vec<_>>();
    let n = params.iter().flatten().filter(|s| *s == "_").count()
        + params
            .iter()
            .flatten()
            .filter(|s| *s != "_")
            .collect::<BTreeSet<_>>()
            .len();
    params
        .iter()
        .enumerate()
        .filter_map(|(i, param)| {
            let explicit = param
                .iter()
                .any(|name| name != "_" && name != "static" && names.contains(name));
            let inferred = names.iter().any(|s| s == "_")
                && !param.is_empty()
                && (n == 1 || (receiver && i == 0));
            (explicit || inferred).then_some(i)
        })
        .collect()
}
fn sig_relation(sig: &Signature) -> Vec<usize> {
    relevant(
        sig.inputs.iter().map(|arg| match arg {
            FnArg::Receiver(r) => r.ty.as_ref(),
            FnArg::Typed(p) => p.ty.as_ref(),
        }),
        &sig.output,
        sig.receiver().is_some_and(|r| r.reference.is_some()),
    )
}

struct Definition<'a> {
    line: usize,
    col: usize,
    sig: Option<&'a Signature>,
    impl_ty: Option<&'a Type>,
    body: Option<&'a syn::Block>,
    receiver: Option<&'a Type>,
}
impl<'a> Visit<'a> for Definition<'a> {
    fn visit_item_impl(&mut self, i: &'a syn::ItemImpl) {
        let previous = self.impl_ty.replace(&i.self_ty);
        syn::visit::visit_item_impl(self, i);
        self.impl_ty = previous;
    }
    fn visit_impl_item_fn(&mut self, i: &'a syn::ImplItemFn) {
        if at(i.sig.ident.span(), self.line, self.col) {
            self.body = Some(&i.block);
        }
        syn::visit::visit_impl_item_fn(self, i);
    }
    fn visit_signature(&mut self, s: &'a Signature) {
        if at(s.ident.span(), self.line, self.col) {
            self.sig = Some(s);
            self.receiver = self.impl_ty;
        }
    }
}

pub(super) type Probes = BTreeMap<(String, usize, usize), Evidence>;

#[derive(Default, Clone)]
pub(super) struct Evidence {
    ty: Option<String>,
    def: Option<(String, usize, usize)>,
    compiler: bool,
}

/// Resolve only plain top-level functions or an inherent method on a
/// directly typed receiver. Aliases, trait methods, shadowing, cfg and
/// nested scopes fall back to the compiler. This is signature evidence,
/// never a substitute for checking the proposed patch.
fn direct(file: &str, ast: &syn::File, call: &Call<'_>) -> Option<Evidence> {
    let pos = call.expr.span().byte_range().start;
    let caller = ast.items.iter().find_map(|i| match i {
        syn::Item::Fn(f) if f.block.span().byte_range().contains(&pos) => Some(f),
        _ => None,
    })?;
    #[derive(Default)]
    struct Shadows(BTreeSet<String>);
    impl<'a> Visit<'a> for Shadows {
        fn visit_pat_ident(&mut self, p: &'a syn::PatIdent) {
            self.0.insert(p.ident.to_string());
        }
        fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
            self.0.insert(f.sig.ident.to_string());
        }
        fn visit_item_use(&mut self, _: &'a syn::ItemUse) {
            self.0.insert("*".into());
        }
    }
    let mut shadows = Shadows::default();
    shadows.visit_block(&caller.block);
    if shadows.0.contains("*") {
        return None;
    }
    let mut matches = vec![];
    if let Expr::MethodCall(m) = call.expr {
        let Expr::Path(recv) = m.receiver.as_ref() else {
            return None;
        };
        let recv = recv.path.get_ident()?;
        if shadows.0.contains(&recv.to_string()) {
            return None;
        }
        let mut ty = caller.sig.inputs.iter().find_map(|p| match p {
            FnArg::Typed(a) if matches!(a.pat.as_ref(),syn::Pat::Ident(id) if id.ident==*recv) => {
                Some(a.ty.as_ref())
            }
            _ => None,
        })?;
        while let Type::Reference(r) = ty {
            ty = &r.elem;
        }
        let Type::Path(path) = ty else {
            return None;
        };
        let ident = path.path.segments.last()?.ident.clone();
        if path.path.segments.len() != 1
            || !ast
                .items
                .iter()
                .any(|i| matches!(i,syn::Item::Struct(s) if s.ident==ident))
        {
            return None;
        }
        for item in &ast.items {
            let syn::Item::Impl(i) = item else {
                continue;
            };
            if !matches!(i.self_ty.as_ref(),Type::Path(p) if p.path.segments.len()==1 && p.path.segments[0].ident==ident)
            {
                continue;
            }
            for entry in &i.items {
                if let syn::ImplItem::Fn(f) = entry {
                    if f.sig.ident == m.method {
                        if !i.attrs.is_empty() || i.trait_.is_some() || !f.attrs.is_empty() {
                            return None;
                        }
                        matches.push(&f.sig);
                    }
                }
            }
        }
    } else if let Expr::Call(c) = call.expr {
        let Expr::Path(p) = c.func.as_ref() else {
            return None;
        };
        if p.path.segments.len() != 1 || p.qself.is_some() {
            return None;
        }
        let ident = &p.path.segments[0].ident;
        shadows.visit_signature(&caller.sig);
        if shadows.0.contains(&ident.to_string()) {
            return None;
        }
        for item in &ast.items {
            if let syn::Item::Fn(f) = item {
                if f.sig.ident == *ident {
                    if !f.attrs.is_empty() {
                        return None;
                    }
                    matches.push(&f.sig);
                }
            }
        }
    }
    let [sig] = matches.as_slice() else {
        return None;
    };
    let start = sig.ident.span().start();
    Some(Evidence {
        def: Some((file.to_owned(), start.line, start.column + 1)),
        ..Default::default()
    })
}

fn injection(file: &str, src: &Source, call: &Call<'_>) -> Option<Edit> {
    let range = call.expr.span().byte_range();
    let item = if call.method {
        String::new()
    } else {
        format!("let _: () = {}; ", call.callee)
    };
    let injected = format!("{{ {item}{}; {} }}", call.arity, &src[range.clone()]);
    edit(file, src, range, &injected)
}

fn key(e: &Edit) -> (String, usize, usize) {
    (e.file.clone(), e.range.start, e.range.end)
}

/// Probe non-overlapping call sites together. Evidence must originate inside
/// the injected bytes, and definition offsets must be translated back before
/// consulting the unmodified AST.
fn check_probes(ctx: &mut Lab<'_>, edits: Vec<Edit>) -> Result<()> {
    let c = Candidate {
        kind: Kind::Compiler,
        edits,
        origin: String::new(),
        family: 0,
        title: String::new(),
    };
    let run = ctx.probe(&c, "Identify callee and result lifetime")?;
    let errors = run.diagnostics().collect::<Vec<_>>();
    for e in &c.edits {
        let mut evidence = Evidence {
            compiler: true,
            ..Default::default()
        };
        let start = proof::translated(&e.file, e.range.start, &c);
        let end = start + e.replacement.len() - e.range.len();
        let mut seen = false;
        for error in &errors {
            if !list(&error["spans"]).iter().any(|s| {
                s["is_primary"] == true
                    && Path::new(name(&s["file_name"])).ends_with(&e.file)
                    && s["byte_start"]
                        .as_u64()
                        .is_some_and(|at| (start..end).contains(&(at as usize)))
            }) {
                continue;
            }
            seen = true;
            for note in list(&error["children"]) {
                let text = name(&note["message"]);
                if let Some((_, f)) = text.split_once("found fn item `") {
                    evidence.ty = f
                        .split_once('`')
                        .map(|(s, _)| s.split_once(" {").map_or(s, |(head, _)| head).to_string());
                }
                if !text.ends_with("defined here") {
                    continue;
                }
                let Some(location) = list(&note["spans"])
                    .iter()
                    .find(|s| s["is_primary"] == true)
                else {
                    continue;
                };
                let path = Path::new(name(&location["file_name"]));
                let rel = path.strip_prefix(ctx.scratch).unwrap_or(path);
                let file = workspace::report_path(&rel.to_string_lossy());
                let Some(offset) = location["byte_start"].as_u64().map(|n| n as usize) else {
                    continue;
                };
                let mut shift = 0;
                let mut inside = false;
                for change in c.edits.iter().filter(|x| x.file == file) {
                    let pos = proof::translated(&file, change.range.start, &c);
                    if (pos..pos + change.replacement.len()).contains(&offset) {
                        inside = true;
                    }
                    if pos + change.replacement.len() <= offset {
                        shift += change.replacement.len() - change.range.len();
                    }
                }
                if inside {
                    continue;
                }
                let (line, col) = if let Some(source) = ctx.original(&file) {
                    let Some(before) = source.get(..offset.saturating_sub(shift)) else {
                        continue;
                    };
                    (
                        before.matches('\n').count() + 1,
                        before
                            .rsplit('\n')
                            .next()
                            .unwrap_or("")
                            .trim_start_matches('\u{feff}')
                            .chars()
                            .count()
                            + 1,
                    )
                } else {
                    (
                        location["line_start"].as_u64().unwrap_or(1) as usize,
                        location["column_start"].as_u64().unwrap_or(1) as usize,
                    )
                };
                evidence.def = Some((file, line, col));
            }
        }
        // A failing crate can suppress probes in a consumer. Ask again for
        // just that site if the caller ends up needing it.
        if seen || c.edits.len() == 1 {
            ctx.probes.insert(key(e), evidence);
        }
    }
    Ok(())
}

pub(super) fn preload(ctx: &mut Lab<'_>, cases: &[Value]) -> Result<()> {
    let mut pending = BTreeMap::new();
    for case in cases {
        ctx.opt.run.checkpoint()?;
        if !matches!(name(&case["kind"]), "borrow" | "lifetime") {
            continue;
        }
        for role in ["origin", "conflict"] {
            if role == "conflict"
                && !matches!(name(&case["code"]), "E0502" | "E0499" | "E0597" | "E0521")
            {
                continue;
            }
            let Some(pin) = list(&case["pins"]).iter().find(|p| p["role"] == role) else {
                continue;
            };
            let file = name(&pin["file"]);
            let Some(src) = ctx.original(file) else {
                continue;
            };
            let Some(ast) = ctx.trees.get(&src) else {
                continue;
            };
            let mut finder = Finder {
                src: &src,
                line: pin["line"].as_u64().unwrap_or(1) as usize,
                col: pin["col"].as_u64().unwrap_or(1) as usize,
                local: None,
                input_error: role == "conflict" && matches!(name(&case["code"]), "E0597" | "E0521"),
                call: None,
            };
            finder.visit_file(&ast);
            let Some(call) = finder.call else {
                continue;
            };
            let Some(e) = injection(file, &src, &call) else {
                continue;
            };
            if let Some(hit) = direct(file, &ast, &call) {
                ctx.probes.insert(key(&e), hit);
            } else {
                pending.insert(key(&e), e);
            }
        }
    }
    let mut batch: Vec<Edit> = vec![];
    for e in pending.into_values() {
        if batch.len() >= 24
            || batch
                .last()
                .is_some_and(|b| b.file == e.file && b.range.end > e.range.start)
        {
            check_probes(ctx, std::mem::take(&mut batch))?;
        }
        batch.push(e);
    }
    if !batch.is_empty() {
        check_probes(ctx, batch)?;
    }
    Ok(())
}
fn probe(ctx: &mut Lab<'_>, file: &str, src: &Source, call: &Call<'_>) -> Result<Evidence> {
    let e = injection(file, src, call).ok_or("Unknown call range")?;
    let key = key(&e);
    if !ctx.probes.contains_key(&key) {
        check_probes(ctx, vec![e])?;
    }
    Ok(ctx.probes.get(&key).cloned().unwrap_or_default())
}

// A written outlives bound can constrain a result even when the argument
// and result use different names. The function-item type in a diagnostic
// can erase this where clause. Test removal of just the direct bound. Never
// infer the contents of the returned reference from a declaration.
fn outlives(file: &str, src: &Source, sig: &Signature, arg: usize) -> Option<Candidate> {
    let target = match sig.inputs.iter().nth(arg)? {
        FnArg::Typed(p) => p.ty.as_ref(),
        FnArg::Receiver(r) => r.ty.as_ref(),
    };
    let (Type::Reference(r), syn::ReturnType::Type(_, ty)) = (target, &sig.output) else {
        return None;
    };
    let Type::Reference(result) = ty.as_ref() else {
        return None;
    };
    let (from, to) = (r.lifetime.as_ref()?, result.lifetime.as_ref()?);
    if from.ident == to.ident
        || [from, to]
            .iter()
            .any(|lt| lt.ident == "_" || lt.ident == "static")
    {
        return None;
    }
    let linked = |bounds: &syn::punctuated::Punctuated<syn::Lifetime, syn::Token![+]>| {
        bounds.len() == 1 && bounds.first().is_some_and(|lt| lt.ident == to.ident)
    };
    let generics = &sig.generics;
    let mut range = if let Some(param) = generics
        .lifetimes()
        .find(|l| l.lifetime.ident == from.ident && linked(&l.bounds))
    {
        param.colon_token?.span.byte_range().start..param.span().byte_range().end
    } else {
        let clause = generics.where_clause.as_ref()?;
        let parts = &clause.predicates;
        let i = parts.iter().position(|p| {
            matches!(p, syn::WherePredicate::Lifetime(l)
                    if l.lifetime.ident == from.ident && linked(&l.bounds))
        })?;
        if parts.len() == 1 {
            clause.span().byte_range()
        } else if let Some(next) = parts.iter().nth(i + 1) {
            parts[i].span().byte_range().start..next.span().byte_range().start
        } else {
            parts[i - 1].span().byte_range().end..parts[i].span().byte_range().end
        }
    };
    let previous = src.get(..range.start)?;
    if src.get(range.clone())?.contains('/') || previous.trim_end().ends_with('/') {
        return None;
    }
    if previous.ends_with(' ') && src.get(range.end..)?.starts_with([' ', '\n', '\r']) {
        range.start -= 1;
    }
    Some(Candidate::one(
        Kind::Signature,
        "Loosen the signature",
        edit(file, src, range, "")?,
    ))
}

fn tie(file: &str, src: &Source, sig: &Signature, arg: usize) -> Option<Candidate> {
    let target = sig.inputs.iter().nth(arg)?;
    let ty = match target {
        FnArg::Typed(p) => p.ty.as_ref(),
        FnArg::Receiver(r) => r.ty.as_ref(),
    };
    let Type::Reference(r) = ty else { return None };
    let lt = r.lifetime.as_ref()?;
    if lt.ident == "_" {
        return None;
    }
    let mut range = lt.span().byte_range();
    while src.as_bytes().get(range.end) == Some(&b' ') {
        range.end += 1;
    }
    Some(Candidate::one(
        Kind::Signature,
        "Loosen the signature",
        edit(file, src, range, "")?,
    ))
}

fn reorder(
    file: &str,
    src: &Source,
    ast: &syn::File,
    call: &Call<'_>,
    conflict: &Value,
) -> Option<Candidate> {
    let loc = call.local?;
    if conflict["file"] != file {
        return None;
    }
    let site = conflict["byte_start"].as_u64()? as usize;
    let local = loc.span().byte_range();
    struct Sibling {
        at: usize,
        local: usize,
        next: Option<Range<usize>>,
    }
    impl<'a> Visit<'a> for Sibling {
        fn visit_block(&mut self, block: &'a syn::Block) {
            for w in block.stmts.windows(2) {
                if matches!(&w[0],syn::Stmt::Local(l) if l.span().byte_range().start==self.local)
                    && matches!(&w[1], syn::Stmt::Expr(_, Some(_)))
                    && w[1].span().byte_range().contains(&self.at)
                {
                    self.next = Some(w[1].span().byte_range());
                    return;
                }
            }
            syn::visit::visit_block(self, block);
        }
    }
    let mut sibling = Sibling {
        local: local.start,
        at: site,
        next: None,
    };
    sibling.visit_file(ast);
    let next = sibling.next?;
    let gap = &src[local.end..next.start];
    if !gap.trim().is_empty()
        || src[next.end..]
            .trim_start_matches([' ', '\t'])
            .starts_with('/')
    {
        return None;
    }
    // Each of these statements already has a compiler span. Keep the edits
    // separate so activity can be checked independently and preserve the gap.
    let mut c = Candidate::one(
        Kind::EffectOrder,
        "Move the operation first",
        edit(file, src, local.clone(), &src[next.clone()])?,
    );
    c.edits.push(edit(file, src, next, &src[local])?);
    Some(c)
}

fn inspect_origin(ctx: &mut Lab<'_>, case: &mut Value, options: &mut Vec<Candidate>) -> Result<()> {
    let Some(origin) = list(&case["pins"]).iter().find(|p| p["role"] == "origin") else {
        return Ok(());
    };
    let (Some(file), Some(line), Some(col)) = (
        origin["file"].as_str(),
        origin["line"].as_u64(),
        origin["col"].as_u64(),
    ) else {
        return Ok(());
    };
    let Some(src) = ctx.original(file) else {
        return Ok(());
    };
    let Some(ast) = ctx.trees.get(&src) else {
        return Ok(());
    };
    let mut finder = Finder {
        src: &src,
        line: line as usize,
        col: col as usize,
        local: None,
        input_error: false,
        call: None,
    };
    finder.visit_file(&ast);
    let Some(call) = finder.call else {
        return Ok(());
    };
    let data = probe(ctx, file, &src, &call)?;
    let mut names = vec![];
    let mut spell = String::new();
    let mut signature_pin = None;
    let mut candidate = None;
    let mut ties = vec![];
    let mut bound = false;
    if let Some((path, line, col)) = &data.def {
        if let Some(def_src) = ctx.original(path) {
            if let Some(parsed) = ctx.trees.get(&def_src) {
                let mut def = Definition {
                    line: *line,
                    col: *col,
                    sig: None,
                    receiver: None,
                    impl_ty: None,
                    body: None,
                };
                def.visit_file(&parsed);
                if let Some(sig) = def.sig {
                    spell = def_src[sig.span().byte_range()].into();
                    names = sig
                        .inputs
                        .iter()
                        .map(|arg| match arg {
                            FnArg::Typed(p) => def_src[p.pat.span().byte_range()].to_owned(),
                            FnArg::Receiver(_) => "self".into(),
                        })
                        .collect();
                    ties = sig_relation(sig);
                    signature_pin = Some(excerpt(
                        path,
                        &def_src,
                        "signature",
                        "Why the borrow lasts",
                        *line,
                        *col,
                        *col + sig.ident.to_string().chars().count(),
                    ));
                    if ties.contains(&call.arg) {
                        candidate = tie(path, &def_src, sig, call.arg);
                    } else if let Some(c) = outlives(path, &def_src, sig, call.arg) {
                        candidate = Some(c);
                        bound = true;
                        ties.push(call.arg);
                        ties.sort_unstable();
                    }
                    if ties.contains(&call.arg) {
                        if let Some(c) = &mut candidate {
                            c.edits[0].confirmed = data.compiler && !spell.contains("#[");
                        }
                        if let Some(e) = candidate.as_ref().and_then(|c| c.edits.first()) {
                            let start = e.range.start;
                            let prefix = &def_src[..start];
                            let row = prefix.matches('\n').count() + 1;
                            let column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
                            signature_pin = Some(excerpt(
                                path,
                                &def_src,
                                "signature",
                                "Why the borrow lasts",
                                row,
                                column,
                                column + e.before().trim().chars().count(),
                            ));
                        }
                    }
                }
            }
        }
    }
    if let Some(ty) = data
        .ty
        .as_deref()
        .and_then(|s| syn::parse_str::<syn::TypeBareFn>(s).ok())
    {
        if !bound {
            ties = relevant(ty.inputs.iter().map(|p| &p.ty), &ty.output, call.method);
        }
        if names.is_empty() {
            names = (0..ty.inputs.len())
                .map(|i| {
                    if call.method && i == 0 {
                        "self".into()
                    } else {
                        format!("argument {}", i + 1)
                    }
                })
                .collect();
        }
    }
    if !ties.contains(&call.arg) {
        return Ok(());
    }
    let Some(arg) = names.get(call.arg) else {
        return Ok(());
    };
    let borrowed = ties
        .iter()
        .filter_map(|i| names.get(*i))
        .collect::<Vec<_>>();
    if let Some(conflict) = list(&case["pins"]).iter().find(|p| p["role"] == "conflict") {
        if let Some(c) = reorder(file, &src, &ast, &call, conflict) {
            options.push(c.family(4))
        }
    }
    if let Some(c) = candidate {
        options.push(c)
    }
    if call.local.is_some() {
        let end = call.expr.span().byte_range().end;
        if let Some(e) = edit(file, &src, end..end, ".to_owned()") {
            options.push(Candidate::one(Kind::Owned, "Own the result", e).family(7))
        }
    }
    let defined = data.def.map(|(p, l, c)| format!("{p}:{l}:{c}"));
    case["lens"] = json!({"callee":call.callee,"defined":defined,"type":data.ty,"written":spell,
        "basis":if bound{"declared lifetime bound"}else if data.compiler{"compiler"}else{"local signature"},"result_borrows_from":borrowed,"argument":arg,"experiment":"untried"});
    if let Some(pin) = signature_pin {
        if let Some(pins) = case["pins"].as_array_mut() {
            let index = pins.iter().position(|p| p["role"] == "origin").unwrap() + 1;
            pins.insert(index, pin);
        }
    }
    Ok(())
}

// A second class of over-constrained signatures can cause a failure at
// the call itself. Test a weaker input requirement in a separate candidate.
// This is an experiment, not evidence that the program is equivalent.
fn weaken_input(file: &str, src: &Source, sig: &Signature, arg: usize) -> Option<Candidate> {
    let mut range;
    let title;
    match sig.inputs.iter().nth(arg)? {
        FnArg::Receiver(r) if r.reference.is_some() => {
            range = r.mutability?.span().byte_range();
            title = "Try a shared receiver";
        }
        FnArg::Typed(p) => {
            title = "Try a shorter input lifetime";
            match p.ty.as_ref() {
                Type::Reference(t)
                    if t.lifetime.as_ref().is_some_and(|lt| lt.ident == "static") =>
                {
                    range = t.lifetime.as_ref()?.span().byte_range();
                }
                Type::Path(path) => {
                    let id = path.path.get_ident()?;
                    let param = sig.generics.type_params().find(|p| p.ident == *id)?;
                    let (i,bound)=param.bounds.iter().enumerate().find(|(_,b)|matches!(b,syn::TypeParamBound::Lifetime(lt) if lt.ident=="static"))?;
                    range = bound.span().byte_range();
                    if param.bounds.len() == 1 {
                        range.start = param.colon_token?.span().byte_range().start;
                    } else if i == 0 {
                        range.end = param.bounds.iter().nth(1)?.span().byte_range().start;
                    } else {
                        range.start = param.bounds.iter().nth(i - 1)?.span().byte_range().end;
                    }
                }
                _ => return None,
            }
        }
        _ => return None,
    }
    while src.as_bytes().get(range.end) == Some(&b' ') {
        range.end += 1;
    }
    Some(Candidate::one(
        Kind::Signature,
        title,
        edit(file, src, range, "")?,
    ))
}

// A no-argument method consisting of one field update may reserve the
// whole receiver. Check the actual field operation at the call site.
// This is a separate API trade-off and may fail Rust's privacy check.
fn expand_update(
    file: &str,
    src: &Source,
    call: &Call<'_>,
    def_src: &str,
    body: &syn::Block,
) -> Option<Candidate> {
    let Expr::MethodCall(m) = call.expr else {
        return None;
    };
    if !m.args.is_empty() || !matches!(m.receiver.as_ref(), Expr::Path(_)) {
        return None;
    }
    let [syn::Stmt::Expr(expr, Some(_))] = body.stmts.as_slice() else {
        return None;
    };
    let (left, right) = match expr {
        Expr::Assign(e) => (e.left.as_ref(), e.right.as_ref()),
        Expr::Binary(e) if matches!(e.op, syn::BinOp::AddAssign(_) | syn::BinOp::SubAssign(_)) => {
            (e.left.as_ref(), e.right.as_ref())
        }
        _ => return None,
    };
    let Expr::Field(field) = left else {
        return None;
    };
    if !matches!(field.base.as_ref(),Expr::Path(p) if p.path.is_ident("self"))
        || !matches!(right, Expr::Lit(_))
    {
        return None;
    }
    let receiver = &src[m.receiver.span().byte_range()];
    let suffix = &def_src[field.base.span().byte_range().end..expr.span().byte_range().end];
    Some(Candidate::one(
        Kind::Field,
        "Update only the field",
        edit(
            file,
            src,
            call.expr.span().byte_range(),
            &format!("{receiver}{suffix}"),
        )?,
    ))
}

pub(super) fn inspect(
    ctx: &mut Lab<'_>,
    case: &mut Value,
    options: &mut Vec<Candidate>,
) -> Result<()> {
    if !matches!(case["kind"].as_str(), Some("borrow" | "lifetime")) {
        return Ok(());
    }
    inspect_origin(ctx, case, options)?;
    if case["lens"].is_object()
        || !matches!(
            case["code"].as_str(),
            Some("E0502" | "E0499" | "E0597" | "E0521")
        )
    {
        return Ok(());
    }
    let Some(p) = list(&case["pins"]).iter().find(|p| p["role"] == "conflict") else {
        return Ok(());
    };
    let (Some(file), Some(line), Some(col)) =
        (p["file"].as_str(), p["line"].as_u64(), p["col"].as_u64())
    else {
        return Ok(());
    };
    let Some(src) = ctx.original(file) else {
        return Ok(());
    };
    let Some(ast) = ctx.trees.get(&src) else {
        return Ok(());
    };
    let mut finder = Finder {
        src: &src,
        line: line as usize,
        col: col as usize,
        local: None,
        input_error: matches!(name(&case["code"]), "E0597" | "E0521"),
        call: None,
    };
    finder.visit_file(&ast);
    let Some(call) = finder.call else {
        return Ok(());
    };
    let data = probe(ctx, file, &src, &call)?;
    let Some((path, line, col)) = data.def else {
        return Ok(());
    };
    let Some(def_src) = ctx.original(&path) else {
        return Ok(());
    };
    let Some(parsed) = ctx.trees.get(&def_src) else {
        return Ok(());
    };
    let mut def = Definition {
        line,
        col,
        sig: None,
        receiver: None,
        impl_ty: None,
        body: None,
    };
    def.visit_file(&parsed);
    if let Some(sig) = def.sig {
        if case["code"] == "E0597" && call.method && call.arg == 0 {
            if let Some(mut c) = tie(&path, &def_src, sig, 0) {
                c.title = "Let the receiver borrow end independently".into();
                c.edits[0].confirmed =
                    data.compiler && !def_src[sig.span().byte_range()].contains("#[");
                options.push(c.family(2));
            }
        }
        if let Some(mut c) = weaken_input(&path, &def_src, sig, call.arg) {
            c.edits[0].confirmed =
                data.compiler && !def_src[sig.span().byte_range()].contains("#[");
            options.push(c);
            if let Some(c) = def
                .body
                .and_then(|body| expand_update(file, &src, &call, &def_src, body))
            {
                options.push(c.family(2));
            }
            if let Some(pins) = case["pins"].as_array_mut() {
                let mut pin = excerpt(
                    &path,
                    &def_src,
                    "context",
                    if call.method && call.arg == 0 {
                        "The method requires `&mut self` here"
                    } else {
                        "The parameter requires `'static` here"
                    },
                    line,
                    col,
                    col + sig.ident.to_string().chars().count(),
                );
                pin["callee"] = json!(true);
                pins.push(pin);
            }
        }
    }
    Ok(())
}
