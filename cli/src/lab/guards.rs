//! Reject edits that would silently change an explicit release or detach an
//! outer statement attribute. Apply this to compiler hints as well as local
//! suggestions, before executing any candidate's tests.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Expr};

#[derive(Default)]
pub(super) struct Guards {
    releases: Vec<Range<usize>>,
    attributed: Vec<Range<usize>>,
}

#[derive(Default)]
struct Calls {
    aliases: BTreeSet<String>,
    calls: Vec<(String, Range<usize>)>,
    stmts: Vec<Range<usize>>,
}

impl<'a> Visit<'a> for Calls {
    fn visit_use_rename(&mut self, r: &'a syn::UseRename) {
        if r.ident == "drop" || r.ident == "forget" {
            self.aliases.insert(r.rename.to_string());
        }
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        let mut callee = &*call.func;
        while let Expr::Paren(p) = callee {
            callee = &p.expr;
        }
        if let Expr::Path(p) = callee {
            if let Some(s) = p.path.segments.last().filter(|_| call.args.len() == 1) {
                self.calls
                    .push((s.ident.to_string(), call.span().byte_range()));
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_stmt(&mut self, stmt: &'a syn::Stmt) {
        if !matches!(stmt, syn::Stmt::Item(_)) {
            self.stmts.push(stmt.span().byte_range());
        }
        syn::visit::visit_stmt(self, stmt);
    }
}

impl Guards {
    fn scan(src: &str) -> Self {
        let Ok(file) = syntax::parse(src) else {
            return Self::default();
        };
        let mut scan = Calls::default();
        scan.visit_file(&file);
        Self {
            releases: scan
                .calls
                .into_iter()
                .filter_map(|(name, r)| {
                    (matches!(name.as_str(), "drop" | "forget") || scan.aliases.contains(&name))
                        .then_some(r)
                })
                .collect(),
            attributed: scan
                .stmts
                .into_iter()
                .filter(|r| src[r.clone()].starts_with('#'))
                .collect(),
        }
    }

    fn rejects(&self, edit: &Edit, c: &Candidate) -> Option<&'static str> {
        // An insertion immediately before the call can save an owned value
        // without changing what is consumed or when the guard is released.
        let touches = |r: &Range<usize>| edit.range.start < r.end && edit.range.end > r.start;
        if self.releases.iter().any(touches) {
            return Some("Keep the explicit drop or forget intact. Save what you need before it consumes the value. Borrowing the argument instead can leave a lock held.");
        }
        for r in self.attributed.iter().filter(|r| touches(r)) {
            // An attributed statement must still parse as exactly one
            // statement. A block inside the initializer is fine.
            let mut text = edit.original[r.clone()].to_owned();
            let reason = "This change could detach a statement from its attribute. Keep the whole operation under the same attribute and check both configurations.";
            for part in
                c.edits.iter().rev().filter(|e| {
                    e.file == edit.file && e.range.start < r.end && e.range.end > r.start
                })
            {
                if part.range.start <= r.start || part.range.end > r.end {
                    return Some(reason);
                }
                text.replace_range(
                    part.range.start - r.start..part.range.end - r.start,
                    &part.replacement,
                );
            }
            if syn::parse_str::<syn::Stmt>(&text).is_err() {
                return Some(reason);
            }
        }
        None
    }
}

pub(super) fn has_release(src: &str, body: Range<usize>) -> bool {
    Guards::scan(src)
        .releases
        .iter()
        .any(|call| body.contains(&call.start))
}

pub(super) fn rejected(
    c: &Candidate,
    cache: &mut BTreeMap<String, Guards>,
) -> Option<&'static str> {
    c.edits.iter().find_map(|e| {
        cache
            .entry(e.file.clone())
            .or_insert_with(|| Guards::scan(&e.original))
            .rejects(e, c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn unsafe_edit(src: &str, at: &str, replacement: &str) -> bool {
        let src: Source = Arc::from(src);
        let n = src.find(at).unwrap();
        let c = Candidate::one(
            Kind::Compiler,
            "hint",
            edit("a.rs", &src, n..n, replacement).unwrap(),
        );
        rejected(&c, &mut BTreeMap::new()).is_some()
    }

    #[test]
    fn release_is_preserved_even_if_renamed_or_lints_are_disabled() {
        for f in [
            "drop",
            "(drop)",
            "std::mem::forget",
            "core::mem::drop",
            "release",
        ] {
            let code = format!(
                "#![allow(warnings)] use std::mem::{{drop as release}}; fn f(){{{f}(guard);}}"
            );
            assert!(unsafe_edit(&code, "guard", "&"));
            assert!(unsafe_edit(&code, ");}", " .clone()"));
        }
        assert!(!unsafe_edit(
            "fn f(){ drop(guard); }",
            "drop",
            "let n = guard.len(); "
        ));
    }
    #[test]
    fn keep_attributes_on_the_original_statement() {
        for attr in [
            "#[cfg(feature=\"a\")]",
            "#[cfg_attr(test, allow(unused))]",
            "#[allow(unused)]",
        ] {
            let code = format!("fn f(){{{attr} let result = launch();}}");
            assert!(unsafe_edit(&code, "let result", "let value = x.clone(); "));
            assert!(!unsafe_edit(&code, "launch", "&"));
            assert!(!unsafe_edit(&code, "launch", "{let _x = 0; f}()."));
        }
    }
}
