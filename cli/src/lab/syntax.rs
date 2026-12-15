//! Structural guards and byte-stable parsing shared by rewrite families.
use super::*;
use syn::{spanned::Spanned, visit::Visit};

/// syn::parse_file strips byte-order marks and shebangs before tokenization.
/// Mask them with the same number of bytes so rustc edits still index the
/// original buffer. Leave inner attributes such as #![allow(...)] intact.
pub(super) fn parse(text: &str) -> syn::Result<syn::File> {
    let content = text.trim_start_matches('\u{feff}');
    let mut skipped = text.len() - content.len();
    if content
        .strip_prefix("#!")
        .is_some_and(|s| !s.trim_start().starts_with('['))
    {
        skipped += content.find('\n').unwrap_or(content.len());
    }
    if skipped == 0 {
        return syn::parse_file(text);
    }
    let mut buffer = " ".repeat(skipped);
    buffer.push_str(&text[skipped..]);
    syn::parse_str(&buffer)
}

#[derive(Default)]
pub(super) struct Control(bool);
impl<'a> Visit<'a> for Control {
    fn visit_expr(&mut self, e: &'a syn::Expr) {
        use syn::Expr::*;
        match e {
            Return(_) | Break(_) | Continue(_) | Try(_) | Await(_) | Yield(_) => self.0 = true,
            Closure(_) | Async(_) | Const(_) => {}
            _ => syn::visit::visit_expr(self, e),
        }
    }
    fn visit_item(&mut self, _: &'a syn::Item) {}
}
impl Control {
    pub fn expr(e: &syn::Expr) -> bool {
        let mut c = Self::default();
        c.visit_expr(e);
        c.0
    }
    pub fn stmts(stmts: &[syn::Stmt]) -> bool {
        let mut c = Self::default();
        for s in stmts {
            c.visit_stmt(s);
        }
        c.0
    }
}

pub(super) fn uses(text: &str, ident: &str) -> bool {
    text.split(|c: char| c != '_' && !c.is_alphanumeric())
        .any(|s| s == ident)
}

/// Shift continuation lines of a moved expression one level into a block.
/// Only add whitespace when the first non-space byte is a token boundary.
/// In particular, strings inside macro arguments can span several lines,
/// and changing their leading spaces would change the program.
pub(super) fn indent_expression(text: &str, step: &str) -> String {
    use proc_macro2::{TokenStream, TokenTree};
    if !text.contains('\n') {
        return text.to_owned();
    }
    let Ok(stream) = text.parse::<TokenStream>() else {
        return text.to_owned();
    };
    let mut offsets = BTreeSet::new();
    let mut groups = vec![stream];
    while let Some(group) = groups.pop() {
        for token in group {
            offsets.insert(token.span().byte_range().start);
            if let TokenTree::Group(g) = token {
                offsets.insert(g.span_close().byte_range().start);
                groups.push(g.stream());
            }
        }
    }
    let mut moved = String::new();
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if pos != 0 && !trimmed.is_empty() && offsets.contains(&(pos + line.len() - trimmed.len()))
        {
            moved.push_str(step);
        }
        moved.push_str(line);
        pos += line.len();
    }
    moved
}

/// Wrap without editing the contents of multiline string and raw string
/// literals. Indent only the starts of the original top-level statements.
pub(super) fn block(src: &str, stmts: &[syn::Stmt], mut text: String) -> String {
    let start = stmts[0].span().byte_range().start;
    let prefix = src[..start].rsplit('\n').next().unwrap_or_default();
    if !prefix.trim().is_empty() {
        return format!("{{ {text} }}");
    }
    let line = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let indent = if prefix.contains('\t') { "\t" } else { "    " };
    for stmt in stmts.iter().skip(1).rev() {
        let pos = stmt.span().byte_range().start;
        if src[..pos]
            .rsplit('\n')
            .next()
            .is_some_and(|s| s.trim().is_empty())
        {
            text.insert_str(pos - start, indent);
        }
    }
    format!("{{{line}{prefix}{indent}{text}{line}{prefix}}}")
}

/// For one explicit standalone import, a coordinated rewrite can remove an
/// otherwise newly unused name. Never discard grouped imports or attributes.
pub(super) fn import(src: &str, path: &str) -> Option<Range<usize>> {
    let ast = parse(src).ok()?;
    ast.items.iter().find_map(|i| {
        let syn::Item::Use(u) = i else {
            return None;
        };
        let r = u.span().byte_range();
        if u.attrs.is_empty()
            && src[r.clone()].split_whitespace().collect::<String>() == format!("use{path};")
        {
            Some(r)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_control_and_offsets() {
        for src in [
            "\u{feff}fn f(){}",
            "#!/usr/bin/env rust-script\nfn f(){}",
            "\u{feff}#![allow(dead_code)]\nfn f(){}",
        ] {
            let file = parse(src).unwrap();
            assert_eq!(
                file.items[0].span().byte_range().start,
                src.find("fn f").unwrap()
            );
        }
        for (src, want) in [
            ("let return_code=\"? await\";", false),
            ("let x=||{f()?;return Ok(())};", false),
            ("foo()?;", true),
            ("f().await;", true),
            ("if x {break;}", true),
        ] {
            assert_eq!(Control::stmts(&[syn::parse_str(src).unwrap()]), want);
        }
    }
}
