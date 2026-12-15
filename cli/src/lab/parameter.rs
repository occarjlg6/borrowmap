//! Coordinate a helper signature with its direct calls. The compiler note
//! identifies the parameter. Never match an arbitrary same-named function.
use super::*;
use syn::{spanned::Spanned, visit::Visit, Expr, FnArg, ItemFn, Pat, Type};

#[derive(Default)]
struct Calls<'a> {
    functions: Vec<&'a ItemFn>,
    calls: Vec<&'a syn::ExprCall>,
    methods: Vec<&'a syn::ImplItemFn>,
    shadows: BTreeSet<String>,
}
impl<'a> Visit<'a> for Calls<'a> {
    fn visit_item_fn(&mut self, f: &'a ItemFn) {
        self.functions.push(f);
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_item_impl(&mut self, imp: &'a syn::ItemImpl) {
        if imp.trait_.is_none() && imp.generics.params.is_empty() {
            for item in &imp.items {
                if let syn::ImplItem::Fn(f) = item {
                    self.methods.push(f);
                }
            }
        }
        syn::visit::visit_item_impl(self, imp);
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

/// A public item in a binary can be private to the application. An exported
/// library signature is always classified as an API change by rank::prepare.
pub(super) fn helper(ctx: &mut Lab<'_>, case: &mut Value) -> Result<Option<Candidate>> {
    if case["code"] != "E0382" {
        return Ok(None);
    }
    if let Some(c) = private_helper(ctx, case) {
        return Ok(Some(c));
    }
    let Some((mut c, moved_file, moved, hint)) = interface(ctx, case) else {
        return Ok(None);
    };
    case["borrow_hint"] = hint;
    // Let rustc resolve module paths, renamed imports and methods for us.
    // Probe only the type. The original source offsets can then be recovered
    // by undoing that single length delta, including for uses in other files.
    let exec = ctx.probe(&c, "Locate calls to the borrowing parameter")?;
    let signature = &c.edits[0];
    let pkg = ctx.package(&signature.file).map(str::to_owned);
    let mut args = BTreeSet::new();
    let mut hit = false;
    for mut error in exec.diagnostics() {
        if error["code"]["code"] != "E0308" {
            continue;
        }
        cargo_borrowmap::normalize_paths(ctx.scratch, &mut error);
        // Require an explicit note pointing at the edited parameter. A
        // different argument in the same function can also cause E0308.
        let children = list(&error["children"]);
        let defined = children.iter().any(|child| {
            matches!(
                name(&child["message"]),
                "function defined here" | "method defined here"
            ) && list(&child["spans"]).iter().any(|s| {
                s["file_name"] == signature.file
                    && s["byte_start"]
                        .as_u64()
                        .is_some_and(|a| a <= signature.range.start as u64)
                    && s["byte_end"].as_u64().is_some_and(|b| {
                        b >= (signature.range.start + signature.replacement.len()) as u64
                    })
            })
        });
        if !defined {
            continue;
        }
        for span in list(&error["spans"])
            .iter()
            .filter(|s| s["is_primary"] == true && s["expansion"].is_null())
        {
            let file = name(&span["file_name"]);
            if ctx.package(file) != pkg.as_deref() {
                continue;
            }
            let (Some(a), Some(b)) = (span["byte_start"].as_u64(), span["byte_end"].as_u64())
            else {
                continue;
            };
            let mut start = a as usize;
            if file == signature.file && start > signature.range.start {
                let Some(t) = start
                    .checked_sub(signature.replacement.len())
                    .and_then(|v| v.checked_add(signature.before().len()))
                else {
                    continue;
                };
                start = t;
            }
            let end = start.saturating_add(b.saturating_sub(a) as usize);
            for child in children {
                let [help] = list(&child["spans"]) else {
                    continue;
                };
                if help["file_name"] != file {
                    continue;
                }
                if help["byte_start"] == a
                    && help["byte_end"] == a
                    && help["suggested_replacement"] == "&"
                {
                    hit |= file == moved_file && (start..end).contains(&moved);
                    args.insert((file.to_owned(), start, start, "&"));
                } else if help["suggested_replacement"] == "" && help["byte_end"] == b {
                    // A second caller constructing an owned literal is
                    // better served by the original literal than by &String.
                    let Some(cut) = help["byte_start"].as_u64().filter(|n| *n > a && *n < b) else {
                        continue;
                    };
                    let cut = start + (cut - a) as usize;
                    let Some(src) = ctx.original(file) else {
                        continue;
                    };
                    if matches!(src.get(cut..end), Some(".to_owned()" | ".to_string()"))
                        && src
                            .get(start..cut)
                            .is_some_and(|s| syn::parse_str::<syn::LitStr>(s).is_ok())
                    {
                        args.insert((file.to_owned(), cut, end, ""));
                    }
                }
            }
        }
    }
    if !hit || args.len() >= 16 {
        return Ok(None);
    }
    for (file, at, end, replacement) in args {
        let Some(src) = ctx.original(&file) else {
            return Ok(None);
        };
        let Some(mut change) = edit(&file, &src, at..end, replacement) else {
            return Ok(None);
        };
        change.confirmed = true;
        c.edits.push(change);
    }
    Ok(Some(c))
}

fn interface(ctx: &mut Lab<'_>, case: &Value) -> Option<(Candidate, String, usize, Value)> {
    let pins = list(&case["pins"]);
    let param = pins
        .iter()
        .find(|p| name(&p["label"]).contains("parameter takes ownership"))?;
    let moved = pins
        .iter()
        .find(|p| name(&p["label"]) == "value moved here")?;
    let file = param["file"].as_str()?;
    let caller = moved["file"].as_str()?;
    if ctx.package(file)? != ctx.package(caller)? {
        return None;
    }
    let at = usize::try_from(param["byte_start"].as_u64()?).ok()?;
    let src = ctx.original(file)?;
    let tree = syntax::parse(&src).ok()?;
    let mut scan = Calls::default();
    scan.visit_file(&tree);
    let (sig, body) = scan
        .functions
        .iter()
        .map(|f| (&f.sig, f.block.as_ref()))
        .chain(scan.methods.iter().map(|f| (&f.sig, &f.block)))
        .find(|(s, _)| s.span().byte_range().contains(&at))?;
    if sig.abi.is_some()
        || sig.unsafety.is_some()
        || sig.asyncness.is_some()
        || sig.constness.is_some()
        || sig.variadic.is_some()
        || !sig.generics.params.is_empty()
        || guards::has_release(&src, body.span().byte_range())
    {
        return None;
    }
    let FnArg::Typed(arg) = sig
        .inputs
        .iter()
        .find(|arg| arg.span().byte_range().contains(&at))?
    else {
        return None;
    };
    let Pat::Ident(binding) = arg.pat.as_ref() else {
        return None;
    };
    if binding.mutability.is_some() || binding.by_ref.is_some() || binding.subpat.is_some() {
        return None;
    }
    let replacement = borrowed(&arg.ty, &src)?;
    let mut e = edit(file, &src, arg.ty.span().byte_range(), &replacement)?;
    if e.before().contains("/*") || e.before().contains("//") {
        return None;
    }
    e.confirmed = true;
    let title = format!(
        "Let {} borrow {} as {replacement}",
        sig.ident, binding.ident
    );
    let hint = json!({"function":sig.ident.to_string(),"file":file,"line":param["line"],"type":replacement,"parameter":binding.ident.to_string()});
    Some((
        Candidate::one(Kind::Signature, &title, e).family(2),
        caller.to_owned(),
        moved["byte_start"].as_u64()? as usize,
        hint,
    ))
}

fn private_helper(ctx: &mut Lab<'_>, case: &Value) -> Option<Candidate> {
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
    if !matches!(helper.vis, syn::Visibility::Inherited)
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
    if guards::has_release(&src, helper.block.span().byte_range()) {
        return None;
    }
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

/// A visitor taking a shared slice and an elided `impl FnMut(&T)`
/// usually promises a callback valid for *any* lifetime. A caller retaining
/// an element needs the input lifetime. Restrict changes to one unambiguous
/// private helper and keep explicit higher-ranked bounds untouched.
pub(super) fn callback(ctx: &mut Lab<'_>, case: &Value) -> Option<Candidate> {
    if case["code"] != "E0521" {
        return None;
    }
    let pin = primary(case);
    let at = pin["byte_start"].as_u64()? as usize;
    let file = pin["file"].as_str()?;
    let src = ctx.original(file)?;
    let tree = syntax::parse(&src).ok()?;
    let mut scan = Calls::default();
    scan.visit_file(&tree);
    let call = scan.calls.iter().find(|call| {
        matches!(call.args.last(),
        Some(Expr::Closure(f)) if f.body.span().byte_range().contains(&at))
    })?;
    let Expr::Path(path) = call.func.as_ref() else {
        return None;
    };
    let name = path.path.get_ident()?;
    let mut defs = scan.functions.iter().filter(|f| f.sig.ident == *name);
    let f = defs.next()?;
    let sig = &f.sig;
    // A parameter *of the helper* may have the helper’s name. Only a
    // shadow in the caller makes resolution of this call uncertain.
    let caller = scan
        .functions
        .iter()
        .find(|f| f.block.span().byte_range().contains(&at))?;
    let mut bindings = Calls::default();
    bindings.visit_item_fn(caller);
    if defs.next().is_some()
        || bindings.shadows.contains(&name.to_string())
        || call.args.len() != 2
        || !matches!(f.vis, syn::Visibility::Inherited)
        || sig.inputs.len() != 2
        || !sig.generics.params.is_empty()
        || sig.abi.is_some()
        || sig.unsafety.is_some()
        || sig.asyncness.is_some()
        || !matches!(sig.output, syn::ReturnType::Default)
    {
        return None;
    }
    let (FnArg::Typed(seq), FnArg::Typed(callback)) = (sig.inputs.first()?, sig.inputs.last()?)
    else {
        return None;
    };
    let (Type::Reference(slice), Type::ImplTrait(bound)) = (&*seq.ty, &*callback.ty) else {
        return None;
    };
    let Type::Slice(items) = &*slice.elem else {
        return None;
    };
    let syn::TypeParamBound::Trait(t) = bound.bounds.first()? else {
        return None;
    };
    let trait_name = t.path.segments.last()?;
    let syn::PathArguments::Parenthesized(parameters) = &trait_name.arguments else {
        return None;
    };
    let Type::Reference(item) = parameters.inputs.first()? else {
        return None;
    };
    if slice.lifetime.is_some()
        || item.lifetime.is_some()
        || slice.mutability.is_some()
        || item.mutability.is_some()
        || t.lifetimes.is_some()
        || parameters.inputs.len() != 1
        || !matches!(
            trait_name.ident.to_string().as_str(),
            "Fn" | "FnMut" | "FnOnce"
        )
        || src[items.elem.span().byte_range()] != src[item.elem.span().byte_range()]
    {
        return None;
    }
    let lt = ["'items", "'data", "'input"]
        .into_iter()
        .find(|lt| !src.contains(lt))?;
    let pos = sig.ident.span().byte_range().end;
    let mut c = Candidate::one(
        Kind::Signature,
        "Tie the callback argument to the input slice lifetime",
        edit(file, &src, pos..pos, &format!("<{lt}>"))?,
    )
    .family(2);
    for reference in [slice, item] {
        let start = reference.and_token.span.byte_range().end;
        c.edits
            .push(edit(file, &src, start..start, &format!("{lt} "))?);
    }
    Some(c)
}
