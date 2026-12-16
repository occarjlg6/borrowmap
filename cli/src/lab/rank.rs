//! Rank changes by what actually changed. A method name cannot prove an
//! allocation, a copy's size, or semantic equivalence.
use super::*;
use syn::{spanned::Spanned, visit::Visit};

#[derive(Clone, Debug)]
pub(super) struct Function {
    pub start: usize,
    pub end: usize,
    pub body: usize,
    pub name: String,
    pub public: bool,
    pub opaque: bool,
}
impl Function {
    pub fn contains(&self, n: usize) -> bool {
        self.start <= n && n < self.end
    }
}
#[derive(Default)]
struct Opaque(bool);
impl<'ast> Visit<'ast> for Opaque {
    fn visit_type_impl_trait(&mut self, _: &'ast syn::TypeImplTrait) {
        self.0 = true;
    }
    fn visit_type_macro(&mut self, _: &'ast syn::TypeMacro) {
        self.0 = true;
    }
}
struct Functions(Vec<Function>, bool, bool);
impl<'ast> Visit<'ast> for Functions {
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let outer = self.1;
        self.1 &= matches!(m.vis, syn::Visibility::Public(_));
        syn::visit::visit_item_mod(self, m);
        self.1 = outer;
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.add(&f.sig, &f.vis, &f.block);
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.add(&f.sig, &f.vis, &f.block);
        syn::visit::visit_impl_item_fn(self, f);
    }
    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(b) = &f.default {
            self.add(&f.sig, &syn::parse_quote!(pub), b)
        }
    }
}
impl Functions {
    fn add(&mut self, s: &syn::Signature, vis: &syn::Visibility, b: &syn::Block) {
        let mut opaque = Opaque(s.asyncness.is_some());
        opaque.visit_return_type(&s.output);
        self.0.push(Function {
            opaque: opaque.0,
            start: s.span().byte_range().start,
            end: b.span().byte_range().end,
            body: b.span().byte_range().start,
            name: s.ident.to_string(),
            public: (self.1 || self.2) && matches!(vis, syn::Visibility::Public(_)),
        });
    }
}
pub(super) fn functions(source: &str) -> Vec<Function> {
    let mut f = Functions(vec![], true, false);
    if let Ok(ast) = syntax::parse(source) {
        f.2 = ast
            .items
            .iter()
            .any(|i| matches!(i,syn::Item::Use(u) if matches!(u.vis,syn::Visibility::Public(_))));
        f.visit_file(&ast)
    }
    f.0
}
pub(super) fn find(fs: &[Function], n: usize) -> Option<&Function> {
    fs.iter()
        .filter(|f| f.contains(n))
        .min_by_key(|f| f.end - f.start)
}

/// Generator intent, not a reconstruction from translated UI strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CandidateKind {
    Compiler,
    Borrow,
    Binding,
    Signature,
    Field,
    Snapshot,
    Measure,
    Clone,
    Owned,
    RemoveCopy,
    Take,
    Entry,
    Split,
    Retain,
    Initialize,
    Disjoint,
    Scope,
    Drop,
    Move,
    Order,
    Delay,
    Temporary,
    Argument,
    EarlyRead,
    MoveValue,
    Reuse,
    Lookup,
    EffectOrder,
    Arc,
    ThreadScope,
}
impl CandidateKind {
    /// rustc provides suggested byte replacements without an operation
    /// discriminant. Recognize only exact known hints. Everything else is review.
    pub fn compiler(edits: &[Edit]) -> Self {
        // rustc may remove a dereference or parenthesize an expression
        // in separate edits while appending the clone.
        if edits
            .iter()
            .any(|e| matches!(e.replacement.trim(), ".clone()" | ").clone()"))
            && edits.iter().all(|e| {
                matches!(
                    (e.before().trim(), e.replacement.trim()),
                    ("", ".clone()" | ").clone()" | "(") | ("*", "")
                )
            })
        {
            return Self::Clone;
        }
        // The compiler splits this hint into an inserted binding and
        // a use of that exact name in place of its original initializer.
        if let [insert, use_name] = edits {
            let name = use_name.replacement.trim();
            if insert.file == use_name.file
                && insert.before().is_empty()
                && !use_name.before().is_empty()
                && syn::parse_str::<syn::Ident>(name).is_ok()
                && insert.replacement.trim() == format!("let {name} = {};", use_name.before())
            {
                return Self::Temporary;
            }
        }
        let [e] = edits else { return Self::Compiler };
        match (e.before().trim(), e.replacement.trim()) {
            ("", ".clone()" | ".cloned()") => Self::Clone,
            ("", ".to_owned()" | ".to_string()" | ".to_vec()") => Self::Owned,
            ("", "mut") => Self::Binding,
            ("", "move") => Self::Move,
            (
                "",
                "&" | "&mut" | "&mut *" | "&*" | "ref" | "ref mut" | ".as_ref()" | ".as_mut()"
                | ".iter()" | ".iter_mut()",
            )
            | ("into_iter", "iter" | "iter_mut") => Self::Borrow,
            _ => Self::Compiler,
        }
    }
}

/// A narrow allowlist. Even indexing and arithmetic may panic or invoke
/// user-defined code. Closure bodies are deferred, move captures are not.
pub(super) fn order(stmts: &[syn::Stmt]) -> Kind {
    fn inert(expr: &syn::Expr) -> bool {
        use syn::Expr::*;
        match expr {
            Lit(_) | Path(_) => true,
            Closure(c) => c.capture.is_none(),
            Paren(e) => inert(&e.expr),
            Reference(r) => inert(&r.expr),
            Field(e) => inert(&e.base),
            Tuple(e) => e.elems.iter().all(inert),
            _ => false,
        }
    }
    // Delaying the *creation* of a non-move closure until after one
    // use of the other closure leaves the order of the calls unchanged.
    if matches!(stmts,[syn::Stmt::Local(l),syn::Stmt::Expr(syn::Expr::Call(_),Some(_))]
        if l.attrs.is_empty() && matches!(l.pat,syn::Pat::Ident(_)) &&
        l.init.as_ref().is_some_and(|i|matches!(&*i.expr,syn::Expr::Closure(c) if c.capture.is_none())))
    {
        return Kind::Order;
    }
    if stmts.iter().all(|s| {
        matches!(s,syn::Stmt::Local(l)
        if l.attrs.is_empty() && matches!(l.pat,syn::Pat::Ident(_)) &&
        l.init.as_ref().is_some_and(|i|i.diverge.is_none() && inert(&i.expr)))
    }) {
        Kind::Order
    } else {
        Kind::EffectOrder
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SafetyTier {
    Local,
    Review,
    Blocked,
}
impl SafetyTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Review => "review",
            Self::Blocked => "blocked",
        }
    }
}
pub(super) struct Dimensions {
    allocation: &'static str,
    effects: &'static str,
    api: &'static str,
    sync: &'static str,
    panic: &'static str,
}
impl Dimensions {
    pub fn report(&self) -> Value {
        json!({"allocation":self.allocation,"effects":self.effects,"api":self.api,"synchronization":self.sync,"panic":self.panic})
    }
}
pub(super) struct Assessment {
    pub class: u8,
    pub priority: u8,
    pub cost: String,
    pub dimensions: Dimensions,
    pub tier: SafetyTier,
    pub risks: Vec<&'static str>,
}

// A checked-in output is editable, unlike OUT_DIR. Move it out of the
// local tier on an explicit marker in the header, never on a filename
// guess or a string literal elsewhere in the program.
fn generated_header(src: &str) -> bool {
    src.trim_start_matches('\u{feff}')
        .lines()
        .take(12)
        .map(str::trim)
        .take_while(|line| line.is_empty() || line.starts_with("//") || line.starts_with("/*"))
        .filter(|line| !line.starts_with("///") && !line.starts_with("//!"))
        .any(|line| {
            let comment = line.trim_start_matches('/').trim_start_matches('*').trim();
            comment.split_whitespace().any(|word| word == "@generated")
                || (comment.contains("generated") && comment.contains("DO NOT EDIT"))
        })
}

pub(super) fn assess(c: &Candidate) -> Assessment {
    use CandidateKind::*;
    let public = c.edits.iter().find_map(|e| e.api.as_deref());
    let sig = c.edits.iter().any(|e| e.signature.is_some());
    let mut d = Dimensions {
        allocation: "No explicit copy",
        effects: "No reorder",
        api: if sig {
            "Internal signature"
        } else {
            "No signature change"
        },
        sync: "Unchanged",
        panic: "No added check",
    };
    let mut risks = vec![];
    let mut tier = SafetyTier::Local;
    let (class, mut priority, label) = match c.kind {
        Borrow => (0, 0, "borrow · no explicit copy"),
        Binding => (0, 1, "binding mutability"),
        Signature => (2, 3, "signature change"),
        RemoveCopy
            if c.edits.iter().any(|e| {
                matches!(
                    e.before(),
                    ".to_string()" | ".to_owned()" | ".into_owned()" | ".to_vec()"
                )
            }) =>
        {
            tier = SafetyTier::Review;
            d.allocation = "Conversion may still allocate";
            d.effects = "Conversion or drop timing may change";
            risks.push("An implicit conversion, including From at a ? operator, may still allocate. Check the concrete types.");
            (0, 0, "remove explicit conversion · may still allocate")
        }
        RemoveCopy => {
            d.allocation = "Removes an explicit clone";
            d.effects = "Ownership or drop timing may change";
            risks.push("Clone may have side effects. Check ownership and destruction timing.");
            (0, 0, "remove explicit clone")
        }
        Field => {
            tier = SafetyTier::Review;
            d.effects = "Bypasses a method";
            risks.push("Review the field operation if the method enforces an invariant.");
            (2, 4, "direct field access")
        }
        Measure => {
            d.allocation = "Scalar result";
            d.effects = "Reads before transfer";
            if c.edits.iter().skip(1).any(|e| e.before().starts_with('*')) {
                tier = SafetyTier::Review;
                d.sync = "Preserves the original guard transfer";
                risks.push(
                    "Uses the value seen while the guard was held. Later updates are not included.",
                );
            } else {
                risks.push("The method runs earlier. Check for custom methods with side effects or a value that can change during the transfer.");
            }
            if c.edits.iter().any(|e| e.before().ends_with(".clone()")) {
                risks.push("The alternate feature branch now moves the original. Check both configurations.");
            }
            (0, 2, "save a scalar · no added clone")
        }
        Snapshot => {
            d.allocation = "Local value";
            d.effects = "Reads before the change";
            (3, 5, "local snapshot · check value size")
        }
        Order => {
            d.effects = "Binding order changes";
            risks.push("Check the drop order of the bindings.");
            (1, 6, "binding order changes")
        }
        Entry => {
            d.allocation = "Key may allocate on a hit";
            d.effects = "Key evaluated on every lookup";
            risks.push("The key moves into entry even on a hit. Constructing it may allocate.");
            (3, 7, "entry · key may allocate on a hit")
        }
        Clone | Owned => {
            d.allocation = "May allocate";
            d.effects = "Copies a value";
            risks.push("Copy cost and behavior depend on the type. A shared handle may still alias the original.");
            (
                4,
                if c.kind == Owned { 9 } else { 8 },
                if c.kind == Clone {
                    "clone · may allocate"
                } else {
                    "owned copy · may allocate"
                },
            )
        }
        Split => {
            d.panic = "Boundary must be in bounds";
            (3, 2, "split_at_mut · check the boundary")
        }
        Retain => {
            d.effects = "Filters entries in place";
            risks.push(
                "Check predicate effects and removal order. The closure runs once per entry.",
            );
            (3, 4, "retain · filters in place")
        }
        Initialize => {
            d.effects = "Constructs only on a miss";
            (3, 4, "lazy initialization")
        }
        Disjoint => {
            tier = SafetyTier::Review;
            d.panic = "Overlapping or invalid indices";
            risks.push("Check bounds and distinct indices. The proposed access can panic.");
            (3, 34, "disjoint access · check bounds and overlap")
        }
        Drop | Scope => {
            tier = SafetyTier::Review;
            d.effects = "Earlier drop";
            d.sync = "May release a lock earlier";
            risks.push("Check destructor order and whether the critical section must cover the later operation.");
            (
                1,
                35,
                if c.kind == Scope {
                    "scope change · earlier drop"
                } else {
                    "earlier drop"
                },
            )
        }
        Move => {
            tier = SafetyTier::Review;
            d.effects = "Moves captures";
            risks.push("Captured data may no longer be available to the caller.");
            (1, 36, "moves captures")
        }
        Take => {
            tier = SafetyTier::Review;
            d.effects = "Replaces stored value";
            d.allocation = "Default may allocate";
            risks.push("The caller will see None or a default value in place of the original.");
            (3, 37, "take · leaves a default or None")
        }
        Arc => {
            tier = SafetyTier::Review;
            d.sync = "Atomic reference counts";
            d.allocation = "Shared allocation";
            risks.push("Arc adds atomic reference counting. Access to the value still needs synchronization.");
            (5, 38, "shared ownership · atomic counts")
        }
        ThreadScope => {
            tier = SafetyTier::Review;
            d.sync = "Joins threads at scope exit";
            d.panic = "Child panic may propagate";
            d.effects = "Waits before returning";
            risks.push("Joining may block, change scheduling, or propagate a panic.");
            (5, 39, "scoped threads · waits at scope exit")
        }
        Compiler => {
            tier = SafetyTier::Review;
            d.allocation = "Unknown";
            d.effects = "Inspect compiler edit";
            risks.push("Check the effects of this compiler suggestion in the diff.");
            (2, 40, "review compiler edit")
        }
        EarlyRead => {
            tier = SafetyTier::Review;
            d.effects = "Evaluates the read earlier";
            d.panic = "Bounds checks may run earlier";
            risks.push("The value is read once before the other operation. Check when the read and any bounds checks should happen.");
            (3, 23, "save the input · check timing")
        }
        Argument => {
            tier = SafetyTier::Review;
            d.effects = "Evaluates the argument before the receiver";
            d.panic = "Receiver checks may run later";
            risks.push(
                "Check evaluation order, including any index or bounds check on the receiver.",
            );
            (3, 22, "compute the argument first")
        }
        MoveValue => {
            d.effects = "Transfers ownership";
            risks.push("The value now lives inside the box. Check when the value will be dropped.");
            (1, 4, "move the value into the box")
        }
        Temporary => {
            tier = SafetyTier::Review;
            d.effects = "Longer-lived temporary";
            risks.push("The binding keeps the value alive longer. Check evaluation order and when its destructor should run.");
            (1, 21, "named temporary · later drop")
        }
        Reuse => {
            tier = SafetyTier::Review;
            d.effects = "Uses an existing reference";
            risks.push("Confirm the reference points to the intended value, including inside the callback or macro.");
            (0, 20, "reuse the existing borrow")
        }
        Lookup => {
            tier = SafetyTier::Review;
            d.effects = "Reads by shared iteration";
            d.panic = "Index must still be valid";
            risks.push("Check the index comes from the same unmodified collection. Only the return path borrows it mutably.");
            (3, 25, "borrow mutably at the return")
        }
        Delay => {
            tier = SafetyTier::Review;
            d.effects = "Borrow starts later";
            risks.push("The read stays before the later use. Check any effects of evaluating the binding later.");
            (1, 28, "delay the borrow · check the binding")
        }
        EffectOrder => {
            tier = SafetyTier::Review;
            d.effects = "Order of effects changes";
            risks.push("Statements run in a different order. Output, mutations and observed values can change.");
            (1, 50, "order of effects changes")
        }
    };
    let mut cost = label.to_owned();
    if let Some(pkg) = public {
        tier = SafetyTier::Review;
        d.api = "Public API · workspace only";
        risks.push("External consumers are outside the workspace check. Review compatibility before changing a public signature.");
        priority = priority.max(30);
        let tag = format!("API of {pkg} changes");
        cost = if c.kind == Signature {
            tag
        } else {
            format!("{cost} · {tag}")
        };
    }
    if c.edits.iter().any(|e| generated_header(&e.original)) {
        tier = SafetyTier::Review;
        cost.push_str(" · generated file");
        risks.push("A file header marks this Rust code as generated. Update the generator or the next build may overwrite this change.");
    }
    Assessment {
        class,
        priority,
        cost,
        dimensions: d,
        tier,
        risks,
    }
}

pub(super) fn library(meta: &Value, package: Option<&str>, file: &str) -> bool {
    let Some(package) = package else {
        return true;
    };
    let Some(pkg) = list(&meta["packages"])
        .iter()
        .find(|p| p["name"] == package)
    else {
        return true;
    };
    let path = Path::new(name(&meta["workspace_root"])).join(file);
    let mut lib = false;
    for target in list(&pkg["targets"]) {
        let library = list(&target["kind"]).iter().any(|k| {
            matches!(
                name(k),
                "lib" | "rlib" | "dylib" | "proc-macro" | "cdylib" | "staticlib"
            )
        });
        if Path::new(name(&target["src_path"])) == path {
            return library;
        }
        lib |= library;
    }
    // A non-root module can be shared or included by path. Assume possible
    // exposure when we cannot prove the module is internal.
    lib
}

// A multipart compiler suggestion introducing one lifetime in a single
// signature can resolve E0106 without copying the return value. Require one
// fresh declaration and matching annotations after reference tokens. Other
// substitutions (especially 'static and changes to bounds) stay in review.
fn names_one_lifetime(edits: &[Edit]) -> bool {
    let [first, refs @ ..] = edits else {
        return false;
    };
    if refs.len() < 2
        || first.fn_start.is_none()
        || first.signature.is_none()
        || !first.range.is_empty()
    {
        return false;
    }
    let Ok(generic) = syn::parse_str::<syn::Generics>(&first.replacement) else {
        return false;
    };
    let Some(syn::GenericParam::Lifetime(param)) = generic.params.first() else {
        return false;
    };
    if generic.params.len() != 1
        || !param.bounds.is_empty()
        || !param.attrs.is_empty()
        || param.lifetime.ident == "static"
        || param.lifetime.ident == "_"
    {
        return false;
    }
    refs.iter().all(|e| {
        e.file == first.file
            && e.fn_start == first.fn_start
            && e.signature.is_some()
            && e.range.is_empty()
            && e.original[..e.range.start].ends_with('&')
            && syn::parse_str::<syn::Lifetime>(&e.replacement)
                .is_ok_and(|lt| lt.ident == param.lifetime.ident)
    })
}

pub(super) fn prepare(
    ctx: &mut Lab<'_>,
    c: &mut Candidate,
    cache: &mut BTreeMap<String, Vec<Function>>,
) {
    c.edits
        .sort_by(|a, b| (&a.file, a.range.start).cmp(&(&b.file, b.range.start)));
    for e in &mut c.edits {
        let src = &e.original;
        e.hash = ctx
            .hashes
            .entry(e.file.clone())
            .or_insert_with(|| apply::hash(src.as_bytes()))
            .clone();
        let fns = cache
            .entry(e.file.clone())
            .or_insert_with(|| functions(src));
        if let Some(f) = find(fns, e.range.start) {
            e.fn_start = Some(f.start);
            e.opaque = f.opaque || e.range.end > f.end;
            if e.range.start < f.body {
                let public = f.public && library(ctx.meta, ctx.package(&e.file), &e.file);
                e.signature = Some(public);
                if public {
                    e.api = Some(ctx.package(&e.file).unwrap_or("workspace library").into());
                }
            }
        }
    }
    if c.kind == Kind::Compiler && c.origin == "rustc" && names_one_lifetime(&c.edits) {
        c.kind = Kind::Signature;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_output_requires_an_explicit_leading_marker() {
        assert!(generated_header(
            "// This file is @generated by an external tool.\nfn run(){}"
        ));
        assert!(generated_header(
            "\u{feff}// Code generated by mytool. DO NOT EDIT.\r\n"
        ));
        assert!(!generated_header("fn run() {println!(\"// @generated\")}"));
        assert!(!generated_header(
            "/// Test the @generated marker\nfn run(){}"
        ));
    }
    #[test]
    fn visibility_and_binding_order() {
        let fs =
            functions("mod inside {pub fn internal(){} } pub mod exposed{pub fn external(){} }");
        assert!(!fs[0].public && fs[1].public);
        for (src, want) in [
            ("{let x=||println!(\"later\");let y=&z;}", Kind::Order),
            ("{let x=1;println!(\"now\");}", Kind::EffectOrder),
            ("{let x=1;let y=map[k];}", Kind::EffectOrder),
            ("{let x=foo()?;let y=value;}", Kind::EffectOrder),
        ] {
            assert_eq!(
                order(&syn::parse_str::<syn::Block>(src).unwrap().stmts),
                want
            );
        }
    }
}
