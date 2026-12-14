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
    call: Option<Call<'a>>,
}

impl<'a> Visit<'a> for Finder<'a> {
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
                let end = m.method.span().byte_range().end;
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

#[derive(Default)]
struct Evidence {
    ty: Option<String>,
    def: Option<(String, usize, usize)>,
}

fn probe(
    ctx: &mut Lab<'_>,
    file: &str,
    src: &Source,
    call: &Call<'_>,
    name: Option<&str>,
    pkg: Option<&str>,
) -> Result<Evidence> {
    let range = call.expr.span().byte_range();
    let item = name
        .map(|n| format!("let _: () = {n}; "))
        .unwrap_or_default();
    let injected = format!("{{ {item}{}; {} }}", call.arity, &src[range.clone()]);
    let start = range.start;
    let end = start + injected.len() - range.len();
    let patch = edit(file, src, range, &injected).ok_or("Unknown call range")?;
    let command = ctx.trial(
        &Candidate::one(Kind::Compiler, "Signature probe", patch),
        pkg.into_iter().collect(),
        "Identify callee and result lifetime",
    )?;
    let mut evidence = Evidence::default();
    for error in command.diagnostics() {
        let here = list(&error["spans"]).iter().any(|span| {
            span["is_primary"] == true
                && span["file_name"]
                    .as_str()
                    .is_some_and(|name| Path::new(name).ends_with(file))
                && span["byte_start"]
                    .as_u64()
                    .is_some_and(|b| (start..end).contains(&(b as usize)))
        });
        if !here {
            continue;
        }
        for note in list(&error["children"]) {
            let text = note["message"].as_str().unwrap_or("");
            if let Some((_, f)) = text.split_once("found fn item `") {
                evidence.ty = f
                    .split_once("`")
                    .map(|(s, _)| s.split_once(" {").map_or(s, |(head, _)| head).to_string());
            }
            if text.ends_with("defined here") {
                if let Some(location) = list(&note["spans"])
                    .iter()
                    .find(|s| s["is_primary"] == true)
                {
                    if let (Some(path), Some(line), Some(col)) = (
                        location["file_name"].as_str(),
                        location["line_start"].as_u64(),
                        location["column_start"].as_u64(),
                    ) {
                        let name = Path::new(path)
                            .strip_prefix(ctx.scratch)
                            .unwrap_or(Path::new(path))
                            .to_string_lossy()
                            .to_string();
                        // Macro expansions and off-workspace definitions stay read-only.
                        if name != file
                            || location["byte_start"]
                                .as_u64()
                                .is_some_and(|b| (b as usize) < start || b as usize >= end)
                        {
                            evidence.def = Some((name, line as usize, col as usize));
                        }
                    }
                }
            }
        }
    }
    Ok(evidence)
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

fn reorder(file: &str, src: &Source, call: &Call<'_>, conflict: &Value) -> Option<Candidate> {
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
    sibling.visit_file(&syntax::parse(src).ok()?);
    let next = sibling.next?;
    let gap = &src[local.end..next.start];
    if !gap.trim().is_empty()
        || src[next.end..]
            .trim_start_matches([' ', '\t'])
            .starts_with('/')
    {
        return None;
    }
    let end = next.end;
    let code = format!("{}{gap}{}", &src[next], &src[local.clone()]);
    Some(Candidate::one(
        Kind::EffectOrder,
        "Move the operation first",
        edit(file, src, local.start..end, &code)?,
    ))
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
    let Ok(ast) = syntax::parse(&src) else {
        return Ok(());
    };
    let mut finder = Finder {
        src: &src,
        line: line as usize,
        col: col as usize,
        local: None,
        call: None,
    };
    finder.visit_file(&ast);
    let Some(call) = finder.call else {
        return Ok(());
    };
    let pkg = case["package"].as_str();
    let mut data = probe(
        ctx,
        file,
        &src,
        &call,
        (!call.method).then_some(call.callee.as_str()),
        pkg,
    )?;
    let mut names = vec![];
    let mut spell = String::new();
    let mut signature_pin = None;
    let mut candidate = None;
    let mut ties = vec![];
    if let Some((path, line, col)) = &data.def {
        if let Some(def_src) = ctx.original(path) {
            if let Ok(parsed) = syntax::parse(&def_src) {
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
                    if let Some(ty) = def.receiver {
                        let method = format!("{}::{}", &def_src[ty.span().byte_range()], sig.ident);
                        data.ty = probe(ctx, file, &src, &call, Some(&method), pkg)?.ty;
                    }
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
        ties = relevant(ty.inputs.iter().map(|p| &p.ty), &ty.output, call.method);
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
        if let Some(c) = reorder(file, &src, &call, conflict) {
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
        "result_borrows_from":borrowed,"argument":arg,"experiment":"untried"});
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
    let Ok(ast) = syntax::parse(&src) else {
        return Ok(());
    };
    let mut finder = Finder {
        src: &src,
        line: line as usize,
        col: col as usize,
        local: None,
        call: None,
    };
    finder.visit_file(&ast);
    let Some(call) = finder.call else {
        return Ok(());
    };
    let data = probe(ctx, file, &src, &call, None, case["package"].as_str())?;
    let Some((path, line, col)) = data.def else {
        return Ok(());
    };
    let Some(def_src) = ctx.original(&path) else {
        return Ok(());
    };
    let Ok(parsed) = syntax::parse(&def_src) else {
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
        if let Some(c) = weaken_input(&path, &def_src, sig, call.arg) {
            options.push(c);
            if let Some(c) = def
                .body
                .and_then(|body| expand_update(file, &src, &call, &def_src, body))
            {
                options.push(c.family(2));
            }
            if let Some(pins) = case["pins"].as_array_mut() {
                pins.push(excerpt(
                    &path,
                    &def_src,
                    "context",
                    "Input requirement",
                    line,
                    col,
                    col + sig.ident.to_string().chars().count(),
                ));
            }
        }
    }
    Ok(())
}
