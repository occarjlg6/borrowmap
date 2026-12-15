//! Reject edits that would silently change an explicit release or detach an
//! outer statement attribute. Apply this to compiler hints as well as local
//! suggestions, before executing any candidate's tests.
use super::*;
use syn::{ext::IdentExt, spanned::Spanned, visit::Visit, Expr, Pat};

#[derive(Default)]
pub(super) struct Guards {
    releases: Vec<Range<usize>>,
    attributed: Vec<Range<usize>>,
}

#[derive(Default)]
struct Calls {
    aliases: BTreeMap<String, Vec<String>>,
    calls: Vec<(String, Range<usize>)>,
    stmts: Vec<Range<usize>>,
}

// These are deliberately conservative spelling checks. Follow simple
// aliases in either declaration order, even with raw identifiers. Rustc
// may have no warning to offer if dropping_references is allowed.
fn path_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Paren(p) => path_name(&p.expr),
        Expr::Group(g) => path_name(&g.expr),
        Expr::Path(p) => Some(p.path.segments.last()?.ident.unraw().to_string()),
        _ => None,
    }
}

impl Calls {
    fn release_names(&self) -> BTreeSet<String> {
        let mut pending = vec!["drop".to_owned(), "forget".to_owned()];
        let mut names = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if names.insert(name.clone()) {
                if let Some(aliases) = self.aliases.get(&name) {
                    pending.extend(aliases.iter().cloned());
                }
            }
        }
        names
    }
}

impl<'a> Visit<'a> for Calls {
    fn visit_use_rename(&mut self, r: &'a syn::UseRename) {
        self.aliases
            .entry(r.ident.unraw().to_string())
            .or_default()
            .push(r.rename.unraw().to_string());
    }

    fn visit_local(&mut self, local: &'a syn::Local) {
        let pat = match &local.pat {
            Pat::Type(t) => &*t.pat,
            pat => pat,
        };
        if let (Pat::Ident(binding), Some(init)) = (pat, &local.init) {
            if let Some(name) = path_name(&init.expr) {
                self.aliases
                    .entry(name)
                    .or_default()
                    .push(binding.ident.unraw().to_string());
            }
        }
        syn::visit::visit_local(self, local);
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if call.args.len() == 1 {
            if let Some(name) = path_name(&call.func) {
                self.calls.push((name, call.span().byte_range()));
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
        let names = scan.release_names();
        Self {
            releases: scan
                .calls
                .into_iter()
                .filter_map(|(name, r)| names.contains(&name).then_some(r))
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

// Changing finish(g) into finish(&g) may keep an RAII resource live
// across a second acquisition. This includes generic consumers, re-exports
// and nested expressions where the callee's name tells us nothing. Keep an
// early observation that preserves the move. Never infer that borrowing a
// guard is harmless from an absence of lints. This is a conservative veto,
// not type resolution or a model of arbitrary user-defined destructors.
pub(super) fn moved_guard(case: &Value) -> Option<&'static str> {
    if case["code"] != "E0382" {
        return None;
    }
    let guard = list(&case["pins"]).iter().any(|pin| {
        let Some((_, rest)) = name(&pin["label"]).split_once(" has type `") else {
            return false;
        };
        let ty = rest.split('`').next().unwrap_or("");
        if ty.starts_with('&') {
            // Moving a mutable reference to a guard can allow a reborrow.
            return false;
        }
        ty.split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|part| {
                matches!(
                    part,
                    "MutexGuard"
                        | "OwnedMutexGuard"
                        | "MappedMutexGuard"
                        | "OwnedMappedMutexGuard"
                        | "RwLockReadGuard"
                        | "RwLockWriteGuard"
                        | "OwnedRwLockReadGuard"
                        | "OwnedRwLockWriteGuard"
                        | "MappedRwLockReadGuard"
                        | "MappedRwLockWriteGuard"
                        | "RwLockMappedWriteGuard"
                        | "OwnedRwLockMappedWriteGuard"
                        | "SemaphorePermit"
                        | "OwnedSemaphorePermit"
                        | "Ref"
                        | "RefMut"
                )
            })
    });
    guard.then_some("Preserve the move of the guard or permit. Borrowing it instead can keep the resource in use. Save the value you need before the transfer.")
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
            "r#drop",
            "::core::mem::r#forget",
            "r#release",
            "forward",
        ] {
            let code = format!(
                "#![allow(warnings)] use std::mem::{{r#drop as release}}; fn f(){{let close: fn(i32) = (release); let forward = r#close; {f}(guard);}}"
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
