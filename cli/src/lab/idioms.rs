//! Complete statement shapes only. Preserve the receiver, the tested
//! condition and evaluation count. Ask Cargo to confirm every replacement.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Block, Expr, Pat, Stmt};

fn position(p: &Value) -> Option<usize> {
    p["byte_start"].as_u64().map(|n| n as usize)
}
fn covers(node: &impl Spanned, at: usize) -> bool {
    node.span().byte_range().contains(&at)
}
fn plain(expr: &Expr) -> bool {
    match expr {
        Expr::Path(_) => true,
        Expr::Field(f) => plain(&f.base),
        _ => false,
    }
}
fn one(stmts: &[Stmt]) -> Option<&Expr> {
    let [Stmt::Expr(e, _)] = stmts else {
        return None;
    };
    Some(e)
}
fn immediate_return(e: &Expr) -> Option<&Expr> {
    let Expr::Return(r) = e else { return None };
    r.expr.as_deref()
}

pub(super) fn generate(ctx: &mut Lab<'_>, case: &Value, out: &mut Vec<Candidate>) -> Option<()> {
    let code = name(&case["code"]);
    let pins = list(&case["pins"]);
    let guard = if case["kind"] == "send" {
        Some(
            pins.iter()
                .find(|p| p["role"] == "capture" && name(&p["label"]).contains("Guard"))?,
        )
    } else {
        None
    };
    if guard.is_none() && !matches!(code, "E0499" | "E0502" | "E0506") {
        return None;
    }
    let pin = guard.unwrap_or_else(|| primary(case));
    let file = pin["file"].as_str()?;
    let src = ctx.original(file)?;
    let at = position(pin)?;
    let suspension = guard
        .and_then(|_| {
            pins.iter()
                .find(|p| p["role"] == "await" && p["file"] == file)
        })
        .and_then(position);
    let mut visit = Idioms {
        file,
        src: &src,
        at,
        suspension,
        out,
    };
    visit.visit_file(ctx.trees.get(&src)?.as_ref());
    Some(())
}
struct Idioms<'a> {
    file: &'a str,
    src: &'a Source,
    at: usize,
    suspension: Option<usize>,
    out: &'a mut Vec<Candidate>,
}
impl<'a> Visit<'a> for Idioms<'_> {
    fn visit_block(&mut self, block: &'a Block) {
        if !block
            .brace_token
            .span
            .join()
            .byte_range()
            .contains(&self.at)
        {
            return;
        }
        if let Some(at) = self.suspension {
            self.guard(block, at);
        } else {
            for w in block.stmts.windows(2) {
                if covers(&w[1], self.at) {
                    self.halves(w);
                }
            }
            for w in block.stmts.windows(3) {
                if covers(&w[1], self.at) {
                    self.initialize(w);
                }
            }
        }
        syn::visit::visit_block(self, block);
    }
    fn visit_expr_for_loop(&mut self, expr: &'a syn::ExprForLoop) {
        if covers(expr, self.at) && self.suspension.is_none() {
            self.retain(expr);
            self.first_item(expr);
        }
        syn::visit::visit_expr_for_loop(self, expr);
    }
}

fn half(e: &Expr) -> Option<(&Expr, &Expr, bool, bool)> {
    let Expr::Reference(r) = e else { return None };
    let Expr::Index(i) = r.expr.as_ref() else {
        return None;
    };
    let Expr::Range(slice) = i.index.as_ref() else {
        return None;
    };
    if !matches!(slice.limits, syn::RangeLimits::HalfOpen(_)) || !plain(&i.expr) {
        return None;
    }
    let (mid, left) = match (slice.start.as_deref(), slice.end.as_deref()) {
        (None, Some(end)) => (end, true),
        (Some(start), None) => (start, false),
        _ => return None,
    };
    (plain(mid) || matches!(mid, Expr::Lit(_))).then_some((
        &i.expr,
        mid,
        left,
        r.mutability.is_some(),
    ))
}

impl Idioms<'_> {
    fn text(&self, node: &impl Spanned) -> &str {
        &self.src[node.span().byte_range()]
    }
    fn emit(&mut self, kind: Kind, title: &str, range: Range<usize>, after: &str) -> Option<()> {
        let text = self.src.get(range.clone())?;
        if text.contains("//") || text.contains("/*") || text.contains("#[") {
            return None;
        }
        self.out
            .push(Candidate::one(kind, title, edit(self.file, self.src, range, after)?).family(6));
        Some(())
    }
    fn halves(&mut self, w: &[Stmt]) -> Option<()> {
        let [Stmt::Local(a), Stmt::Local(b)] = w else {
            return None;
        };
        let (Pat::Ident(x), Pat::Ident(y)) = (&a.pat, &b.pat) else {
            return None;
        };
        if x.ident == y.ident || x.by_ref.is_some() || y.by_ref.is_some() {
            return None;
        }
        let (base, i, left, m1) = half(&a.init.as_ref()?.expr)?;
        let (second, j, other, m2) = half(&b.init.as_ref()?.expr)?;
        if left == other
            || !(m1 || m2)
            || self.text(base) != self.text(second)
            || self.text(i) != self.text(j)
        {
            return None;
        }
        let (l, r) = if left { (x, y) } else { (y, x) };
        let after = format!(
            "let ({}, {}) = {}.split_at_mut({});",
            self.text(l),
            self.text(r),
            self.text(base),
            self.text(i)
        );
        self.emit(
            Kind::Split,
            "Split the slice at the shared boundary",
            a.span().byte_range().start..b.span().byte_range().end,
            &after,
        )
    }
    fn retain(&mut self, expr: &syn::ExprForLoop) -> Option<()> {
        let Pat::Ident(key) = expr.pat.as_ref() else {
            return None;
        };
        let Expr::MethodCall(keys) = expr.expr.as_ref() else {
            return None;
        };
        if keys.method != "keys"
            || !keys.args.is_empty()
            || !plain(&keys.receiver)
            || expr.label.is_some()
        {
            return None;
        }
        let Expr::If(test) = one(&expr.body.stmts)? else {
            return None;
        };
        if test.else_branch.is_some()
            || syntax::Control::expr(&test.cond)
            || matches!(test.cond.as_ref(), Expr::Let(_))
        {
            return None;
        }
        let Expr::MethodCall(removal) = one(&test.then_branch.stmts)? else {
            return None;
        };
        if removal.method != "remove"
            || removal.args.len() != 1
            || !covers(removal, self.at)
            || self.text(&keys.receiver) != self.text(&removal.receiver)
            || !matches!(removal.args.first(),Some(Expr::Path(p)) if p.path.is_ident(&key.ident))
        {
            return None;
        }
        let after = format!(
            "{}.retain(|{}, _| !({}));",
            self.text(&keys.receiver),
            key.ident,
            self.text(&test.cond)
        );
        self.emit(
            Kind::Retain,
            "Remove matching entries with retain",
            expr.span().byte_range(),
            &after,
        )
    }
    fn initialize(&mut self, w: &[Stmt]) -> Option<()> {
        // if let Some(v)=slot.as_ref(){return v;} *slot=Some(f()); slot.as_ref().unwrap()
        let [Stmt::Expr(Expr::If(test), _), Stmt::Expr(Expr::Assign(set), Some(_)), Stmt::Expr(end, semi)] =
            w
        else {
            return None;
        };
        if test.else_branch.is_some() {
            return None;
        }
        let Expr::Let(hit) = test.cond.as_ref() else {
            return None;
        };
        let Pat::TupleStruct(some) = hit.pat.as_ref() else {
            return None;
        };
        let Pat::Ident(id) = some.elems.first()? else {
            return None;
        };
        if !some.path.is_ident("Some")
            || some.elems.len() != 1
            || !matches!(immediate_return(one(&test.then_branch.stmts)?)?,Expr::Path(p) if p.path.is_ident(&id.ident))
        {
            return None;
        }
        let Expr::Call(new) = set.right.as_ref() else {
            return None;
        };
        if !matches!(new.func.as_ref(),Expr::Path(p) if p.path.is_ident("Some"))
            || new.args.len() != 1
        {
            return None;
        }
        let rhs = new.args.first()?;
        if syntax::Control::expr(rhs) {
            return None;
        }
        let slot = match set.left.as_ref() {
            Expr::Unary(d) if matches!(d.op, syn::UnOp::Deref(_)) => d.expr.as_ref(),
            base => base,
        };
        if !plain(slot) {
            return None;
        }
        let lookup = |expr: &Expr| match expr {
            Expr::MethodCall(m)
                if matches!(
                    m.method.to_string().as_str(),
                    "as_ref" | "as_mut" | "as_deref" | "as_deref_mut"
                ) && m.args.is_empty() =>
            {
                self.text(&m.receiver) == self.text(slot)
            }
            Expr::Reference(r) => self.text(&r.expr) == self.text(&set.left),
            _ => false,
        };
        let tail = immediate_return(end);
        let Expr::MethodCall(unwrap) = tail.unwrap_or(end) else {
            return None;
        };
        if unwrap.method != "unwrap"
            || !lookup(&unwrap.receiver)
            || !lookup(&hit.expr)
            || (tail.is_none() && semi.is_some())
        {
            return None;
        }
        let mut after = format!(
            "{}.get_or_insert_with(|| {})",
            self.text(slot),
            self.text(rhs)
        );
        if tail.is_some() {
            after = format!("return {after};");
        }
        self.emit(
            Kind::Initialize,
            "Initialize the missing value once",
            w[0].span().byte_range().start..w[2].span().byte_range().end,
            &after,
        )
    }
    fn guard(&mut self, b: &Block, at: usize) -> Option<()> {
        let i = b.stmts.iter().position(|s| covers(s, self.at))?;
        let j = b.stmts.iter().position(|s| covers(s, at))?;
        if i >= j {
            return None;
        }
        let Stmt::Local(local) = &b.stmts[i] else {
            return None;
        };
        let Pat::Ident(id) = &local.pat else {
            return None;
        };
        if !covers(id, self.at) || syntax::Control::stmts(&b.stmts[i..j]) {
            return None;
        }
        let start = local.span().byte_range().start;
        let end = b.stmts[j - 1].span().byte_range().end;
        let next = b.stmts[j].span().byte_range().start;
        if syntax::uses(
            &self.src[next..b.span().byte_range().end],
            &id.ident.to_string(),
        ) || !self.src[end..next].trim().is_empty()
        {
            return None;
        }
        let after = syntax::block(self.src, &b.stmts[i..j], self.src[start..end].to_owned());
        self.emit(
            Kind::Scope,
            "Release the guard before awaiting",
            start..end,
            &after,
        )
    }
}

impl Idioms<'_> {
    fn first_item(&mut self, expr: &syn::ExprForLoop) -> Option<()> {
        let Expr::MethodCall(limit) = expr.expr.as_ref() else {
            return None;
        };
        let Expr::MethodCall(iter) = limit.receiver.as_ref() else {
            return None;
        };
        let Pat::Ident(binding) = expr.pat.as_ref() else {
            return None;
        };
        if expr.label.is_some()
            || !expr.attrs.is_empty()
            || binding.mutability.is_some()
            || binding.by_ref.is_some()
            || binding.subpat.is_some()
            || syntax::Control::stmts(&expr.body.stmts)
            || limit.method != "take"
            || limit.args.len() != 1
            || self.text(limit.args.first()?) != "1"
            || iter.method != "iter"
            || !iter.args.is_empty()
            || !plain(&iter.receiver)
            || !covers(&expr.body, self.at)
        {
            return None;
        }
        let header = expr.span().byte_range().start..expr.body.span().byte_range().start;
        let after = format!(
            "if let Some(ref {}) = {}.first().copied() ",
            binding.ident,
            self.text(&iter.receiver)
        );
        self.emit(
            Kind::Snapshot,
            "Copy the first item before changing the collection",
            header,
            &after,
        )
    }
}
