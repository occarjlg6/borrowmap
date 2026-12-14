//! Prefer an existing reference, or give the value behind it the required
//! scope. Only consider syntax at rustc's reported origin and conflict.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Block, Expr, Pat, Stmt};

fn covers(node: &impl Spanned, at: usize) -> bool {
    node.span().byte_range().contains(&at)
}

pub(super) fn generate(ctx: &mut Lab<'_>, case: &Value, out: &mut Vec<Candidate>) -> Option<()> {
    let code = name(&case["code"]);
    if !matches!(
        code,
        "E0499" | "E0502" | "E0503" | "E0716" | "E0597" | "E0521"
    ) {
        return None;
    }
    let conflict = primary(case);
    let at = conflict["byte_start"].as_u64()? as usize;
    let file = conflict["file"].as_str()?;
    let src = ctx.original(file)?;
    let ast = syntax::parse(&src).ok()?;
    let mut scan = References {
        code,
        at,
        file,
        src: &src,
        case,
        out,
    };
    scan.visit_file(&ast);
    Some(())
}

struct References<'a> {
    code: &'a str,
    at: usize,
    file: &'a str,
    src: &'a Source,
    case: &'a Value,
    out: &'a mut Vec<Candidate>,
}
impl<'a> Visit<'a> for References<'_> {
    fn visit_block(&mut self, b: &'a Block) {
        let Some(i) = b.stmts.iter().position(|stmt| covers(stmt, self.at)) else {
            return;
        };
        if matches!(self.code, "E0499" | "E0502") {
            self.argument(&b.stmts[i]);
            if self.code == "E0499" {
                self.materialize_read(&b.stmts[i..]);
            }
        }
        match self.code {
            "E0521" => {
                self.captured_element(&b.stmts[i]);
            }
            "E0597" if i > 0 => {
                self.box_value(&b.stmts[i - 1], &b.stmts[i]);
            }
            "E0716" => {
                self.fallback(&b.stmts[i]);
            }
            "E0499" | "E0503" if i > 0 => {
                self.reborrow(&b.stmts[i - 1], &b.stmts[i]);
                self.lookup(&b.stmts[i - 1], &b.stmts[i]);
            }
            _ => {}
        }
        syn::visit::visit_block(self, b);
    }
    fn visit_expr_if(&mut self, e: &'a syn::ExprIf) {
        if self.code == "E0499" && covers(e, self.at) {
            self.take_option(e);
        }
        syn::visit::visit_expr_if(self, e);
    }
    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        if self.code == "E0502" && covers(call, self.at) {
            self.callback(call);
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

impl References<'_> {
    fn text(&self, n: &impl Spanned) -> &str {
        &self.src[n.span().byte_range()]
    }
    fn origins(&self) -> impl Iterator<Item = usize> + '_ {
        list(&self.case["pins"])
            .iter()
            .filter(|p| p["file"] == self.file && p["role"] == "origin")
            .filter_map(|p| p["byte_start"].as_u64().map(|n| n as usize))
    }
    fn propose(&mut self, kind: Kind, title: &str, changes: &[(Range<usize>, &str)]) -> Option<()> {
        let mut edits = changes
            .iter()
            .map(|(r, s)| edit(self.file, self.src, r.clone(), s));
        let mut c = Candidate::one(kind, title, edits.next()??).family(6);
        for e in edits {
            c.edits.push(e?);
        }
        self.out.push(c);
        Some(())
    }

    fn fallback(&mut self, stmt: &Stmt) -> Option<()> {
        let Stmt::Local(l) = stmt else { return None };
        let Expr::MethodCall(call) = &*l.init.as_ref()?.expr else {
            return None;
        };
        let arg = call.args.first()?;
        let Expr::Reference(r) = arg else { return None };
        if !l.attrs.is_empty()
            || call.method != "unwrap_or"
            || call.args.len() != 1
            || r.mutability.is_some()
            || !covers(&r.expr, self.at)
            || syntax::Control::expr(&r.expr)
        {
            return None;
        }
        let plain = |expr: &Expr| matches!(expr, Expr::Path(_) | Expr::Field(_));
        if !(plain(&call.receiver)
            || matches!(&*call.receiver, Expr::MethodCall(m)
            if plain(&m.receiver) && m.args.is_empty() && matches!(m.method.to_string().as_str(),"as_ref" | "as_deref")))
        {
            return None;
        }
        let binding = ["fallback", "fallback_value", "default_value"]
            .into_iter()
            .find(|id| !syntax::uses(self.src, id))?;
        let pos = l.span().byte_range().start;
        let intro = format!(
            "let {binding} = {};{}",
            self.text(&r.expr),
            local::indent(self.src, pos)
        );
        self.propose(
            Kind::Temporary,
            "Keep the fallback alive in a local binding",
            &[(pos..pos, &intro), (r.expr.span().byte_range(), binding)],
        )
    }

    // Only the compiler-identified field use is replaced. This also handles a
    // use in a format argument without searching a macro's string literals.
    fn callback(&mut self, call: &syn::ExprMethodCall) -> Option<()> {
        if self.text(&call.receiver) != "self" || call.args.len() != 1 {
            return None;
        }
        let Expr::Closure(f) = call.args.first()? else {
            return None;
        };
        let Pat::Ident(p) = f.inputs.first()? else {
            return None;
        };
        let arg = p.ident.to_string();
        if f.inputs.len() != 1
            || p.subpat.is_some()
            || p.by_ref.is_some()
            || syntax::uses(self.text(&f.body), &arg)
        {
            return None;
        }
        let at = self.origins().find(|&n| {
            covers(&f.body, n) && self.src.get(n..).is_some_and(|s| s.starts_with("self."))
        })?;
        self.propose(
            Kind::Reuse,
            "Use the callback argument instead of capturing self",
            &[(at..at + 4, &arg)],
        )
    }

    fn reborrow(&mut self, prev: &Stmt, stmt: &Stmt) -> Option<()> {
        let Stmt::Local(l) = prev else { return None };
        let Pat::Ident(binding) = &l.pat else {
            return None;
        };
        let Expr::Reference(r) = &*l.init.as_ref()?.expr else {
            return None;
        };
        let Expr::Unary(u) = &*r.expr else {
            return None;
        };
        let Expr::Path(path) = &*u.expr else {
            return None;
        };
        if r.mutability.is_none()
            || !matches!(u.op, syn::UnOp::Deref(_))
            || binding.subpat.is_some()
            || binding.by_ref.is_some()
            || !self.origins().any(|at| covers(r, at))
        {
            return None;
        }
        let from = path.path.get_ident()?;
        let to = binding.ident.to_string();
        let range = if primary(self.case)["macro_call"] == true {
            // One direct macro argument on the borrowed receiver. Never
            // alter the macro definition or a token inside a format string.
            let Stmt::Expr(Expr::MethodCall(call), _) = stmt else {
                return None;
            };
            if self.text(&call.receiver) != to || call.args.len() != 1 {
                return None;
            }
            let Expr::Macro(m) = call.args.first()? else {
                return None;
            };
            if !covers(m, self.at) {
                return None;
            }
            let id: syn::Ident = m
                .mac
                .parse_body_with(<syn::Ident as syn::ext::IdentExt>::parse_any)
                .ok()?;
            if id != *from {
                return None;
            }
            id.span().byte_range()
        } else {
            let Stmt::Expr(Expr::If(condition), _) = stmt else {
                return None;
            };
            let Expr::Block(other) = &*condition.else_branch.as_ref()?.1 else {
                return None;
            };
            let [Stmt::Expr(Expr::Path(p), None)] = &other.block.stmts[..] else {
                return None;
            };
            if !p.path.is_ident(from)
                || !covers(p, self.at)
                || !syntax::uses(self.text(&condition.then_branch), &to)
            {
                return None;
            }
            p.span().byte_range()
        };
        self.propose(
            Kind::Reuse,
            "Use the existing mutable reborrow",
            &[(range, &to)],
        )
    }

    // A loop returning a mutable element can tie the whole iteration to the
    // output lifetime. Search immutably, then borrow the selected index.
    fn lookup(&mut self, prev: &Stmt, stmt: &Stmt) -> Option<()> {
        let Stmt::Expr(Expr::ForLoop(f), _) = prev else {
            return None;
        };
        let Stmt::Expr(Expr::Reference(ret), None) = stmt else {
            return None;
        };
        let Expr::Index(end) = &*ret.expr else {
            return None;
        };
        let Expr::MethodCall(en) = &*f.expr else {
            return None;
        };
        let Expr::MethodCall(it) = &*en.receiver else {
            return None;
        };
        let Expr::Path(seq) = &*it.receiver else {
            return None;
        };
        let collection = seq.path.get_ident()?;
        if ret.mutability.is_none()
            || collection != self.text(&end.expr)
            || en.method != "enumerate"
            || it.method != "iter_mut"
            || !en.args.is_empty()
            || !it.args.is_empty()
            || !self.origins().any(|at| covers(it, at))
        {
            return None;
        }
        let Pat::Tuple(pair) = &*f.pat else {
            return None;
        };
        let (Pat::Ident(idx), Pat::Ident(item)) = (pair.elems.first()?, pair.elems.last()?) else {
            return None;
        };
        if pair.elems.len() != 2 || idx.mutability.is_some() || item.mutability.is_some() {
            return None;
        }
        let Stmt::Local(l) = f.body.stmts.first()? else {
            return None;
        };
        let init = l.init.as_ref()?;
        let Expr::Block(alt) = &*init.diverge.as_ref()?.1 else {
            return None;
        };
        let [Stmt::Expr(Expr::Return(r), _)] = &alt.block.stmts[..] else {
            return None;
        };
        let val = r.expr.as_ref()?;
        if item.ident != self.text(&init.expr)
            || item.ident != self.text(val)
            || !self.origins().any(|pos| covers(val, pos))
        {
            return None;
        }
        let lookup = format!("&mut {collection}[{}]", idx.ident);
        self.propose(
            Kind::Lookup,
            "Search by shared reference and borrow the result by index",
            &[
                (it.method.span().byte_range(), "iter"),
                (val.span().byte_range(), &lookup),
            ],
        )
    }
}

impl References<'_> {
    // Only the entire expression of a statement is unconditionally
    // evaluated. Never move an argument out of a branch, &&, loop or guard.
    // A closure escaping into a 'static API needs the element, not
    // necessarily the slice. Do not lift arbitrary code out of the callback.
    fn captured_element(&mut self, stmt: &Stmt) -> Option<()> {
        let call = match stmt {
            Stmt::Expr(Expr::Call(c), _) => c,
            Stmt::Local(l) if l.attrs.is_empty() => {
                let Expr::Call(c) = l.init.as_ref()?.expr.as_ref() else {
                    return None;
                };
                c
            }
            _ => return None,
        };
        if !call.attrs.is_empty()
            || call.args.len() != 1
            || !matches!(call.func.as_ref(), Expr::Path(_))
        {
            return None;
        }
        let Expr::Closure(f) = call.args.first()? else {
            return None;
        };
        if !f.inputs.is_empty() || f.capture.is_none() || f.asyncness.is_some() {
            return None;
        }
        let value = match f.body.as_ref() {
            Expr::Call(c) if c.args.len() == 1 && matches!(c.func.as_ref(), Expr::Path(_)) => {
                c.args.first()?
            }
            value => value,
        };
        let Expr::Index(index) = value else {
            return None;
        };
        if !matches!(index.index.as_ref(), Expr::Lit(_))
            || !matches!(index.expr.as_ref(), Expr::Path(_))
        {
            return None;
        }
        self.extract(
            stmt,
            &[value],
            "element",
            Kind::EarlyRead,
            "Capture the indexed value before creating the closure",
        )
    }

    // A second method borrow can overlap a read of the first resource,
    // such as cache.insert(key, items.len()-1). Only collapse a repeated
    // read when the very next expression is the identical tail value.
    fn materialize_read(&mut self, stmts: &[Stmt]) -> Option<()> {
        let [stmt @ Stmt::Expr(Expr::MethodCall(call), Some(_)), rest @ ..] = stmts else {
            return None;
        };
        if !covers(&call.receiver, self.at) || call.args.len() > 2 || !call.attrs.is_empty() {
            return None;
        }
        let arg = call.args.last()?;
        let read = match arg {
            Expr::Binary(b)
                if matches!(b.op, syn::BinOp::Sub(_) | syn::BinOp::Add(_))
                    && matches!(b.right.as_ref(), Expr::Lit(_)) =>
            {
                b.left.as_ref()
            }
            e => e,
        };
        let Expr::MethodCall(m) = read else {
            return None;
        };
        if m.method != "len"
            || !m.args.is_empty()
            || !matches!(m.receiver.as_ref(), Expr::Path(_))
            || !list(&self.case["pins"]).iter().any(|p| {
                p["file"] == self.file
                    && p["role"] == "last_use"
                    && p["byte_start"]
                        .as_u64()
                        .is_some_and(|n| covers(&m.receiver, n as usize))
            })
        {
            return None;
        }
        let mut reads = vec![arg];
        if let [Stmt::Expr(tail, None)] = rest {
            if self.text(tail) == self.text(arg) {
                reads.push(tail);
            }
        }
        self.extract(
            stmt,
            &reads,
            "size",
            Kind::EarlyRead,
            "Save the length calculation before borrowing again",
        )
    }

    fn argument(&mut self, stmt: &Stmt) -> Option<()> {
        let mut expr = match stmt {
            Stmt::Local(l) if l.attrs.is_empty() => &*l.init.as_ref()?.expr,
            Stmt::Expr(e, _) => e,
            _ => return None,
        };
        let (value, preferred, kind, title) = loop {
            match expr {
                Expr::Binary(b)
                    if matches!(
                        b.op,
                        syn::BinOp::AddAssign(_)
                            | syn::BinOp::SubAssign(_)
                            | syn::BinOp::MulAssign(_)
                            | syn::BinOp::DivAssign(_)
                            | syn::BinOp::RemAssign(_)
                            | syn::BinOp::BitXorAssign(_)
                            | syn::BinOp::BitAndAssign(_)
                            | syn::BinOp::BitOrAssign(_)
                            | syn::BinOp::ShlAssign(_)
                            | syn::BinOp::ShrAssign(_)
                    ) =>
                {
                    let (Expr::Index(lhs), Expr::Index(rhs)) = (b.left.as_ref(), b.right.as_ref())
                    else {
                        return None;
                    };
                    if !covers(rhs, self.at)
                        || !self.origins().any(|at| covers(lhs, at))
                        || !matches!(lhs.expr.as_ref(), Expr::Path(_))
                        || self.text(&lhs.expr) != self.text(&rhs.expr)
                        || !matches!(lhs.index.as_ref(), Expr::Lit(_) | Expr::Path(_))
                        || !matches!(rhs.index.as_ref(), Expr::Lit(_) | Expr::Path(_))
                    {
                        return None;
                    }
                    break (
                        b.right.as_ref(),
                        "operand",
                        Kind::EarlyRead,
                        "Read the right operand before updating the collection",
                    );
                }
                Expr::Assign(a)
                    if matches!(a.right.as_ref(), Expr::Lit(_) | Expr::Path(_))
                        || matches!(a.right.as_ref(),Expr::Unary(u) if matches!(u.op,syn::UnOp::Neg(_))
                        && matches!(u.expr.as_ref(),Expr::Lit(_))) =>
                {
                    let Expr::Index(index) = a.left.as_ref() else {
                        return None;
                    };
                    if !covers(&index.index, self.at)
                        || !matches!(index.expr.as_ref(), Expr::Path(_))
                        || !self.origins().any(|at| covers(&index.expr, at))
                    {
                        return None;
                    }
                    let calc = match index.index.as_ref() {
                        Expr::Binary(b) if matches!(b.right.as_ref(), Expr::Lit(_)) => &*b.left,
                        e => e,
                    };
                    let Expr::MethodCall(len) = calc else {
                        return None;
                    };
                    if len.method != "len"
                        || !len.args.is_empty()
                        || self.text(&len.receiver) != self.text(&index.expr)
                    {
                        return None;
                    }
                    break (
                        &*index.index,
                        "index",
                        Kind::Snapshot,
                        "Compute the index before the mutable access",
                    );
                }
                Expr::MethodCall(m) if covers(&m.receiver, self.at) => {
                    expr = &m.receiver;
                }
                Expr::MethodCall(m) if m.args.len() == 1 => {
                    let arg = m.args.first()?;
                    if !covers(arg, self.at)
                        || !self.origins().any(|at| covers(&m.receiver, at))
                        || !matches!(arg, Expr::Call(_) | Expr::MethodCall(_) | Expr::Block(_))
                        || syntax::Control::expr(arg)
                    {
                        return None;
                    }
                    match m.receiver.as_ref() {
                        Expr::Path(_) => {}
                        Expr::Index(i)
                            if matches!(i.expr.as_ref(), Expr::Path(_))
                                && matches!(i.index.as_ref(), Expr::Lit(_)) => {}
                        _ => return None,
                    }
                    break (
                        arg,
                        "argument",
                        Kind::Argument,
                        "Evaluate the argument before borrowing the receiver",
                    );
                }
                Expr::Call(c) if c.args.len() == 2 && matches!(c.func.as_ref(), Expr::Path(_)) => {
                    let Expr::Reference(first) = c.args.first()? else {
                        return None;
                    };
                    if first.mutability.is_some() {
                        let input = c.args.last()?;
                        let Expr::Reference(shared) = input else {
                            return None;
                        };
                        if shared.mutability.is_some()
                            || !covers(shared, self.at)
                            || !self.origins().any(|at| covers(first, at))
                            || !matches!(shared.expr.as_ref(), Expr::Field(_))
                            || syntax::Control::expr(input)
                        {
                            return None;
                        }
                        break (
                            input,
                            "field",
                            Kind::EarlyRead,
                            "Borrow the field before passing the mutable argument",
                        );
                    }
                    if !self.origins().any(|at| covers(first, at))
                        || !matches!(first.expr.as_ref(),Expr::Unary(d) if matches!(d.op,syn::UnOp::Deref(_)) && matches!(d.expr.as_ref(),Expr::Path(_)))
                        || !matches!(c.args.last()?, Expr::Closure(f) if covers(f,self.at))
                    {
                        return None;
                    }
                    break (
                        &*first.expr,
                        "snapshot",
                        Kind::Snapshot,
                        "Take the value before creating the callback",
                    );
                }
                _ => return None,
            }
        };
        self.extract(stmt, &[value], preferred, kind, title)
    }

    fn extract(
        &mut self,
        stmt: &Stmt,
        reads: &[&Expr],
        preferred: &str,
        kind: Kind,
        title: &str,
    ) -> Option<()> {
        let start = stmt.span().byte_range().start;
        if self.src[start..].starts_with('#') {
            return None;
        }
        let id = [preferred, "local_value", "input_value"]
            .into_iter()
            .find(|id| !syntax::uses(self.src, id))?;
        let prefix = format!(
            "let {id} = {};{}",
            self.text(*reads.first()?),
            local::indent(self.src, start)
        );
        let mut edits = vec![(start..start, prefix.as_str())];
        edits.extend(reads.iter().map(|value| (value.span().byte_range(), id)));
        self.propose(kind, title, &edits)
    }

    fn take_option(&mut self, e: &syn::ExprIf) -> Option<()> {
        let Expr::Let(cond) = e.cond.as_ref() else {
            return None;
        };
        let Pat::TupleStruct(pat) = cond.pat.as_ref() else {
            return None;
        };
        let Stmt::Expr(Expr::MethodCall(take), Some(semi)) = e.then_branch.stmts.first()? else {
            return None;
        };
        if !pat.path.is_ident("Some")
            || pat.elems.len() != 1
            || !matches!(pat.elems.first()?, Pat::Ident(_))
            || !matches!(cond.expr.as_ref(), Expr::Path(_))
            || !covers(take, self.at)
            || !self.origins().any(|at| covers(cond, at))
            || take.method != "take"
            || !take.attrs.is_empty()
            || !take.args.is_empty()
            || self.text(&take.receiver) != self.text(&cond.expr)
        {
            return None;
        }
        let start = take.span().byte_range().start;
        let mut end = semi.span.byte_range().end;
        if self.src[start..end].contains('/') {
            return None;
        }
        let gap = &self.src[end..];
        end += gap.len() - gap.trim_start().len();
        let pos = cond.expr.span().byte_range().end;
        self.propose(
            Kind::Take,
            "Take the option once in the pattern",
            &[(pos..pos, ".take()"), (start..end, "")],
        )
    }

    fn box_value(&mut self, previous: &Stmt, stmt: &Stmt) -> Option<()> {
        let Stmt::Local(l) = previous else {
            return None;
        };
        let Pat::Ident(binding) = &l.pat else {
            return None;
        };
        let Stmt::Expr(Expr::Call(call), None) = stmt else {
            return None;
        };
        let Expr::Reference(arg) = call.args.first()? else {
            return None;
        };
        if self.text(&call.func) != "Box::new"
            || call.args.len() != 1
            || !covers(arg, self.at)
            || arg.mutability.is_some()
            || !matches!(arg.expr.as_ref(),Expr::Path(p) if p.path.is_ident(&binding.ident))
        {
            return None;
        }
        self.propose(
            Kind::MoveValue,
            "Move the local value into the box",
            &[(arg.and_token.span.byte_range(), "")],
        )
    }
}
