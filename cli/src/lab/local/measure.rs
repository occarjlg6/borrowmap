//! Save a small observation before a move without moving the operation
//! itself. Work from the exact moved binding and its type in rustc's label.
//! A similarly named method on an arbitrary application type is not evidence
//! that it is pure. Restrict guard reads to known collections and scalars.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Length,
    Empty,
    Scalar,
}

fn allowed(ty: &str, read: Read) -> bool {
    let inner = [
        "std::cell::Ref<",
        "std::cell::RefMut<",
        "core::cell::Ref<",
        "core::cell::RefMut<",
        "Ref<",
        "RefMut<",
        "tokio::sync::MutexGuard<",
        "tokio::sync::RwLockReadGuard<",
        "tokio::sync::RwLockWriteGuard<",
        "std::sync::MutexGuard<",
        "std::sync::RwLockReadGuard<",
        "std::sync::RwLockWriteGuard<",
        "MutexGuard<",
        "RwLockReadGuard<",
        "RwLockWriteGuard<",
    ]
    .iter()
    .find_map(|prefix| {
        ty.strip_prefix(prefix)?
            .strip_suffix('>')?
            .split_once(", ")
            .map(|s| s.1)
    });
    if read == Read::Scalar {
        return matches!(
            inner,
            Some(
                "bool"
                    | "char"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "i128"
                    | "isize"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "u128"
                    | "usize"
                    | "f32"
                    | "f64"
            )
        );
    }
    let ty = inner.unwrap_or(ty);
    let base = ty.split('<').next().unwrap_or("");
    matches!(
        base,
        "String"
            | "std::string::String"
            | "Vec"
            | "std::vec::Vec"
            | "BTreeMap"
            | "std::collections::BTreeMap"
            | "HashMap"
            | "std::collections::HashMap"
            | "HashSet"
            | "std::collections::HashSet"
            | "BTreeSet"
            | "std::collections::BTreeSet"
            | "VecDeque"
            | "std::collections::VecDeque"
    )
}

struct Reads<'a> {
    ident: &'a str,
    sites: Vec<(Read, Range<usize>)>,
    ambiguous: bool,
}
impl Reads<'_> {
    fn is_value(&self, expr: &Expr) -> bool {
        matches!(expr,Expr::Path(p) if p.path.is_ident(self.ident))
    }
}
impl<'a> Visit<'a> for Reads<'_> {
    fn visit_expr(&mut self, e: &'a Expr) {
        let read = match e {
            Expr::MethodCall(m)
                if self.is_value(&m.receiver)
                    && m.attrs.is_empty()
                    && m.args.is_empty()
                    && m.turbofish.is_none() =>
            {
                match m.method.to_string().as_str() {
                    "len" => Some(Read::Length),
                    "is_empty" => Some(Read::Empty),
                    _ => None,
                }
            }
            Expr::Unary(u)
                if self.is_value(&u.expr)
                    && u.attrs.is_empty()
                    && matches!(u.op, syn::UnOp::Deref(_)) =>
            {
                Some(Read::Scalar)
            }
            _ => None,
        };
        if let Some(read) = read {
            self.sites.push((read, e.span().byte_range()));
        } else {
            // Do not guess through assignment, reinitialization, a closure
            // capture, nested bindings or other uses of the moved value.
            if self.is_value(e) {
                self.ambiguous = true;
            }
            syn::visit::visit_expr(self, e);
        }
    }
    fn visit_pat_ident(&mut self, pat: &'a syn::PatIdent) {
        self.ambiguous |= pat.ident == self.ident;
        syn::visit::visit_pat_ident(self, pat);
    }
    fn visit_expr_closure(&mut self, e: &'a syn::ExprClosure) {
        let n = self.sites.len();
        syn::visit::visit_expr_closure(self, e);
        self.ambiguous |= self.sites.len() != n;
    }
    fn visit_expr_async(&mut self, e: &'a syn::ExprAsync) {
        let n = self.sites.len();
        syn::visit::visit_expr_async(self, e);
        self.ambiguous |= self.sites.len() != n;
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        self.ambiguous |= syntax::uses(&m.tokens.to_string(), self.ident);
    }
}

/// Match a real expression, never a lookalike in a comment or literal.
struct CloneCall<'a>(&'a str, Option<Range<usize>>);
impl<'a> Visit<'a> for CloneCall<'_> {
    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        if call.method == "clone"
            && call.args.is_empty()
            && call.attrs.is_empty()
            && call.turbofish.is_none()
            && matches!(call.receiver.as_ref(),Expr::Path(p) if p.path.is_ident(self.0))
        {
            self.1 = Some(call.span().byte_range());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

/// A clone in the other half of a feature switch is removable only when
/// the complementary arm can itself be proved active by a second Cargo run.
fn complementary(first: &Stmt, second: &Stmt, src: &str) -> bool {
    let attr = |s: &Stmt| {
        let Stmt::Local(l) = s else { return None };
        let [a] = l.attrs.as_slice() else { return None };
        Some(
            src[a.span().byte_range()]
                .split_whitespace()
                .collect::<String>(),
        )
    };
    (|| {
        let a = attr(first)?;
        let b = attr(second)?;
        let feature = a.strip_prefix("#[cfg(feature=\"")?.strip_suffix("\")]")?;
        Some(!feature.contains('"') && b == format!("#[cfg(not(feature=\"{feature}\"))]"))
    })() == Some(true)
}

pub(super) fn propose(
    near: &Nearby<'_, '_>,
    title: &str,
    offers: &Offers<'_>,
) -> Option<Candidate> {
    let ident = title.split('`').nth(1)?;
    syn::parse_str::<syn::Ident>(ident).ok()?;
    let ty = near.marks.iter().find_map(|m| {
        m.label
            .split_once(&format!("`{ident}` has type `"))?
            .1
            .split('`')
            .next()
    })?;
    let moved = near.marks.iter().find(|m| {
        matches!(
            m.label,
            "value moved here"
                | "value moved into closure here"
                | "value moved into coroutine here"
        )
    })?;
    let primary = near.marks.iter().find(|m| m.role == "conflict")?;
    let (stmts, i, _) = near.block(moved.site.start, primary.site.start)?;
    let start = stmts[i].span().byte_range();
    let src = offers.src;
    let count = |range: Range<usize>| {
        src[range]
            .split(|c: char| c != '_' && !c.is_alphanumeric())
            .filter(|s| *s == ident)
            .count()
    };
    if count(start.clone()) != 1 {
        return None;
    }
    let mut reads = Reads {
        ident,
        sites: vec![],
        ambiguous: false,
    };
    let mut other = None;
    for (idx, stmt) in stmts[i + 1..].iter().enumerate() {
        if idx == 0 && complementary(&stmts[i], stmt, src) {
            let r = stmt.span().byte_range();
            if count(r) == 1 {
                let mut scan = CloneCall(ident, None);
                scan.visit_stmt(stmt);
                if let Some(clone) = scan
                    .1
                    .filter(|r| src[r.clone()] == format!("{ident}.clone()"))
                {
                    other = Some(clone);
                    continue;
                }
            }
        }
        reads.visit_stmt(stmt);
    }
    let (read, _) = reads
        .sites
        .iter()
        .find(|(_, r)| r.contains(&primary.site.start))?;
    if reads.ambiguous
        || reads.sites.len() > 14
        || reads.sites.iter().any(|(op, r)| {
            let text = &src[r.clone()];
            op != read || text.contains("/*") || text.contains("//")
        })
        || !allowed(ty, *read)
    {
        return None;
    }
    let (value, suffix) = match read {
        Read::Length => (format!("{ident}.len()"), "len"),
        Read::Empty => (format!("{ident}.is_empty()"), "is_empty"),
        Read::Scalar => (format!("*{ident}"), "value"),
    };
    let name = format!("{ident}_{suffix}");
    if syntax::uses(src, &name) {
        return None;
    }
    let at = start.start;
    let line = format!("let {name} = {value};{}", indent(src, at));
    let mut c = Candidate::one(
        Kind::Measure,
        &format!("Read {value} before the move"),
        edit(offers.file, src, at..at, &line)?,
    )
    .family(3);
    if let Some(r) = other {
        c.edits.push(edit(offers.file, src, r, ident)?);
    }
    for (_, r) in reads.sites {
        c.edits.push(edit(offers.file, src, r, &name)?);
    }
    Some(c)
}
