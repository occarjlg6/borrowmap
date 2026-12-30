//! Structural candidates. Restrict rewrites to the affected function and use
//! the original source for every subexpression. Only a separate compiler run
//! can establish whether a candidate resolves the reported diagnostic.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Block, Expr, Pat, Signature, Stmt, Type};

/// Tailor the next step only when we can identify the expression in
/// this file. Compiler text and labels can change across Rust releases.
#[derive(Default)]
struct Guidance {
    pos: usize,
    loop_source: Option<String>,
    record: Option<String>,
    method: Option<String>,
    binding: Option<String>,
    closure: bool,
    indices: Option<String>,
    call: Option<String>,
}

impl<'a> Visit<'a> for Guidance {
    fn visit_block(&mut self, block: &'a Block) {
        // Brace spans are already available from parsing. Only the block
        // around the reported byte can contribute expressions to this hint.
        if block
            .brace_token
            .span
            .join()
            .byte_range()
            .contains(&self.pos)
        {
            syn::visit::visit_block(self, block);
        }
    }
    fn visit_expr_struct(&mut self, e: &'a syn::ExprStruct) {
        if e.span().byte_range().contains(&self.pos) {
            self.record = e.path.segments.last().map(|p| p.ident.to_string());
        }
        syn::visit::visit_expr_struct(self, e);
    }
    fn visit_expr_for_loop(&mut self, e: &'a syn::ExprForLoop) {
        if e.body.span().byte_range().contains(&self.pos) {
            let mut receiver = e.expr.as_ref();
            loop {
                match receiver {
                    Expr::Reference(r) => receiver = &r.expr,
                    Expr::MethodCall(m) => receiver = &m.receiver,
                    Expr::Path(p) => {
                        self.loop_source = p.path.get_ident().map(ToString::to_string);
                        break;
                    }
                    _ => break,
                }
            }
        }
        syn::visit::visit_expr_for_loop(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        if e.span().byte_range().contains(&self.pos) {
            self.method = Some(e.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, e);
    }
    fn visit_local(&mut self, l: &'a syn::Local) {
        if l.span().byte_range().contains(&self.pos) {
            if let Pat::Ident(i) = &l.pat {
                self.binding = Some(i.ident.to_string());
            }
        }
        syn::visit::visit_local(self, l);
    }
    fn visit_expr_closure(&mut self, e: &'a syn::ExprClosure) {
        self.closure |= e.span().byte_range().contains(&self.pos);
        syn::visit::visit_expr_closure(self, e);
    }
    fn visit_expr_index(&mut self, e: &'a syn::ExprIndex) {
        if e.span().byte_range().contains(&self.pos) {
            if let Expr::Path(p) = e.expr.as_ref() {
                self.indices = p.path.get_ident().map(ToString::to_string);
            }
        }
        syn::visit::visit_expr_index(self, e);
    }
    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if e.span().byte_range().contains(&self.pos) {
            if let Expr::Path(p) = e.func.as_ref() {
                self.call = p.path.get_ident().map(ToString::to_string);
            }
        }
        syn::visit::visit_expr_call(self, e);
    }
}
fn specific(ctx: &mut Lab<'_>, case: &Value) -> Option<String> {
    let code = name(&case["code"]);
    let pins = list(&case["pins"]);
    let guard = (case["kind"] == "send")
        .then(|| {
            pins.iter()
                .find(|p| p["role"] == "capture" && name(&p["label"]).contains("Guard"))
        })
        .flatten();
    let pin = guard
        .or_else(|| {
            if code == "E0382" {
                pins.iter()
                    .find(|p| name(&p["label"]).contains("moved here"))
            } else {
                None
            }
        })
        .unwrap_or_else(|| primary(case));
    let src = ctx.original(pin["file"].as_str()?)?;
    let mut g = Guidance {
        pos: pin["byte_start"].as_u64()? as usize,
        ..Default::default()
    };
    g.visit_file(ctx.trees.get(&src)?.as_ref());
    if guard.is_some() {
        let binding = g.binding?;
        let line = pins.iter().find(|p| p["role"] == "await")?["line"].as_u64()?;
        return Some(format!("End the scope of `{binding}` before .await on line {line}. If you need the lock again, extract the required value first and reacquire it afterwards. Check for intervening writes."));
    }
    if code == "E0382"
        && pins.iter().any(|p| name(&p["label"]).contains("FnOnce"))
        && pins
            .iter()
            .any(|p| name(&p["label"]).contains("moved due to this call"))
    {
        return Some("Calling an FnOnce callback can consume it. For repeated calls, require FnMut and make the binding mutable, or use Fn for shared access. If the callback consumes a capture, call it once or create a fresh callback per use.".into());
    }
    if code == "E0597" {
        let labels = || pins.iter().map(|p| name(&p["label"]));
        if g.closure
            && labels().any(|s| s.contains("returning this value") && s.contains("'static"))
        {
            return Some("The callback returns a borrow of captured data. Check whether its output must be valid for every input lifetime. Return a slice of the input, return owned data, or give the output a separate lifetime tied to storage held by the caller.".into());
        }
        if let Some(call) = &g.call {
            if labels().any(|s| s.contains("argument requires") && s.contains("'static")) {
                return Some(format!("`{call}` requires this argument to live for 'static. Check whether another argument stores the reference in a longer-lived slot. Use owned storage, supply data that lives long enough, or shorten the requirement if the callee never retains it."));
            }
        }
    }
    match (code, g.loop_source, g.method) {
        ("E0502"|"E0499", Some(v), Some(m)) if matches!(m.as_str(),"push"|"insert"|"extend") =>
            Some(format!("The iterator keeps `{v}` borrowed. Record pending additions during the loop and call `{m}` after iteration finishes. Check whether new elements should be visited.")),
        ("E0502"|"E0499", Some(v), Some(m)) if matches!(m.as_str(),"remove"|"clear"|"pop") =>
            Some(format!("The iterator keeps `{v}` borrowed. If the removal decision depends only on each element, consider `{v}.retain(...)`. Otherwise collect the keys to remove after the loop.")),
        ("E0499"|"E0502", _, _) if g.indices.is_some() =>
            Some(format!("Check whether the two accesses to `{}` overlap. For disjoint slices, use `split_at_mut`. For indices, validate bounds and distinctness first.",g.indices?)),
        ("E0382",Some(_),_) if g.call.is_some() && pins.iter().any(|p| name(&p["label"]).contains("previous iteration")) =>
            Some(format!("`{}` takes this value on each iteration. Let it borrow if it only reads. If each destination stores a value, choose whether to duplicate the payload or share ownership.", g.call?)),
        ("E0515",_,_) if g.record.is_some() =>
            Some(format!("A field of `{}` borrows local storage. Store the owned value in the field or have the caller provide the storage. Adding a lifetime cannot extend the local value.", g.record?)),
        ("E0382",_,_) if g.call.is_some() =>
            Some(format!("Check if `{}` needs ownership. If it only reads its argument, let it take a reference and update its callers. Otherwise decide which use needs a separate owned value.",g.call?)),
        ("E0515",_,_) if g.closure =>
            Some("The closure returns a reference to storage that ends during the call. Return an owned value or borrow from data kept by the caller.".into()),
        _ => None,
    }
}

pub(super) fn guidance(ctx: &mut Lab<'_>, case: &Value) -> String {
    if let Some(advice) = specific(ctx, case) {
        return advice;
    }
    if name(&primary(case)["file"]).starts_with("<OUT_DIR>") {
        return "The error originates in generated Rust. Check build.rs or the generator inputs. Changes to the generated file would be lost on the next build.".into();
    }
    let title = case["title"].as_str().unwrap_or_default();
    let message = case["rendered"].as_str().unwrap_or(title);
    let code = case["code"].as_str().unwrap_or_default();
    match (code, case["kind"].as_str().unwrap_or_default()) {
        ("E0381", _) =>
            "At least one path reaches this use without initializing the binding. Assign a value on every path or return early from the missing branch. If absence is valid, represent it explicitly with Option.",
        (_, "send") if message.contains("Guard") =>
            "Release the guard before .await. If later code still needs the lock, extract the required value first and reacquire it afterwards. Check that the operation can tolerate intervening writes.",
        (_, "send") =>
            "Inspect captures and values live across .await. Move ownership into the task or use a thread-safe shared type.",
        ("E0515", _) if [".lock(", ".borrow(", ".read(", ".write("].iter().any(|s| message.contains(s)) =>
            "A reference cannot outlive its guard. Return the guard, copy the result, or let the caller supply a closure.",
        ("E0515", _) =>
            "The backing storage ends here. Return owned data, borrow storage supplied by the caller, or keep offsets into an owned buffer.",
        ("E0373" | "E0521", _) =>
            "Check what escapes into the closure. Use scoped work if it can finish here, or transfer an owned value.",
        ("E0499"|"E0502",_) if message.contains("returning this value") =>
            "An early return keeps the loan tied to the input lifetime. Find the index first with iter().position(...), then borrow that element only on the return path. On a miss, mutate before taking a new reference.",
        ("E0502",_) if message.contains("for loop") =>
            "Iteration holds a shared borrow. For removals, use retain. For additions, record what to append and extend the collection once iteration finishes.",
        ("E0499", _) if message.contains("split_at_mut") =>
            "Establish that the indices differ and are in bounds. Consider splitting the slice or handling the error from get_disjoint_mut.",
        ("E0499" | "E0502" | "E0503" | "E0506", _) =>
            "Separate the read and update phases, or pass only the field that the callee needs.",
        (_, "move") =>
            "Check whether the consuming API could take a reference, or transfer ownership only after the last read.",
        ("E0106", _) if !cargo_borrowmap::returns_borrow(message) =>
            "A type that keeps a reference needs a lifetime parameter. Store owned data instead, or declare the parameter on the type and use it for the reference.",
        (_, "lifetime") if message.contains("'static") =>
            "If the API permits borrowing, give the returned object the capture’s lifetime. Otherwise move owned captures into it.",
        (_, "lifetime") =>
            "Check which argument backs the result. Tie the output to that input, or return owned data.",
        _ => "Review the compiler spans and the ownership contract at the call boundary.",
    }.into()
}

type Location = (usize, usize);
fn position(pin: &Value) -> Option<Location> {
    Some((
        pin["line"].as_u64()? as usize,
        pin["col"].as_u64()? as usize,
    ))
}
fn contains(node: &impl Spanned, point: Location) -> bool {
    let (a, b) = (node.span().start(), node.span().end());
    (a.line, a.column + 1) <= point && point < (b.line, b.column + 1)
}

pub(super) fn generate(ctx: &mut Lab, case: &Value, out: &mut Vec<Candidate>) {
    let code = case["code"].as_str().unwrap_or_default();
    let is_send = case["kind"] == "send";
    if !(is_send
        || matches!(
            code,
            "E0499" | "E0502" | "E0515" | "E0106" | "E0373" | "E0521" | "E0382" | "E0507" | ""
        ))
    {
        return;
    }
    // A move out of an ordinary field or path is already handled by the
    // borrow and compiler suggestion families.
    let msg = case["rendered"].as_str().unwrap_or_default();
    if matches!(code, "E0382" | "E0507")
        && !["closure", "loop", "coroutine", "async block"]
            .iter()
            .any(|word| msg.contains(word))
    {
        return;
    }
    let Some(pin) = list(&case["pins"]).iter().find(|p| p["primary"] == true) else {
        return;
    };
    let (Some(file), Some(at)) = (pin["file"].as_str(), position(pin)) else {
        return;
    };
    let Some(src) = ctx.original(file) else {
        return;
    };
    let Some(ast) = ctx.trees.get(&src) else {
        return;
    };
    let modern = ctx.supports(file, 86);
    let mut plans = Plans {
        body_start: None,
        modern,
        src: &src,
        file,
        case,
        code,
        at,
        out,
    };
    plans.visit_file(&ast);
}

struct Plans<'a> {
    body_start: Option<usize>,
    modern: bool,
    src: &'a Source,
    file: &'a str,
    case: &'a Value,
    code: &'a str,
    at: Location,
    out: &'a mut Vec<Candidate>,
}

impl Plans<'_> {
    fn text(&self, node: &impl Spanned) -> &str {
        &self.src[node.span().byte_range()]
    }
    fn propose(&mut self, n: u8, kind: Kind, title: &str, changes: Vec<(Range<usize>, String)>) {
        let mut edits = vec![];
        for (range, replacement) in changes {
            let Some(e) = edit(self.file, self.src, range, &replacement) else {
                return;
            };
            edits.push(e);
        }
        let mut edits = edits.into_iter();
        let Some(first) = edits.next() else { return };
        let mut c = Candidate::one(kind, title, first).family(n);
        c.edits.extend(edits);
        if c.changes().is_ok() {
            self.out.push(c);
        }
    }

    fn function(&mut self, sig: &Signature, body: &Block) {
        if !contains(body, self.at) && !contains(sig, self.at) {
            return;
        }
        if self.case["kind"] == "send" {
            if self.case["rendered"]
                .as_str()
                .unwrap_or_default()
                .contains("Rc<")
            {
                let mut rc = RcPaths::default();
                rc.visit_signature(sig);
                rc.visit_block(body);
                if let Some(import) = syntax::import(self.src, "std::rc::Rc") {
                    let mut rest = self.src.to_string();
                    let mut replaced = rc.0.clone();
                    replaced.push((import.clone(), String::new()));
                    replaced.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
                    for (r, _) in replaced {
                        rest.replace_range(r, "");
                    }
                    if !syntax::uses(&rest, "Rc") && !syntax::uses(&rest, "Arc") {
                        for (_, v) in &mut rc.0 {
                            *v = "Arc".to_owned();
                        }
                        rc.0.push((import, "use std::sync::Arc;".into()));
                    }
                }
                self.propose(8, Kind::Arc, "Share across threads with Arc", rc.0);
            }
            return;
        }
        if matches!(self.code, "E0515" | "E0106") {
            self.owned_result(sig, body);
        }
        if matches!(self.code, "" | "E0521") {
            self.capture_argument(sig, body);
        }
        let previous = self.body_start.replace(body.span().byte_range().start);
        self.visit_block(body);
        self.body_start = previous;
    }

    // Only change a direct reference or an optional reference. A struct
    // containing a reference needs a decision about its representation.
    fn owned_result(&mut self, sig: &Signature, body: &Block) -> Option<()> {
        let syn::ReturnType::Type(_, ret) = &sig.output else {
            return None;
        };
        let (reference, optional) = match ret.as_ref() {
            Type::Reference(r) => (r, false),
            Type::Path(path) if path.path.segments.last()?.ident == "Option" => {
                let syn::PathArguments::AngleBracketed(args) =
                    &path.path.segments.last()?.arguments
                else {
                    return None;
                };
                let syn::GenericArgument::Type(Type::Reference(r)) = args.args.first()? else {
                    return None;
                };
                (r, true)
            }
            _ => return None,
        };
        if reference.mutability.is_some() {
            return None;
        }
        let owned = match reference.elem.as_ref() {
            Type::Slice(s) => format!("Vec<{}>", self.text(&s.elem)),
            Type::Path(p) if p.path.is_ident("str") => "String".to_owned(),
            ty => self.text(ty).to_owned(),
        };
        let Stmt::Expr(tail, semi) = body.stmts.last()? else {
            return None;
        };
        let e = if let Expr::Return(r) = tail {
            r.expr.as_deref()?
        } else if semi.is_none() {
            tail
        } else {
            return None;
        };
        if !contains(e, self.at) && !(self.code == "E0106" && contains(ret, self.at)) {
            return None;
        }
        if !optional && !has_comments(self.text(e)) {
            let backing = match e {
                Expr::MethodCall(m)
                    if (m.method == "as_str" || m.method == "as_slice") && m.args.is_empty() =>
                {
                    Some(m.receiver.as_ref())
                }
                Expr::Reference(r) if r.mutability.is_none() => Some(r.expr.as_ref()),
                _ => None,
            };
            if let Some(Expr::Path(local)) = backing {
                if body.stmts.iter().any(|s|matches!(s,Stmt::Local(l) if matches!(&l.pat,Pat::Ident(x) if local.path.is_ident(&x.ident)))){
                    self.propose(7,Kind::Signature,"Return the owned local directly",vec![
                        (reference.span().byte_range(),owned.clone()),(e.span().byte_range(),self.text(local).to_owned())]);
                }
            }
        }
        let after = if optional {
            format!("({}).map(::std::borrow::ToOwned::to_owned)", self.text(e))
        } else {
            format!("({}).to_owned()", self.text(e))
        };
        self.propose(
            7,
            Kind::Owned,
            "Return an owned value",
            vec![
                (reference.span().byte_range(), owned),
                (e.span().byte_range(), after),
            ],
        );
        Some(())
    }

    fn capture_argument(&mut self, sig: &Signature, body: &Block) -> Option<()> {
        let Stmt::Expr(Expr::Call(call), None) = body.stmts.last()? else {
            return None;
        };
        // A tuple/newtype constructor can wrap the boxed closure.
        let mut call = call;
        loop {
            if call.args.len() != 1 || !contains(call, self.at) {
                return None;
            }
            let Expr::Path(p) = call.func.as_ref() else {
                return None;
            };
            let mut path = p.path.segments.iter().rev();
            if path.next()?.ident == "new" && path.next()?.ident == "Box" {
                break;
            }
            let Expr::Call(inner) = call.args.first()? else {
                return None;
            };
            call = inner;
        }
        let Expr::Closure(c) = call.args.first()? else {
            return None;
        };
        if c.asyncness.is_some() {
            return None;
        }
        let pins = list(&self.case["pins"]);
        for input in &sig.inputs {
            let syn::FnArg::Typed(a) = input else {
                continue;
            };
            let (Pat::Ident(p), Type::Reference(r)) = (a.pat.as_ref(), a.ty.as_ref()) else {
                continue;
            };
            if r.mutability.is_some()
                || !pins.iter().any(|pin| {
                    pin["file"] == self.file && position(pin).is_some_and(|at| contains(a, at))
                })
            {
                continue;
            }
            let name = &p.ident;
            let prefix = if c.capture.is_some() { "" } else { "move " };
            // Keep the callback's original &str interface for Pattern and
            // other generic APIs which do not coerce an owned String.
            let replacement = if matches!(r.elem.as_ref(),Type::Path(t) if t.path.is_ident("str")) {
                let body = c.body.span().byte_range();
                let head = &self.src[c.span().byte_range().start..body.start];
                format!("{{ let {name} = {name}.to_owned(); {prefix}{head}{{ let {name} = {name}.as_str(); {} }} }}", self.text(&c.body))
            } else {
                format!(
                    "{{ let {name} = {name}.to_owned(); {prefix}{} }}",
                    self.text(c)
                )
            };
            self.propose(
                7,
                Kind::Owned,
                "Capture owned data in the boxed closure",
                vec![(c.span().byte_range(), replacement)],
            );
        }
        Some(())
    }
}

impl<'ast> Visit<'ast> for Plans<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.function(&f.sig, &f.block);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.function(&f.sig, &f.block);
    }
    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(b) = &f.default {
            self.function(&f.sig, b);
        }
    }
    fn visit_block(&mut self, b: &'ast Block) {
        if contains(b, self.at) {
            match self.code {
                "E0499" | "E0502" => {
                    for pair in b.stmts.windows(2) {
                        if contains(&pair[1], self.at) {
                            self.split(pair);
                        }
                    }
                    self.entry(
                        &b.stmts,
                        self.body_start == Some(b.span().byte_range().start),
                    );
                }
                "E0373" | "E0521" => {
                    self.scope(b);
                }
                _ => {}
            }
        }
        syn::visit::visit_block(self, b);
    }
    fn visit_expr(&mut self, e: &'ast Expr) {
        if matches!(self.code, "E0382" | "E0507") {
            self.copy_move(e);
        }
        if matches!(self.code, "E0499" | "E0502") && contains(e, self.at) {
            self.split_expr(e);
        }
        syn::visit::visit_expr(self, e);
    }
}

#[derive(Default)]
struct RcPaths(Vec<(Range<usize>, String)>);
impl<'ast> Visit<'ast> for RcPaths {
    fn visit_path(&mut self, p: &'ast syn::Path) {
        let mut names = vec![];
        for part in &p.segments {
            names.push(part.ident.to_string());
            if part.ident == "Rc"
                && (names.len() == 1
                    || names == ["std", "rc", "Rc"]
                    || names == ["alloc", "rc", "Rc"])
            {
                let range = p.span().byte_range().start..part.ident.span().byte_range().end;
                self.0.push((range, "::std::sync::Arc".to_owned()));
            }
        }
        syn::visit::visit_path(self, p);
    }
}

// Ask for both elements in one checked call. It rejects duplicate or
// out-of-bounds indices at run time. The candidate must disclose that cost.
fn indexed(e: &Expr) -> Option<(&Expr, &Expr)> {
    match e {
        Expr::Reference(r) if r.mutability.is_some() => {
            let Expr::Index(i) = r.expr.as_ref() else {
                return None;
            };
            Some((&i.expr, &i.index))
        }
        Expr::MethodCall(m) if m.method == "unwrap" => {
            let Expr::MethodCall(g) = m.receiver.as_ref() else {
                return None;
            };
            (g.method == "get_mut").then_some((g.receiver.as_ref(), g.args.first()?))
        }
        _ => None,
    }
}
fn place(e: &Expr) -> bool {
    match e {
        Expr::Path(_) => true,
        Expr::Field(f) => place(&f.base),
        _ => false,
    }
}
impl Plans<'_> {
    fn disjoint(&self, a: &Expr, b: &Expr) -> Option<String> {
        let (base, i) = indexed(a)?;
        let (other, j) = indexed(b)?;
        if !place(base) || self.text(base) != self.text(other) || self.text(i) == self.text(j) {
            return None;
        }
        if !self.modern {
            // split_at_mut works on older Rust releases. Restrict its
            // repeated index reads to literals and simple usize bindings.
            if ![i, j]
                .iter()
                .all(|e| matches!(e, Expr::Path(_) | Expr::Lit(_)))
            {
                return None;
            }
            let (base, i, j) = (self.text(base), self.text(i), self.text(j));
            let (l, r) = ("lower_slice", "upper_slice");
            if [base, i, j]
                .iter()
                .any(|s| syntax::uses(s, l) || syntax::uses(s, r))
            {
                return None;
            }
            return Some(format!("if {i} < {j} {{ let ({l}, {r}) = {base}.split_at_mut({j}); [&mut {l}[{i}], &mut {r}[0]] }} else {{ let ({l}, {r}) = {base}.split_at_mut({i}); [&mut {r}[0], &mut {l}[{j}]] }}"));
        }
        Some(format!(
            "{}.get_disjoint_mut([{}, {}]).expect(\"distinct in-bounds indices\")",
            self.text(base),
            self.text(i),
            self.text(j)
        ))
    }

    fn split(&mut self, pair: &[Stmt]) -> Option<()> {
        let [Stmt::Local(a), Stmt::Local(b)] = pair else {
            return None;
        };
        let (Pat::Ident(l), Pat::Ident(r)) = (&a.pat, &b.pat) else {
            return None;
        };
        if !a.attrs.is_empty() || !b.attrs.is_empty() || l.ident == r.ident {
            return None;
        }
        let call = self.disjoint(&a.init.as_ref()?.expr, &b.init.as_ref()?.expr)?;
        let range = a.span().byte_range().start..b.span().byte_range().end;
        let replacement = format!("let [{}, {}] = {call};", self.text(l), self.text(r));
        self.replace_access(range, replacement);
        Some(())
    }
    fn split_expr(&mut self, e: &Expr) -> Option<()> {
        let (a, b, body) = match e {
            Expr::Tuple(t) if t.elems.len() == 2 => {
                (&t.elems[0], &t.elems[1], "(left, right)".to_owned())
            }
            Expr::Call(c) if c.args.len() == 2 && matches!(c.func.as_ref(), Expr::Path(_)) => (
                &c.args[0],
                &c.args[1],
                format!("{}(left, right)", self.text(&c.func)),
            ),
            _ => return None,
        };
        let call = self.disjoint(a, b)?;
        self.replace_access(
            e.span().byte_range(),
            format!("{{ let [left, right] = {call}; {body} }}"),
        );
        Some(())
    }
    fn replace_access(&mut self, range: Range<usize>, replacement: String) {
        if !has_comments(&self.src[range.clone()]) {
            self.propose(
                6,
                Kind::Disjoint,
                "Check both indices (panics on overlap or out of bounds)",
                vec![(range, replacement)],
            );
        }
    }
}

fn has_comments(s: &str) -> bool {
    s.contains("//") || s.contains("/*")
}

fn one_expr(block: &Block) -> Option<&Expr> {
    let [Stmt::Expr(e, _)] = block.stmts.as_slice() else {
        return None;
    };
    Some(e)
}
fn returned(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Return(r) => r.expr.as_deref(),
        _ => Some(e),
    }
}
fn hit_returns_lookup(pat: &Pat, body: &Expr) -> bool {
    let Pat::TupleStruct(some) = pat else {
        return false;
    };
    if !some.path.is_ident("Some") || some.elems.len() != 1 {
        return false;
    }
    let Pat::Ident(binding) = &some.elems[0] else {
        return false;
    };
    let body = if let Expr::Block(b) = body {
        one_expr(&b.block)
    } else {
        Some(body)
    };
    matches!(body.and_then(returned),Some(Expr::Path(p)) if p.path.is_ident(&binding.ident))
}
fn lookup(e: &Expr) -> Option<(&Expr, &Expr)> {
    match e {
        Expr::Reference(r) => lookup(&r.expr),
        Expr::Index(i) => Some((&i.expr, &i.index)),
        Expr::MethodCall(m) if m.method == "unwrap" || m.method == "expect" => lookup(&m.receiver),
        Expr::MethodCall(m) if m.method == "get" || m.method == "get_mut" => {
            Some((&m.receiver, m.args.first()?))
        }
        _ => None,
    }
}

fn key_base(e: &Expr) -> &Expr {
    match e {
        Expr::Reference(r) => key_base(&r.expr),
        Expr::MethodCall(m)
            if m.args.is_empty()
                && (m.method == "clone" || m.method == "to_owned" || m.method == "to_string") =>
        {
            key_base(&m.receiver)
        }
        _ => e,
    }
}

impl Plans<'_> {
    // Replace a complete lookup / insert / lookup sequence. A match with a
    // different miss key or extra branch effects must not lose those effects.
    fn entry(&mut self, stmts: &[Stmt], function_tail: bool) {
        for (i, s) in stmts.iter().enumerate() {
            let Stmt::Expr(e, _) = s else { continue };
            match e {
                Expr::If(test) => {
                    let Expr::Let(cond) = test.cond.as_ref() else {
                        continue;
                    };
                    let Some(hit) = one_expr(&test.then_branch) else {
                        continue;
                    };
                    if !hit_returns_lookup(&cond.pat, hit) {
                        continue;
                    }
                    if let Some((_, branch)) = &test.else_branch {
                        if let Expr::Block(miss) = branch.as_ref() {
                            self.combine(
                                &cond.expr,
                                &miss.block.stmts,
                                e.span().byte_range(),
                                matches!(hit, Expr::Return(_)),
                            );
                        }
                    } else if matches!(hit, Expr::Return(_)) && i + 3 == stmts.len() {
                        self.combine(
                            &cond.expr,
                            &stmts[i + 1..],
                            s.span().byte_range().start..stmts[i + 2].span().byte_range().end,
                            !function_tail,
                        );
                    }
                }
                Expr::Match(m)
                    if m.arms.len() == 2
                        && m.arms
                            .iter()
                            .all(|a| a.guard.is_none() && a.attrs.is_empty()) =>
                {
                    for (hit, miss) in [(&m.arms[0], &m.arms[1]), (&m.arms[1], &m.arms[0])] {
                        let Expr::Block(b) = miss.body.as_ref() else {
                            continue;
                        };
                        if hit_returns_lookup(&hit.pat, &hit.body) {
                            self.combine(&m.expr, &b.block.stmts, e.span().byte_range(), false);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn combine(
        &mut self,
        query: &Expr,
        miss: &[Stmt],
        range: Range<usize>,
        early: bool,
    ) -> Option<()> {
        let [Stmt::Expr(Expr::MethodCall(set), Some(_)), Stmt::Expr(end, _)] = miss else {
            return None;
        };
        if !contains(set, self.at) && !contains(end, self.at) {
            return None;
        }
        if set.method != "insert" || set.args.len() != 2 || has_comments(&self.src[range.clone()]) {
            return None;
        }
        let (map, q) = lookup(query)?;
        let (last, k) = lookup(returned(end)?)?;
        let key = &set.args[0];
        let val = &set.args[1];
        let base = key_base(key);
        if !place(map)
            || self.text(map) != self.text(last)
            || self.text(map) != self.text(&set.receiver)
            || !(place(base) || matches!(base, Expr::Lit(_)))
            || self.text(key_base(q)) != self.text(base)
            || self.text(key_base(k)) != self.text(base)
        {
            return None;
        }
        let value = self.text(val);
        if syntax::Control::expr(val) {
            return None;
        }
        let get = if matches!(val, Expr::Lit(_)) {
            format!("or_insert({value})")
        } else {
            format!("or_insert_with(|| {value})")
        };
        // An owned key often needed cloning solely for the final lookup.
        // Prefer consuming it when the miss branch no longer uses it.
        let key = match key {
            Expr::MethodCall(m)
                if m.method == "clone"
                    && !value
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|name| name == self.text(base)) =>
            {
                base
            }
            k => k,
        };
        let replacement = format!("{}.entry({}).{get}", self.text(map), self.text(key));
        let replacement = if early {
            format!("return {replacement};")
        } else {
            replacement
        };
        self.propose(
            6,
            Kind::Entry,
            "Use one map entry for lookup and insertion",
            vec![(range, replacement)],
        );
        Some(())
    }

    fn copy_move(&mut self, e: &Expr) -> Option<()> {
        let capture = matches!(e,Expr::Closure(c) if c.capture.is_some())
            || matches!(e,Expr::Async(a) if a.capture.is_some());
        if !capture && !place(e) {
            return None;
        }
        let start = e.span().start();
        let targeted = list(&self.case["pins"]).iter().any(|p| {
            let label = p["label"].as_str().unwrap_or_default();
            p["file"] == self.file
                && position(p) == Some((start.line, start.column + 1))
                && (label.contains("moved") || label.contains("previous iteration"))
        });
        if !targeted {
            return None;
        }
        let variable = self.case["title"].as_str()?.split('`').nth(1)?;
        let text = self.text(e);
        if capture && syn::parse_str::<syn::Ident>(variable).is_ok() {
            let at = e.span().byte_range().start;
            let prefix = self.src[..at].rsplit('\n').next().unwrap_or("");
            let outer = &prefix[..prefix.len() - prefix.trim_start().len()];
            let mut range = e.span().byte_range();
            let clone = if !outer.is_empty() {
                let step = if outer.contains('\t') { "\t" } else { "    " };
                let nl = if self.src.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let inner = format!("{nl}{outer}{step}");
                let body = syntax::indent_expression(text, step);
                let mut block = format!(
                    "{{{inner}let {variable} = {variable}.clone();{inner}{body}{nl}{outer}}}"
                );
                // A short task may have fitted on one line. Keep the await
                // chain aligned with the call when it now spans a block.
                if self.src[range.end..].starts_with(").await") {
                    range.end += 1;
                    block.push(')');
                    block.push_str(nl);
                    block.push_str(outer);
                }
                block
            } else {
                format!("{{ let {variable} = {variable}.clone(); {text} }}")
            };
            self.propose(
                7,
                Kind::Clone,
                "Clone before transferring ownership to the closure",
                vec![(range, clone)],
            );
        } else if !capture
            && self.code == "E0382"
            && text == variable
            && self.case["rendered"].as_str()?.contains("loop")
            && !self.case["rendered"]
                .as_str()?
                .contains("moved into closure")
        {
            self.propose(
                7,
                Kind::Clone,
                if list(&self.case["pins"])
                    .iter()
                    .any(|p| name(&p["label"]).contains("previous iteration"))
                {
                    "Clone the moved value on each iteration"
                } else {
                    "Clone the collection before iterating"
                },
                vec![(e.span().byte_range(), format!("{text}.clone()"))],
            );
        }
        Some(())
    }

    // Only direct thread spawns at the same block level can share a scope.
    // Keep earlier declarations outside the scope so the borrowed locals
    // outlive all handles. Skip control flow that could cross the new closure.
    fn scope(&mut self, b: &Block) -> Option<()> {
        let mut calls = vec![];
        for stmt in &b.stmts {
            let mut expr = match stmt {
                Stmt::Local(l) => match &l.init {
                    Some(init) => init.expr.as_ref(),
                    None => continue,
                },
                Stmt::Expr(e, _) => e,
                _ => continue,
            };
            while let Expr::MethodCall(m) = expr {
                expr = &m.receiver;
            }
            let Expr::Call(call) = expr else { continue };
            let Expr::Path(p) = call.func.as_ref() else {
                continue;
            };
            let name = self.text(p).trim_start_matches("::");
            if matches!(name, "std::thread::spawn" | "thread::spawn")
                || (name == "spawn" && self.src.contains("use std::thread::spawn"))
            {
                calls.push((stmt, call));
            }
        }
        if !calls.iter().any(|(_, call)| contains(*call, self.at)) {
            return None;
        }
        let range =
            calls.first()?.0.span().byte_range().start..b.stmts.last()?.span().byte_range().end;
        let stmts = &b.stmts[b
            .stmts
            .iter()
            .position(|s| s.span().byte_range().start == range.start)?..];
        if syntax::Control::stmts(stmts) {
            return None;
        }
        let var = ["scope", "thread_scope", "s"]
            .into_iter()
            .find(|var| !syntax::uses(&self.src[range.clone()], var))?;
        let mut edits = vec![];
        let mut outer = "::std::thread::scope";
        if syntax::import(self.src, "std::thread").is_some() {
            outer = "thread::scope";
        } else if let Some(import) = syntax::import(self.src, "std::thread::spawn") {
            if !syntax::uses(&self.src[..import.start], "spawn")
                && !syntax::uses(&self.src[import.end..range.start], "spawn")
                && !syntax::uses(&self.src[range.end..], "spawn")
            {
                edits.push((import, "use std::thread;".to_owned()));
                outer = "thread::scope";
            }
        }
        // Insert padding *before* changing callee lengths. Original byte
        // positions remain valid as we walk the replacements backwards.
        let mut rest = self.src[range.clone()].to_owned();
        let prefix = self.src[..range.start].rsplit('\n').next()?;
        let indent = if prefix.contains('\t') { "\t" } else { "    " };
        let line = if self.src.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        for stmt in stmts.iter().rev() {
            let start = stmt.span().byte_range().start;
            if let Some((_, call)) = calls
                .iter()
                .find(|(s, _)| s.span().byte_range().start == start)
            {
                let r = call.func.span().byte_range();
                rest.replace_range(
                    r.start - range.start..r.end - range.start,
                    &format!("{var}.spawn"),
                );
            }
            if self.src[..start].rsplit('\n').next()?.trim().is_empty() {
                rest.insert_str(start - range.start, indent);
            }
        }
        let replacement = if prefix.trim().is_empty() {
            format!("{outer}(|{var}| {{{line}{prefix}{rest}{line}{prefix}}})")
        } else {
            format!("{outer}(|{var}| {{ {rest} }})")
        };
        edits.push((range, replacement));
        self.propose(
            8,
            Kind::ThreadScope,
            "Join the threads within the borrow's scope",
            edits,
        );
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn propose(src: &str, code: &str, needle: &str, detail: &str) -> Option<String> {
        let start = src.find(needle).unwrap();
        let col = src[..start].chars().count() + 1;
        let case = json!({"kind":if detail.contains("Send") {"send"}else{""},"title":detail,"rendered":detail,"pins":[{"file":"unit.rs","primary":true,"label":detail,"line":1,"col":col}]});
        let mut out = vec![];
        Plans {
            modern: true,
            body_start: None,
            src: &Source::from(src),
            file: "unit.rs",
            case: &case,
            code,
            at: (1, col),
            out: &mut out,
        }
        .visit_file(&syntax::parse(src).unwrap());
        out.first()
            .map(|plan| plan.changes().unwrap().remove("unit.rs").unwrap())
    }

    #[test]
    fn lazy_entry_preserves_key_and_value() {
        let src =
            "fn f() { if let Some(v)=x.get(&k){return v;} x.insert(k.clone(),work()); &x[&k] }";
        let result = propose(src, "E0502", "x.insert", "").unwrap();
        assert!(result.contains("entry(k).or_insert_with(|| work())"));
        for changed in [
            src.replace("x[&k]", "x[&other]"),
            src.replace("k.clone()", "next()"),
            src.replace("work()", "work()?"),
        ] {
            assert!(propose(&changed, "E0502", "x.insert", "").is_none());
        }
    }

    #[test]
    fn distinct_indices_require_a_single_place() {
        let src = "fn f(){ let β=&mut bag.fields[x]; let α=&mut bag.fields[y]; }";
        let result = propose(src, "E0499", "&mut bag.fields[y]", "").unwrap();
        assert!(result.contains("[β, α] = bag.fields.get_disjoint_mut([x, y])"));
        let alias = src.replace("[y]", "[x]");
        assert!(propose(&alias, "E0499", "let α", "").is_none());
    }

    #[test]
    fn return_only_changes_direct_or_optional_references() {
        let src = "fn f()->Option<&str> { lock.read().unwrap().get() }";
        let result = propose(src, "E0515", "lock", "").unwrap();
        assert!(result.contains("Option<String>"));
        assert!(result.contains("ToOwned::to_owned"));
        assert!(propose(&src.replace("Option", "TextView"), "E0515", "lock", "").is_none());
    }

    #[test]
    fn indent_nested_capture_preserves_literal_continuations_and_line_endings() {
        let code = r##"async move {
    let π = 3;
    show!(
        r#"café
    原文
"#,
        "a
  b"
    );
    send(π)
}"##;
        let wanted = r##"async move {
        let π = 3;
        show!(
            r#"café
    原文
"#,
            "a
  b"
        );
        send(π)
    }"##;
        for newline in ["\n", "\r\n"] {
            let code = code.replace('\n', newline);
            assert_eq!(
                syntax::indent_expression(&code, "    "),
                wanted.replace('\n', newline)
            );
        }
    }

    #[test]
    fn captures_are_cloned_before_the_move() {
        let src = "fn f(){ consume(move || drop(name)); }";
        let result = propose(
            src,
            "E0382",
            "move ||",
            "value moved into closure here: `name`",
        )
        .unwrap();
        assert!(result.contains("let name = name.clone(); move ||"));
        let src = "fn f(){ create(Rc::new(1)) } fn g(){ create(Rc::new(2)) }";
        let result = propose(src, "", "create(", "Rc<usize> is not Send").unwrap();
        assert!(result.contains("::std::sync::Arc::new(1)"));
        assert!(result.contains("Rc::new(2)"));
    }

    #[test]
    fn scope_keeps_borrowed_local_outside() {
        let src = "fn f(){ let path=load(); std::thread::spawn(|| read(&path)).join().unwrap() }";
        let result = propose(src, "E0373", "||", "").unwrap();
        assert!(result.contains("let path=load(); ::std::thread::scope"));
        assert!(result.contains(".spawn(|| read(&path)).join()"));
        assert!(propose(
            &src.replace("std::thread", "tokio::task"),
            "E0373",
            "||",
            ""
        )
        .is_none());
    }
}
