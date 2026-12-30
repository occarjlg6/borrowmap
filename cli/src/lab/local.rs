//! Syntax-guided alternatives at rustc's reported locations. Never infer that
//! an edit works from a method name, a type's spelling or an error label.
//! The caller checks the resulting program and classifies the actual diff.
mod measure;

use super::{edit, list, syntax, Candidate, Kind, Lab, Source};
use serde_json::Value;
use std::ops::Range;
use syn::{spanned::Spanned, visit::Visit, Block, Expr, FnArg, ImplItem, ItemImpl, Pat, Stmt};

struct Mark<'a> {
    site: Range<usize>,
    role: &'a str,
    label: &'a str,
}

fn marks<'a>(case: &'a Value, file: &str, src: &str) -> Vec<Mark<'a>> {
    list(&case["pins"])
        .iter()
        .filter_map(|p| {
            if p["file"] != file {
                return None;
            }
            let site = usize::try_from(p["byte_start"].as_u64()?).ok()?
                ..usize::try_from(p["byte_end"].as_u64()?).ok()?;
            src.get(site.clone())?;
            let role = p["role"].as_str()?;
            (!matches!(role, "suggestion" | "signature")).then(|| Mark {
                site,
                role,
                label: p["label"].as_str().unwrap_or(""),
            })
        })
        .collect()
}

// Keep only syntax touching a diagnostic. In particular, never search the
// rest of a file for an unrelated use of a variable with the same spelling.
struct Nearby<'a, 'p> {
    marks: &'p [Mark<'p>],
    exprs: Vec<&'a Expr>,
    bindings: Vec<&'a syn::PatIdent>,
    blocks: Vec<&'a Block>,
    owner: Option<&'a ItemImpl>,
}
impl Nearby<'_, '_> {
    fn touches(&self, range: Range<usize>) -> bool {
        self.marks.iter().any(|m| range.contains(&m.site.start))
    }
    fn block(&self, a: usize, b: usize) -> Option<(&[Stmt], usize, usize)> {
        self.blocks.iter().rev().find_map(|block| {
            let at = |pos| {
                block
                    .stmts
                    .iter()
                    .position(|s| s.span().byte_range().contains(&pos))
            };
            let (i, j) = (at(a)?, at(b)?);
            (i < j).then_some((block.stmts.as_slice(), i, j))
        })
    }
}
impl<'a> Visit<'a> for Nearby<'a, '_> {
    fn visit_item_impl(&mut self, imp: &'a ItemImpl) {
        let span = imp.span().byte_range();
        if self
            .marks
            .iter()
            .any(|m| m.role == "conflict" && span.contains(&m.site.start))
        {
            self.owner = Some(imp);
        }
        syn::visit::visit_item_impl(self, imp);
    }
    fn visit_block(&mut self, block: &'a Block) {
        if self.touches(block.brace_token.span.join().byte_range()) {
            self.blocks.push(block);
            syn::visit::visit_block(self, block);
        }
    }
    fn visit_pat_ident(&mut self, id: &'a syn::PatIdent) {
        if self.touches(id.span().byte_range()) {
            self.bindings.push(id);
        }
        syn::visit::visit_pat_ident(self, id);
    }
    fn visit_expr(&mut self, e: &'a Expr) {
        if self.touches(e.span().byte_range()) {
            self.exprs.push(e);
            syn::visit::visit_expr(self, e);
        }
    }
}

struct Offers<'a> {
    src: &'a Source,
    file: &'a str,
    out: &'a mut Vec<Candidate>,
}
impl Offers<'_> {
    fn propose(&mut self, family: u8, kind: Kind, title: &str, range: Range<usize>, after: &str) {
        if let Some(e) = edit(self.file, self.src, range, after) {
            self.out.push(Candidate::one(kind, title, e).family(family));
        }
    }
    fn local_before(
        &mut self,
        kind: Kind,
        title: &str,
        at: usize,
        range: Range<usize>,
        value: &str,
        name: &str,
    ) {
        if self.src.contains(name) || at >= range.start {
            return;
        }
        let gap = indent(self.src, at);
        let line = format!("let {name} = {value};{gap}");
        if let (Some(a), Some(b)) = (
            edit(self.file, self.src, at..at, &line),
            edit(self.file, self.src, range, name),
        ) {
            let mut c = Candidate::one(kind, title, a).family(5);
            c.edits.push(b);
            self.out.push(c);
        }
    }
}

pub(super) fn indent(src: &str, at: usize) -> String {
    let prefix = &src[..at];
    let padding = prefix.rsplit('\n').next().unwrap_or("");
    if padding.trim().is_empty() {
        let line_break = if src.contains("\r\n") { "\r\n" } else { "\n" };
        format!("{line_break}{padding}")
    } else {
        " ".into()
    }
}

pub(super) fn generate(ctx: &mut Lab, case: &Value, out: &mut Vec<Candidate>) {
    let Some(file) = list(&case["pins"])
        .iter()
        .find(|p| p["role"] == "conflict")
        .and_then(|p| p["file"].as_str())
    else {
        return;
    };
    let Some(src) = ctx.original(file) else {
        return;
    };
    generate_in(&mut ctx.trees, &src, file, case, out);
}

fn generate_in(
    trees: &mut syntax::Trees,
    src: &Source,
    file: &str,
    case: &Value,
    out: &mut Vec<Candidate>,
) {
    let code = case["code"].as_str().unwrap_or_default();
    let moves = matches!(code, "E0382" | "E0505" | "E0507" | "E0508" | "E0509");
    if !moves
        && !matches!(
            code,
            "E0499" | "E0500" | "E0501" | "E0502" | "E0503" | "E0506" | "E0524" | "E0597"
        )
    {
        return;
    }
    let marks = marks(case, file, src);
    let Some(primary) = marks.iter().find(|m| m.role == "conflict") else {
        return;
    };
    let Some(syntax) = trees.get(src) else {
        return;
    };
    let mut near = Nearby {
        marks: &marks,
        exprs: vec![],
        bindings: vec![],
        blocks: vec![],
        owner: None,
    };
    near.visit_file(&syntax);
    let mut offers = Offers { src, file, out };
    if moves {
        moved(
            &near,
            code,
            case["title"].as_str().unwrap_or_default(),
            &mut offers,
        );
    } else {
        fields(&near, primary, &mut offers);
        if matches!(code, "E0499" | "E0502" | "E0503" | "E0506") {
            observed_value(&near, primary.site.start, &mut offers);
            delay(&near, primary.site.start, &mut offers);
        }
        if matches!(code, "E0502" | "E0505" | "E0506" | "E0597") {
            snapshot(&near, primary, &mut offers);
        }
        if matches!(code, "E0503" | "E0502") {
            copy_field(&near, primary, &mut offers);
        }
    }
    if case["lens"].is_null()
        && matches!(
            code,
            "E0499" | "E0502" | "E0503" | "E0505" | "E0506" | "E0382" | "E0597"
        )
    {
        shorten(&near, primary, code, &mut offers);
    }
}

fn place(e: &Expr) -> bool {
    matches!(e, Expr::Path(_) | Expr::Field(_) | Expr::Index(_))
        || matches!(e,Expr::Unary(u) if matches!(u.op,syn::UnOp::Deref(_)))
}

// A returned Self literal needs exactly the original type in each
// corresponding field. When rustc reports a move out of borrowed self,
// trying to put &self.field in its place cannot supply that owned field.
// Keep the broader search for inferred outputs, other structs and nested
// expressions. In particular a generic view may legitimately borrow.
fn same_output_field(near: &Nearby<'_, '_>, expr: &Expr, src: &str) -> bool {
    let (Some(imp), Expr::Field(field)) = (near.owner, expr) else {
        return false;
    };
    if !is_self(&field.base) {
        return false;
    }
    let at = field.span().byte_range();
    let member = &src[field.member.span().byte_range()];
    imp.items.iter().any(|item| {
        let ImplItem::Fn(method) = item else { return false };
        if !method.sig.receiver().is_some_and(|r| r.reference.is_some() && r.colon_token.is_none()) {
            return false;
        }
        let Some(Stmt::Expr(Expr::Struct(init), None)) = method.block.stmts.last() else { return false };
        let same = init.path.is_ident("Self") || matches!(
            &method.sig.output,
            syn::ReturnType::Type(_, ty) if matches!(ty.as_ref(),syn::Type::Path(p) if p.path.is_ident("Self"))
        );
        same && init.fields.iter().any(|f| f.expr.span().byte_range() == at
            && &src[f.member.span().byte_range()] == member)
    })
}

fn moved(near: &Nearby<'_, '_>, code: &str, title: &str, offers: &mut Offers<'_>) {
    // For E0382 the primary span is normally the *next* use. The move
    // itself can be a method token, a place, or a destructuring binding.
    let moved_here = |m: &Mark<'_>| m.label.contains("moved") && !m.label.contains("after move");
    let move_site = |site: &Range<usize>| {
        near.marks.iter().any(|m| {
            &m.site == site && (moved_here(m) || (code != "E0382" && m.role == "conflict"))
        })
    };
    if code == "E0382" {
        if let Some(candidate) = measure::propose(near, title, offers) {
            offers.out.push(candidate);
        }
    }
    let mutable = title.contains("behind a mutable reference");
    let option = near.marks.iter().any(|m| m.label.contains("type `Option<"));
    let convertible = option || near.marks.iter().any(|m| m.label.contains("type `Result<"));

    if code == "E0382"
        && near
            .marks
            .iter()
            .any(|m| m.label.contains("has type `&mut "))
    {
        reborrow_binding(near, offers);
    }

    for id in &near.bindings {
        let range = id.span().byte_range();
        if id.by_ref.is_none()
            && id.subpat.is_none()
            && near.marks.iter().any(|m| m.site == range && moved_here(m))
        {
            let at = id.ident.span().byte_range().start;
            let (site, prefix) = match id.mutability {
                Some(t) => (t.span.byte_range(), if mutable { "ref mut" } else { "ref" }),
                None => (at..at, "ref "),
            };
            offers.propose(1, Kind::Borrow, "Borrow in the pattern", site, prefix);
        }
    }

    // Treat receivers separately. Adding '&' to the front of a chain
    // would borrow its result, while still consuming the receiver.
    let mut receivers = Vec::new();
    for expr in &near.exprs {
        let Expr::MethodCall(call) = expr else {
            continue;
        };
        let method = call.method.span().byte_range();
        let receiver = call.receiver.span().byte_range();
        if !move_site(&receiver)
            && !near
                .marks
                .iter()
                .any(|m| m.site.start == method.start && moved_here(m))
        {
            continue;
        }
        receivers.push(receiver.clone());
        if call.method == "into_iter" && call.args.is_empty() {
            offers.propose(1, Kind::Borrow, "Iterate by reference", method, "iter");
        } else if convertible
            || matches!(
                call.method.to_string().as_str(),
                "unwrap"
                    | "unwrap_or"
                    | "unwrap_or_else"
                    | "expect"
                    | "map"
                    | "and_then"
                    | "filter"
                    | "ok_or"
                    | "ok_or_else"
            )
        {
            projections(receiver.clone(), near, offers);
            if mutable && option {
                offers.propose(
                    5,
                    Kind::Take,
                    "Take the option, leaving None",
                    receiver.end..receiver.end,
                    ".take()",
                );
            }
        }
    }
    for expr in &near.exprs {
        let range = expr.span().byte_range();
        if !place(expr) || !move_site(&range) || receivers.contains(&range) {
            continue;
        }
        let at = range.start;
        let prefix = if code == "E0382"
            && near
                .marks
                .iter()
                .any(|m| m.label.contains("has type `&mut "))
        {
            "&mut *"
        } else {
            "&"
        };
        let title = if prefix == "&mut *" {
            "Reborrow the mutable reference"
        } else {
            "Borrow the value"
        };
        if code != "E0507" || !same_output_field(near, expr, offers.src) {
            offers.propose(1, Kind::Borrow, title, at..at, prefix);
        }
        if code == "E0382" && near.marks.iter().any(|m| m.label.contains("closure")) {
            for s in near.blocks.iter().flat_map(|b| &b.stmts) {
                let Stmt::Local(l) = s else { continue };
                let (Pat::Ident(p), Some(init)) = (&l.pat, &l.init) else {
                    continue;
                };
                if init.expr.span().byte_range() != range || p.subpat.is_some() {
                    continue;
                }
                let Some(e) = edit(offers.file, offers.src, at..at, "&mut ") else {
                    continue;
                };
                let mut c =
                    Candidate::one(Kind::Borrow, "Reborrow the mutable closure", e).family(1);
                if let Some(t) = p.mutability {
                    let start = t.span.byte_range().start;
                    let end = p.ident.span().byte_range().start;
                    if offers.src[t.span.byte_range().end..end].trim().is_empty() {
                        c.edits
                            .extend(edit(offers.file, offers.src, start..end, ""));
                    }
                }
                offers.out.push(c);
                break;
            }
        }
        if matches!(expr, Expr::Field(_)) && code == "E0382" {
            offers.propose(
                7,
                Kind::Clone,
                "Copy only the moved field",
                range.end..range.end,
                ".clone()",
            );
        }
        if convertible && !matches!(expr, Expr::Unary(_)) {
            projections(range.clone(), near, offers);
        }
        if mutable {
            let val = &offers.src[range.clone()];
            if option {
                let base = val.strip_prefix('*').unwrap_or(val);
                offers.propose(
                    5,
                    Kind::Take,
                    "Take the option, leaving None",
                    range.clone(),
                    &format!("{base}.take()"),
                );
            } else {
                let target = match expr {
                    Expr::Unary(u) => offers.src[u.expr.span().byte_range()].to_owned(),
                    _ => format!("&mut {val}"),
                };
                offers.propose(
                    5,
                    Kind::Take,
                    "Take the value, leaving its default",
                    range,
                    &format!("::core::mem::take({target})"),
                );
            }
        }
    }
}

// rustc can mark the first method call on the new binding rather
// than the initializer that moved the original mutable reference.
// Follow only a direct, unshadowed binding in the same block.
fn reborrow_binding(near: &Nearby<'_, '_>, offers: &mut Offers<'_>) {
    let Some(use_site) = near.marks.iter().find(|m| m.role == "conflict") else {
        return;
    };
    let original = &offers.src[use_site.site.clone()];
    for expr in &near.exprs {
        let Expr::MethodCall(call) = expr else {
            continue;
        };
        let Expr::Path(receiver) = &*call.receiver else {
            continue;
        };
        let method = call.method.span().byte_range();
        if !near
            .marks
            .iter()
            .any(|m| m.label.contains("moved due to") && method.contains(&m.site.start))
        {
            continue;
        }
        let Some((stmts, i, _)) = near.block(method.start, use_site.site.start) else {
            continue;
        };
        let Some(alias) = receiver.path.get_ident() else {
            continue;
        };
        for s in stmts[..i].iter().rev() {
            if !syntax::uses(&offers.src[s.span().byte_range()], &alias.to_string()) {
                continue;
            }
            let Stmt::Local(l) = s else { break };
            let (Pat::Ident(p), Some(init)) = (&l.pat, &l.init) else {
                break;
            };
            if p.ident == *alias
                && p.subpat.is_none()
                && p.by_ref.is_none()
                && matches!(&*init.expr, Expr::Path(path) if path.path.is_ident(original))
            {
                let at = init.expr.span().byte_range().start;
                offers.propose(
                    1,
                    Kind::Borrow,
                    "Reborrow the mutable reference",
                    at..at,
                    "&mut *",
                );
            }
            break;
        }
    }
}

fn projections(range: Range<usize>, near: &Nearby<'_, '_>, offers: &mut Offers<'_>) {
    let end = range.end;
    let receiver = &offers.src[range.clone()];
    let binding = near
        .bindings
        .iter()
        .find(|id| id.ident == receiver && id.ident.span().byte_range().end <= range.start);
    // Option<&mut T> needs a mutable binding to reborrow its contents.
    // Use the binding rustc identified, never a textual search for its name.
    let make_mut = binding
        .filter(|id| id.mutability.is_none() && id.by_ref.is_none())
        .and_then(|id| {
            let at = id.ident.span().byte_range().start;
            edit(offers.file, offers.src, at..at, "mut ")
        });
    for (title, replacement) in [
        ("Reborrow the inner value mutably", ".as_mut()"),
        ("Reborrow the mutable reference", ".as_deref_mut()"),
    ] {
        if let Some(e) = edit(offers.file, offers.src, end..end, replacement) {
            let mut c = Candidate::one(Kind::Borrow, title, e).family(1);
            c.edits.extend(make_mut.clone());
            offers.out.push(c);
        }
    }

    offers.propose(
        1,
        Kind::Borrow,
        "Borrow the inner value",
        end..end,
        ".as_ref()",
    );
    offers.propose(
        1,
        Kind::Borrow,
        "Borrow the dereferenced value",
        end..end,
        ".as_deref()",
    );
}

// A direct call on self to an inherent method in this same impl is a
// useful, deliberately narrow boundary. No suffix match on another type.
fn is_self(expr: &Expr) -> bool {
    matches!(expr,Expr::Path(p) if p.path.is_ident("self"))
}

// Keep the operation itself intact. Only simple expressions on one field,
// constants and parameters are admitted. No control flow, names resolved
// at the caller, nested scopes, or macro input is spliced into the caller.
fn field_op(expr: &Expr, names: &[String], field: &mut Option<String>, src: &str) -> bool {
    match expr {
        Expr::Field(f) if is_self(&f.base) => {
            let name = &src[f.member.span().byte_range()];
            field.get_or_insert_with(|| name.to_owned()) == name
        }
        Expr::Field(f) => field_op(&f.base, names, field, src),
        Expr::Path(p) => names.iter().any(|name| p.path.is_ident(name)),
        Expr::Lit(_) => true,
        Expr::Unary(e) => field_op(&e.expr, names, field, src),
        Expr::Paren(e) => field_op(&e.expr, names, field, src),
        Expr::Reference(e) => field_op(&e.expr, names, field, src),
        Expr::Index(e) => {
            field_op(&e.expr, names, field, src) && field_op(&e.index, names, field, src)
        }
        Expr::Assign(e) => {
            field_op(&e.left, names, field, src) && field_op(&e.right, names, field, src)
        }
        Expr::Binary(e) => {
            field_op(&e.left, names, field, src) && field_op(&e.right, names, field, src)
        }
        Expr::MethodCall(e) => {
            field_op(&e.receiver, names, field, src)
                && e.turbofish.is_none()
                && e.args.iter().all(|arg| field_op(arg, names, field, src))
        }
        _ => false,
    }
}

fn local_method<'a>(imp: &'a ItemImpl, call: &syn::ExprMethodCall) -> Option<&'a syn::ImplItemFn> {
    if imp.trait_.is_some() || call.turbofish.is_some() || !is_self(&call.receiver) {
        return None;
    }
    let mut defs = imp.items.iter().filter_map(|item| match item {
        ImplItem::Fn(f) if f.sig.ident == call.method => Some(f),
        _ => None,
    });
    let def = defs.next()?;
    let sig = &def.sig;
    if defs.next().is_some()
        || sig.unsafety.is_some()
        || sig.asyncness.is_some()
        || !sig.generics.params.is_empty()
        || sig.inputs.len() != call.args.len() + 1
        || sig.receiver()?.reference.is_none()
        || def
            .attrs
            .iter()
            .any(|a| !a.path().is_ident("doc") && !a.path().is_ident("inline"))
    {
        return None;
    }
    Some(def)
}

fn operation(imp: &ItemImpl, call: &syn::ExprMethodCall, src: &str) -> Option<String> {
    let def = local_method(imp, call)?;
    let sig = &def.sig;
    let [Stmt::Expr(expr, semi)] = def.block.stmts.as_slice() else {
        return None;
    };
    let params = sig
        .inputs
        .iter()
        .skip(1)
        .map(|p| {
            let FnArg::Typed(t) = p else { return None };
            let Pat::Ident(i) = t.pat.as_ref() else {
                return None;
            };
            if i.by_ref.is_some()
                || i.mutability.is_some()
                || i.subpat.is_some()
                || matches!(t.ty.as_ref(), syn::Type::ImplTrait(_))
            {
                return None;
            }
            Some((i.ident.to_string(), &src[t.ty.span().byte_range()]))
        })
        .collect::<Option<Vec<_>>>()?;
    let (names, types): (Vec<_>, Vec<_>) = params.into_iter().unzip();
    let mut field = None;
    if !field_op(expr, &names, &mut field, src) || field.is_none() {
        return None;
    }
    let op = &src[expr.span().byte_range()];
    // Assignments already have unit type. Keep a trailing semicolon in
    // other bodies, e.g. a call whose return value is deliberately ignored.
    let assignment = matches!(expr, Expr::Assign(_))
        || matches!(expr, Expr::Binary(b)
        if matches!(b.op,syn::BinOp::AddAssign(_)|syn::BinOp::SubAssign(_)));
    let discard = semi.is_some() && !assignment;
    if names.is_empty() && !discard {
        return Some(match expr {
            Expr::Binary(_) if !assignment => format!("({op})"),
            Expr::Reference(_) | Expr::Unary(_) => format!("({op})"),
            _ => op.into(),
        });
    }
    // Argument order, evaluation count and parameter shadowing are preserved
    // by one simultaneous binding, including when a parameter is used twice.
    let args = call
        .args
        .iter()
        .map(|arg| &src[arg.span().byte_range()])
        .collect::<Vec<_>>();
    let bind = match names.as_slice() {
        [] => String::new(),
        [name] => format!("let {name}: {} = {}; ", types[0], args[0]),
        _ => format!(
            "let ({}): ({}) = ({}); ",
            names.join(", "),
            types.join(", "),
            args.join(", ")
        ),
    };
    let end = if discard { ";" } else { "" };
    Some(format!("{{ {bind}{op}{end} }}"))
}

fn fields(near: &Nearby<'_, '_>, primary: &Mark<'_>, offers: &mut Offers<'_>) {
    let Some(imp) = near.owner else { return };
    for expr in &near.exprs {
        let Expr::MethodCall(call) = expr else {
            continue;
        };
        let range = expr.span().byte_range();
        if !near.marks.iter().any(|m| {
            m.site.start == range.start
                && (m.site == primary.site
                    || m.label.contains("closure")
                    || m.label.contains("borrow occurs"))
        }) {
            continue;
        }
        if let Some(replacement) = operation(imp, call, offers.src) {
            offers.propose(
                2,
                Kind::Field,
                "Use only the field in the method body",
                range,
                &replacement,
            );
        }
    }
}

/// Preserve when a value was observed. Restrict changes to a binding's
/// initializer containing rustc's borrow site. Never turn a write through
/// a reference into a write to an unrelated copy.
// If the actual later use is a dereference, keep the value at the
// original read. In particular, changing the order of count() and bump()
// can compile and return the wrong answer. Retain all other statements.
fn observed_value(near: &Nearby<'_, '_>, pos: usize, offers: &mut Offers<'_>) {
    for pin in near.marks.iter().filter(|m| m.role == "origin") {
        let Some((stmts, i, _)) = near.block(pin.site.start, pos) else {
            continue;
        };
        let Stmt::Local(l) = &stmts[i] else { continue };
        let (Pat::Ident(binding), Some(init)) = (&l.pat, &l.init) else {
            continue;
        };
        if init.diverge.is_some()
            || binding.by_ref.is_some()
            || binding.mutability.is_some()
            || binding.subpat.is_some()
            || !l.attrs.is_empty()
        {
            continue;
        }
        let span = init.expr.span().byte_range();
        if !span.contains(&pin.site.start) {
            continue;
        }
        let Some(deref) = near.exprs.iter().find_map(|e| {
            let Expr::Unary(u) = e else { return None };
            let r = u.span().byte_range();
            (r.start > pos
                && matches!(u.op, syn::UnOp::Deref(_))
                && matches!(u.expr.as_ref(),Expr::Path(p) if p.path.is_ident(&binding.ident))
                && near
                    .marks
                    .iter()
                    .any(|m| m.role == "last_use" && r.contains(&m.site.start)))
            .then(|| u.op.span().byte_range())
        }) else {
            continue;
        };
        let change = match init.expr.as_ref() {
            Expr::Reference(r) if r.mutability.is_none() && place(&r.expr) => {
                edit(offers.file, offers.src, r.and_token.span.byte_range(), "")
            }
            Expr::Call(_) | Expr::MethodCall(_) => {
                edit(offers.file, offers.src, span.start..span.start, "*")
            }
            _ => None,
        };
        if let (Some(a), Some(b)) = (change, edit(offers.file, offers.src, deref, "")) {
            let mut c =
                Candidate::one(Kind::Snapshot, "Read the value before the update", a).family(3);
            c.edits.push(b);
            offers.out.push(c);
        }
    }
}

fn snapshot(near: &Nearby<'_, '_>, primary: &Mark<'_>, offers: &mut Offers<'_>) {
    let locals = near
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter_map(|s| match s {
            Stmt::Local(l) => Some(l.init.as_ref()?.expr.as_ref()),
            _ => None,
        });
    let patterns = near.exprs.iter().filter_map(|e| match e {
        Expr::Let(l) => Some(l.expr.as_ref()),
        // A match scrutinee can keep the same optional reference alive
        // through an arm. Preserve the order of the arm's operations.
        Expr::Match(m) if matches!(m.expr.as_ref(), Expr::MethodCall(_)) => Some(m.expr.as_ref()),
        _ => None,
    });
    for init in locals.chain(patterns) {
        let span = init.span().byte_range();
        if span.end > primary.site.start
            || !near
                .marks
                .iter()
                .any(|m| m.role == "origin" && span.contains(&m.site.start))
        {
            continue;
        }
        let text = &offers.src[span.clone()];
        if text.contains("//") || text.contains("/*") {
            continue;
        }
        match init {
            Expr::Reference(r) if r.mutability.is_none() && place(&r.expr) => {
                let value = &offers.src[r.expr.span().byte_range()];
                if matches!(r.expr.as_ref(),Expr::Index(idx) if matches!(idx.index.as_ref(),Expr::Range(_)))
                {
                    continue;
                }
                let base = if matches!(r.expr.as_ref(), Expr::Unary(_)) {
                    format!("({value})")
                } else {
                    value.to_string()
                };
                offers.propose(
                    3,
                    Kind::Snapshot,
                    "Keep the value before the change",
                    span.clone(),
                    value,
                );
                offers.propose(
                    7,
                    Kind::Clone,
                    "Clone the value before the change",
                    span.clone(),
                    &format!("{base}.clone()"),
                );
                // Keep a reference to a temporary copy when the remaining
                // code needs the original reference type.
                offers.propose(
                    7,
                    Kind::Owned,
                    "Borrow an owned snapshot",
                    span,
                    &format!("&{base}.to_owned()"),
                );
            }
            Expr::MethodCall(call)
                if matches!(
                    call.method.to_string().as_str(),
                    "first" | "last" | "get" | "as_ref" | "find" | "front" | "back"
                ) =>
            {
                offers.propose(
                    7,
                    Kind::Clone,
                    "Clone the optional value",
                    span.end..span.end,
                    ".cloned()",
                );
            }
            _ => {}
        }
    }
}

// Keep a simple mutable accessor in use. For adjacent statements like
// `let slot = self.slot(i); *slot = self.quotas[i].min(*slot);` the field
// rustc points at is the whole collection. Only the element is needed.
// An earlier index can change bounds-check timing, so this needs review.
fn indexed_input(
    near: &Nearby<'_, '_>,
    local: &syn::Local,
    next: &Stmt,
    field: &syn::ExprField,
    src: &str,
) -> Option<Range<usize>> {
    let (Pat::Ident(binding), Stmt::Expr(Expr::Assign(a), _)) = (&local.pat, next) else {
        return None;
    };
    let Expr::Unary(lhs) = &*a.left else {
        return None;
    };
    if !matches!(lhs.op, syn::UnOp::Deref(_))
        || !matches!(&*lhs.expr, Expr::Path(p) if p.path.is_ident(&binding.ident))
        || !a.attrs.is_empty()
        || !local.attrs.is_empty()
        || binding.subpat.is_some()
        || !is_self(&field.base)
    {
        return None;
    }
    let input = match &*a.right {
        Expr::MethodCall(m) if m.attrs.is_empty() => &*m.receiver,
        other => other,
    };
    let Expr::Index(read) = input else {
        return None;
    };
    let plain = |e: &Expr| {
        matches!(e, Expr::Lit(_))
            || matches!(e, Expr::Path(p) if p.path.get_ident().is_some() && !p.path.is_ident(&binding.ident))
    };
    if read.expr.span().byte_range() != field.span().byte_range()
        || !read.attrs.is_empty()
        || !plain(&read.index)
    {
        return None;
    }
    let init = local.init.as_ref()?;
    let Expr::MethodCall(call) = &*init.expr else {
        return None;
    };
    let imp = near.owner?;
    if init.diverge.is_some() || !call.args.iter().all(plain) || !call.attrs.is_empty() {
        return None;
    }
    // Require one local inherent accessor with a single direct projection.
    // In particular, do not move a read ahead of a call that can write the
    // other field, or ahead of an arbitrary computation of the index.
    let method = local_method(imp, call)?;
    method.sig.receiver()?.mutability?;
    let [Stmt::Expr(Expr::Reference(r), None)] = &method.block.stmts[..] else {
        return None;
    };
    r.mutability?;
    let target = match &*r.expr {
        Expr::Index(index) if plain(&index.index) => &*index.expr,
        other => other,
    };
    let Expr::Field(other) = target else {
        return None;
    };
    if !is_self(&other.base)
        || src[other.member.span().byte_range()] == src[field.member.span().byte_range()]
    {
        return None;
    }
    let span = input.span().byte_range();
    let text = &src[span.clone()];
    (!text.contains("//") && !text.contains("/*")).then_some(span)
}

fn copy_field(near: &Nearby<'_, '_>, primary: &Mark<'_>, offers: &mut Offers<'_>) {
    let Some(expr) = near
        .exprs
        .iter()
        .find(|e| e.span().byte_range() == primary.site)
    else {
        return;
    };
    // A built-in array read (E0503) can cover the entire subscript.
    // Index::index on a Vec (E0502) often pins only its receiver.
    let f = match expr {
        Expr::Field(f) => f,
        Expr::Index(read) => {
            let Expr::Field(f) = &*read.expr else { return };
            if !is_self(&f.base) {
                return;
            }
            f
        }
        _ => return,
    };
    let Expr::Path(base) = f.base.as_ref() else {
        return;
    };
    let Some(name) = base.path.get_ident() else {
        return;
    };
    let Some((statements, i, j)) = near.marks.iter().find_map(|m| {
        if m.role != "origin" && !m.label.contains("closure") {
            return None;
        }
        near.block(m.site.start, primary.site.start)
    }) else {
        return;
    };
    let Stmt::Local(local) = &statements[i] else {
        return;
    };
    let at = statements[i].span().byte_range().start;
    let suffix = offers.src[f.member.span().byte_range()].trim_start_matches("r#");
    if is_self(&f.base)
        && near.exprs.iter().any(
            |e| matches!(e, Expr::Index(read) if read.expr.span().byte_range() == f.span().byte_range()),
        )
    {
        if i + 1 == j {
            if let Some(range) = indexed_input(near, local, &statements[j], f, offers.src) {
                offers.local_before(
                    Kind::EarlyRead,
                    "Read the element before borrowing the other field",
                    at,
                    range.clone(),
                    &offers.src[range],
                    &format!("item_{suffix}"),
                );
            }
        }
        // Do not fall back to copying an entire array before an
        // intervening write or hoisting a conditional read.
        return;
    }
    let field = &offers.src[primary.site.clone()];
    let binding = format!(
        "{}_{}_before",
        name.to_string().trim_start_matches("r#"),
        suffix
    );
    offers.local_before(
        Kind::Snapshot,
        "Read the field before borrowing",
        at,
        primary.site.clone(),
        field,
        &binding,
    );
}

// If an earlier binding just acquires a mutable place or constructs a lazy
// iterator, delay that acquisition. Keep the read before the eventual write
// or collect. Custom Deref/iterator behavior still merits an explicit review.
fn delay(near: &Nearby<'_, '_>, pos: usize, offers: &mut Offers<'_>) {
    fn direct(e: &Expr) -> bool {
        match e {
            Expr::Path(p) => p.path.get_ident().is_some(),
            Expr::Field(f) => direct(&f.base),
            _ => false,
        }
    }
    for m in near.marks.iter().filter(|m| m.role == "origin") {
        let Some((s, i, j)) = near.block(m.site.start, pos) else {
            continue;
        };
        if i + 1 != j {
            continue;
        }
        let Stmt::Local(l) = &s[i] else { continue };
        let (Pat::Ident(id), Some(init)) = (&l.pat, &l.init) else {
            continue;
        };
        if !l.attrs.is_empty() || init.diverge.is_some() || id.subpat.is_some() {
            continue;
        }
        let mut kind = Kind::Delay;
        let title = match init.expr.as_ref() {
            Expr::MethodCall(first)
                if direct(&first.receiver)
                    && first.args.is_empty()
                    && matches!(&s[j], Stmt::Local(next) if next.attrs.is_empty()
                    && matches!(next.init.as_ref().map(|i|i.expr.as_ref()),
                        Some(Expr::MethodCall(second)) if second.args.is_empty()
                            && second.receiver.span().byte_range().contains(&pos)
                            && offers.src[first.receiver.span().byte_range()] == offers.src[second.receiver.span().byte_range()])) =>
            {
                kind = Kind::EffectOrder;
                "Call the second method before taking the first borrow"
            }
            Expr::Reference(r) if r.mutability.is_some() && direct(&r.expr) => {
                "Take the mutable borrow after the read"
            }
            Expr::MethodCall(m)
                if matches!(m.method.to_string().as_str(), "map" | "filter" | "inspect")
                    && matches!(m.receiver.as_ref(),Expr::MethodCall(it) if (it.method=="iter" || it.method=="iter_mut") && direct(&it.receiver) && it.args.is_empty())
                    && matches!(m.args.first(),Some(Expr::Closure(c)) if c.capture.is_none())
                    && m.args.len() == 1 =>
            {
                "Build the iterator after the read"
            }
            _ => continue,
        };
        let a = s[i].span().byte_range();
        let b = s[j].span().byte_range();
        let x = &offers.src[a.clone()];
        let y = &offers.src[b.clone()];
        if !y.ends_with(';')
            || y.starts_with('#')
            || syntax::uses(y, &id.ident.to_string())
            || !offers.src[a.end..b.start].trim().is_empty()
            || offers.src[b.end..]
                .trim_start_matches([' ', '\t'])
                .starts_with('/')
            || syntax::Control::stmts(&s[i..=j])
        {
            continue;
        }
        if let (Some(first), Some(second)) = (
            edit(offers.file, offers.src, a, y),
            edit(offers.file, offers.src, b, x),
        ) {
            let mut c = Candidate::one(kind, title, first).family(4);
            c.edits.push(second);
            offers.out.push(c);
            return;
        }
    }
}

// Either move the blocked access down or its last use up. Bound how far
// an effect can travel and never separate a statement from its comment.
fn reorder(stmts: &[Stmt], title: &str, allow_earlier: bool, offers: &mut Offers<'_>) {
    if !(2..=4).contains(&stmts.len()) {
        return;
    }
    let src = offers.src;
    let spans: Vec<_> = stmts.iter().map(|s| s.span().byte_range()).collect();
    let first = &spans[0];
    let last = &spans[spans.len() - 1];
    if spans.iter().any(|r| !src[r.clone()].ends_with(';'))
        || spans
            .windows(2)
            .any(|p| p[0].end > p[1].start || !src[p[0].end..p[1].start].trim().is_empty())
        || src[last.end..]
            .trim_start_matches([' ', '\t'])
            .starts_with('/')
    {
        return;
    }
    if let Stmt::Local(l) = &stmts[0] {
        let Pat::Ident(id) = &l.pat else { return };
        if src[first.end..last.end]
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .any(|word| id.ident == word)
        {
            return;
        }
    }
    let mut reordered = spans.clone();
    let range = first.start..last.end;
    let render = |order: &[Range<usize>]| {
        let mut text = String::new();
        for (i, stmt) in order.iter().enumerate() {
            if i > 0 {
                text.push_str(&src[spans[i - 1].end..spans[i].start]);
            }
            text.push_str(&src[stmt.clone()]);
        }
        text
    };
    let kind = super::rank::order(stmts);
    reordered.rotate_left(1);
    offers.propose(4, kind, title, range.clone(), &render(&reordered));
    if allow_earlier && stmts.len() > 2 && !matches!(stmts.last(), Some(Stmt::Local(_))) {
        reordered.rotate_right(2);
        offers.propose(
            4,
            kind,
            "Bring the later use forward",
            range,
            &render(&reordered),
        );
    }
}

fn shorten(near: &Nearby<'_, '_>, primary: &Mark<'_>, code: &str, offers: &mut Offers<'_>) {
    let pos = primary.site.start;
    if code == "E0382" {
        for m in near
            .marks
            .iter()
            .filter(|m| m.label.contains("moved") && m.role != "conflict")
        {
            if let Some((s, i, j)) = near.block(m.site.start, pos) {
                reorder(&s[i..=j], "Use the value before moving it", true, offers);
                break;
            }
        }
        return;
    }

    // Drop glue can be the last use of a guard even if there is no explicit
    // access after this point. Only propose drop for the binding named by
    // rustc. An ordinary reference does not release a guard.
    let drop_label = near
        .marks
        .iter()
        .find(|m| m.label.contains("is dropped") && m.label.contains("Drop"));
    if let Some(m) = drop_label {
        let Some(name) = m
            .label
            .split_once("when `")
            .and_then(|(_, s)| s.split_once("` is dropped"))
            .map(|(name, _)| name)
        else {
            return;
        };
        for block in near.blocks.iter().rev() {
            let Some(j) = block
                .stmts
                .iter()
                .position(|s| s.span().byte_range().contains(&pos))
            else {
                continue;
            };
            let Some(i) = block.stmts[..j].iter().rposition(|s| {
                matches!(s, Stmt::Local(l)
                if matches!(&l.pat,Pat::Ident(id) if id.ident==name))
            }) else {
                continue;
            };
            let at = block.stmts[j].span().byte_range().start;
            let gap = indent(offers.src, at);
            offers.propose(
                4,
                Kind::Drop,
                "Drop the guard before borrowing again",
                at..at,
                &format!("::core::mem::drop({name});{gap}"),
            );
            let start = block.stmts[i].span().byte_range().start;
            let end = block.stmts[j - 1].span().byte_range().end;
            if j - i <= 4 && offers.src[end..at].trim().is_empty() {
                let segment = &offers.src[start..end];
                offers.propose(
                    4,
                    Kind::Scope,
                    "Limit the guard to a block",
                    start..end,
                    &syntax::block(offers.src, &block.stmts[i..j], segment.into()),
                );
            }
            return;
        }
        return;
    }

    // The primary access and an explicit later use must be separate
    // statements of the same block. A loop's implicit use is not movable.
    for m in near.marks.iter().filter(|m| m.role == "last_use") {
        if let Some((s, i, j)) = near.block(pos, m.site.start) {
            let title = "Finish the borrow before the blocked access";
            // A "later used here" span need not be the *final* use. If the
            // named reference recurs within the same small window, also try
            // deferring the blocked operation until after that statement.
            let name = &offers.src[m.site.clone()];
            let further = syn::parse_str::<syn::Ident>(name).ok().and_then(|_| {
                (j + 1..s.len().min(i + 4)).rfind(|k| {
                    offers.src[s[*k].span().byte_range()]
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|word| word == name)
                })
            });
            if let Some(k) = further {
                reorder(&s[i..=k], title, false, offers);
            }
            reorder(&s[i..=j], title, true, offers);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    // Exercise both the translation of real spans and the rewritten file.
    // These sources are compiled as library metadata and never executed.
    fn check(src: &str) -> Vec<Value> {
        let mut child = Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=lib",
                "--emit=metadata",
                "--error-format=json",
                "-o",
                "-",
                "-",
            ])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(src.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        let cases = stderr
            .lines()
            .filter_map(|line| {
                let msg = serde_json::from_str::<Value>(line).ok()?;
                cargo_borrowmap::diagnostic(std::path::Path::new("."), "test", &msg)
            })
            .collect::<Vec<_>>();
        assert_eq!(cases.is_empty(), out.status.success(), "{stderr}");
        cases
    }

    fn candidates(src: &str) -> Vec<Candidate> {
        let errors = check(src);
        assert_eq!(errors.len(), 1, "{src}");
        let mut choices = vec![];
        generate_in(
            &mut syntax::Trees::default(),
            &Source::from(src),
            "<anon>",
            &errors[0],
            &mut choices,
        );
        choices
    }

    fn verify(src: &str, expected: &[&str]) {
        let proposals: Vec<_> = candidates(src)
            .iter()
            .map(|c| c.changes().unwrap().remove("<anon>").unwrap())
            .collect();
        for part in expected {
            let code = proposals
                .iter()
                .find(|code| code.contains(part))
                .unwrap_or_else(|| panic!("Missing {part} among {proposals:?}"));
            assert!(check(code).is_empty(), "Edited source failed: {code}");
        }
    }

    #[test]
    fn owned_field_reconstruction_skips_a_mismatched_borrow_but_keeps_borrowed_views() {
        for constructor in ["Self", "Entry"] {
            let code = format!(
                "struct Entry {{ label:String }}
                impl Entry {{
                    fn duplicate(&self) -> Self {{ {constructor} {{ label: self.label }} }}
                }}"
            );
            assert!(candidates(&code).iter().all(|c| c.kind != Kind::Borrow));
        }
        verify(
            "#[derive(Debug)] struct Entry<T> { label:T }
             impl Entry<String> {
                 fn view(&self) -> impl std::fmt::Debug + '_ { Entry { label: self.label } }
             }",
            &["label: &self.label"],
        );
    }

    #[test]
    fn move_sites_not_later_uses() {
        verify(
            "pub fn scan(v:Vec<u16>){let café=v.into_iter().count(); println!(\"{café} {v:?}\");}",
            &["café=v.iter()"],
        );
        verify(
            "pub fn bytes(v:&[String]){let value=v[0]; println!(\"{value}\");}",
            &["value=&v[0]"],
        );
        verify(
            "pub fn measured(v:Option<String>){let n=v.unwrap().len(); println!(\"{v:?} {n}\");}",
            &["v.as_ref().unwrap()", "v.as_deref().unwrap()"],
        );
        verify(
            "pub fn inspect(v:&Option<String>){if let Some(row)=*v {println!(\"{row}\");}}",
            &["Some(ref row)=*v"],
        );
        verify(
            r#"pub fn append(v:&mut Option<String>){if let Some(mut item)=*v {item.push('!');}}"#,
            &["Some(ref mut item)=*v"],
        );
        verify(
            "pub fn wipe(v:&mut Vec<String>){for item in v{item.clear();}v.clear();}",
            &["for item in &mut *v"],
        );
        verify(
            "pub fn report(v:Option<String>){let x=v; let n=x.unwrap().len(); println!(\"{v:?} {n}\");}",
            &["x=v.as_ref()", "x=v.as_deref()"],
        );
    }

    #[test]
    fn project_operations_in_loops_and_closures() {
        verify(
            "struct C{a:Vec<u8>,b:i32} impl C {
                fn bump(&mut self,n:i32){self.b+=n;}
                fn fold(&mut self){for x in &self.a {self.bump(*x as i32);}}
            }",
            &["let n: i32 = *x as i32; self.b+=n"],
        );
        verify(
            "struct C{a:Vec<u8>,limit:u8} impl C {
                fn bound(&self)->u8{self.limit}
                fn clip(&mut self){self.a.retain(|v| *v<self.bound());}
            }",
            &["*v<self.limit"],
        );
        let multi = "struct C{a:Vec<u8>,b:i32} impl C {
            fn bump(&mut self){self.b+=1;self.a.clear();}
            fn count(&mut self){for _ in &self.a {self.bump();}}
        }";
        assert!(candidates(multi).is_empty());
    }

    #[test]
    fn end_before_conflict() {
        verify(
            "pub fn drain(t:&mut Vec<u8>){let mut old=t.drain(..); old.next(); t.clear();}",
            &[
                "::core::mem::drop(old);",
                "{ let mut old=t.drain(..); old.next(); }",
            ],
        );
        verify(
            "pub fn sum(t:&mut Vec<u8>){let r=&t[0]; t.push(5); println!(\"{r}\");}",
            &["println!(\"{r}\"); t.push(5);"],
        );
        verify(
            r#"pub fn show(t:&mut Vec<u8>){let r=&t[0]; t.push(5); let a=r+1; println!("{r} {a}");}"#,
            &[r#"let a=r+1; println!("{r} {a}"); t.push(5);"#],
        );
        let choices = candidates(
            r#"pub fn note(t:&mut Vec<u8>){let r=&t[0]; t.push(5); // before printing
                println!("{r}");}"#,
        );
        assert!(choices.iter().any(|c| c.kind == Kind::Snapshot));
        for candidate in choices {
            assert!(!matches!(candidate.kind, Kind::Order | Kind::EffectOrder));
            assert!(
                candidate.changes().unwrap()["<anon>"].contains("t.push(5); // before printing")
            );
        }
    }

    #[test]
    fn take_and_snapshot() {
        verify(
            "pub fn steal(x:&mut String)->String{*x}",
            &["::core::mem::take(x)"],
        );
        verify(
            "pub fn pop(x:&mut Option<String>)->Option<String>{*x}",
            &["x.take()"],
        );
        verify(
            "struct Row(u32); impl Row{fn set(&mut self,n:u32){self.0=n;}}
             fn count(row:&mut Row){let r=&mut *row; r.set(row.0); r.set(5);}",
            &["let row_0_before = row.0;"],
        );
    }
}
