//! Coordinate a private helper signature with direct calls. The compiler note
//! identifies the parameter. Never match an arbitrary same-named function.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Expr, FnArg, ItemFn, Pat, Type};

#[derive(Default)]
struct Calls<'a> {
    functions: Vec<&'a ItemFn>,
    calls: Vec<&'a syn::ExprCall>,
    shadows: BTreeSet<String>,
}
impl<'a> Visit<'a> for Calls<'a> {
    fn visit_item_fn(&mut self, f: &'a ItemFn) {
        self.functions.push(f);
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        self.calls.push(c);
        syn::visit::visit_expr_call(self, c);
    }
    fn visit_pat_ident(&mut self, p: &'a syn::PatIdent) {
        self.shadows.insert(p.ident.to_string());
        syn::visit::visit_pat_ident(self, p);
    }
}

fn borrowed(ty: &Type, src: &str) -> Option<String> {
    let Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last()?;
    if segment.ident == "String" {
        return Some("&str".into());
    }
    if segment.ident == "Vec" {
        let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
            return None;
        };
        let [syn::GenericArgument::Type(item)] = args.args.iter().collect::<Vec<_>>().as_slice()
        else {
            return None;
        };
        return Some(format!("&[{}]", src.get(item.span().byte_range())?));
    }
    // A concrete user type. A generic by-value T would be instantiated
    // differently at each call and could implement Drop.
    if !matches!(segment.arguments, syn::PathArguments::None) {
        return None;
    }
    Some(format!("&{}", src.get(ty.span().byte_range())?))
}

pub(super) fn helper(ctx: &mut Lab<'_>, case: &Value) -> Option<Candidate> {
    if case["code"] != "E0382" {
        return None;
    }
    let pins = list(&case["pins"]);
    let param = pins
        .iter()
        .find(|p| name(&p["label"]).contains("parameter takes ownership"))?;
    let file = param["file"].as_str()?;
    let moved = pins
        .iter()
        .find(|p| p["file"] == file && name(&p["label"]).contains("moved here"))?;
    let moved = moved["byte_start"].as_u64()? as usize;
    let at = param["byte_start"].as_u64()? as usize;
    let src = ctx.original(file)?;
    let tree = syntax::parse(&src).ok()?;
    let mut scan = Calls::default();
    scan.visit_file(&tree);
    let helper = scan
        .functions
        .iter()
        .find(|f| f.sig.span().byte_range().contains(&at))?;
    let sig = &helper.sig;
    if matches!(helper.vis, syn::Visibility::Public(_))
        || sig.abi.is_some()
        || sig.unsafety.is_some()
        || sig.asyncness.is_some()
        || !sig.generics.params.is_empty()
        || sig.variadic.is_some()
        || scan.shadows.contains(&sig.ident.to_string())
        || scan
            .functions
            .iter()
            .filter(|f| f.sig.ident == sig.ident)
            .count()
            != 1
    {
        return None;
    }
    let (idx, FnArg::Typed(arg)) = sig
        .inputs
        .iter()
        .enumerate()
        .find(|(_, a)| a.span().byte_range().contains(&at))?
    else {
        return None;
    };
    let Pat::Ident(binding) = arg.pat.as_ref() else {
        return None;
    };
    if binding.mutability.is_some() || binding.by_ref.is_some() {
        return None;
    }
    // An explicit consume/drop is a poor match even if changing the type
    // to a reference would turn the operation into a compiling no-op.
    if scan.calls.iter().any(|c| helper.block.span().byte_range().contains(&c.span().byte_range().start)
        && matches!(c.func.as_ref(),Expr::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="drop"||s.ident=="forget"))
        && c.args.iter().any(|a|matches!(a,Expr::Path(p) if p.path.is_ident(&binding.ident)))) {return None;}
    let replacement = borrowed(&arg.ty, &src)?;
    let mut signature = edit(file, &src, arg.ty.span().byte_range(), &replacement)?;
    if signature.before().contains("/*") || signature.before().contains("//") {
        return None;
    }
    signature.confirmed = true;
    let title = format!(
        "Let {} borrow {} as {replacement}",
        sig.ident, binding.ident
    );
    let mut c = Candidate::one(Kind::Signature, &title, signature).family(2);
    let mut hit = false;
    for call in &scan.calls {
        if !matches!(call.func.as_ref(),Expr::Path(p) if p.path.is_ident(&sig.ident)) {
            continue;
        }
        let value = call.args.iter().nth(idx)?;
        let range = value.span().byte_range();
        if matches!(value, Expr::Reference(_)) {
            continue;
        }
        if c.edits.len() >= 16 {
            return None;
        }
        hit |= range.contains(&moved);
        let change = if matches!(
            value,
            Expr::Path(_)
                | Expr::Field(_)
                | Expr::Call(_)
                | Expr::MethodCall(_)
                | Expr::Index(_)
                | Expr::Macro(_)
                | Expr::Paren(_)
        ) {
            edit(file, &src, range.start..range.start, "&")?
        } else {
            let v = src.get(range.clone())?;
            edit(file, &src, range, &format!("&({v})"))?
        };
        c.edits.push(change);
    }
    hit.then_some(c)
}
