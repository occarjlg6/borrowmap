//! Prefer an existing reference, or give the value behind it the required
//! scope. Only consider syntax at rustc's reported origin and conflict.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Block, Expr, Pat, Stmt};

fn covers(node: &impl Spanned, at: usize) -> bool {
    node.span().byte_range().contains(&at)
}

pub(super) fn generate(ctx: &mut Lab<'_>, case: &Value, out: &mut Vec<Candidate>) -> Option<()> {
    let code = name(&case["code"]);
    if !matches!(code, "E0499" | "E0502" | "E0503" | "E0716") {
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
        match self.code {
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
