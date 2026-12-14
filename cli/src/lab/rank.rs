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
struct Functions(Vec<Function>);
impl<'ast> Visit<'ast> for Functions {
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
            public: matches!(vis, syn::Visibility::Public(_)),
        });
    }
}
pub(super) fn functions(source: &str) -> Vec<Function> {
    let mut f = Functions(vec![]);
    if let Ok(ast) = syn::parse_file(source) {
        f.visit_file(&ast)
    }
    f.0
}
pub(super) fn find(fs: &[Function], n: usize) -> Option<&Function> {
    fs.iter()
        .filter(|f| f.contains(n))
        .min_by_key(|f| f.end - f.start)
}
pub(super) fn signature(e: &Value) -> Option<bool> {
    e["signature"].as_bool()
}
pub(super) fn classify(c: &Candidate) -> (u8, String, u8) {
    let inserts = |s: &str| {
        c.edits.iter().any(|e| {
            name(&e["replacement"]).matches(s).count() > name(&e["before"]).matches(s).count()
        })
    };
    let public = c.edits.iter().any(|e| signature(e) == Some(true));
    let sig = c.edits.iter().any(|e| signature(e).is_some());
    let copying = [
        ".clone(",
        "Clone::clone(",
        ".to_owned(",
        "ToOwned::to_owned",
        ".to_vec(",
        ".to_string(",
        "String::from(",
        ".cloned(",
    ]
    .iter()
    .any(|s| inserts(s));
    let mut cost;
    let class;
    let mut priority = 0;
    if inserts("thread::scope") || inserts("Arc::") || inserts("sync::Arc") {
        class = 5;
        cost = if inserts("thread::scope") {
            "scoped threads · waits at scope exit"
        } else {
            "shared ownership · atomic counts"
        }
        .to_owned();
    } else if copying {
        class = 4;
        cost = if inserts(".clone(") || inserts(".cloned(") {
            "clone · may allocate"
        } else {
            "owned copy · may allocate"
        }
        .to_owned();
    } else if inserts("get_disjoint_mut(") || inserts("split_at_mut(") {
        class = 3;
        cost = "disjoint access · check bounds and overlap".into();
    } else if inserts(".entry(") {
        class = 3;
        cost = "entry API · key moves".into();
    } else if inserts("mem::take(") || inserts(".take(") {
        class = 3;
        cost = "take · leaves a default or None".into();
    } else if sig {
        class = 2;
        cost = if public {
            "public API change"
        } else {
            "signature change"
        }
        .to_owned();
    } else if c.edits.iter().any(|e| {
        let (old, new) = (name(&e["before"]), name(&e["replacement"]));
        old.split_once('.').is_some_and(|(obj, m)| {
            m.contains('(') && new.contains(&format!("{obj}.")) && !new.contains(old)
        }) && !old.contains(';')
            && !new.contains(".iter")
            && !new.contains(".as_")
    }) {
        class = 2;
        cost = "direct field access".into();
    } else if c.edits.iter().any(|e| {
        matches!(
            name(&e["replacement"]),
            "iter" | "iter_mut" | "as_ref" | "as_deref" | "as_mut" | "as_deref_mut"
        )
    }) || inserts(".iter(")
        || inserts(".iter_mut(")
        || inserts(".as_ref(")
        || inserts(".as_deref(")
        || inserts("ref ")
        || inserts("&")
        || c.edits.iter().any(|e| {
            name(&e["before"]).contains("into_iter") && name(&e["replacement"]).contains("iter")
        })
    {
        class = 0;
        cost = "borrow · no explicit copy".into();
    } else if inserts("drop(") {
        class = 1;
        cost = "earlier drop".into();
    } else if c.edits.iter().any(|e| {
        let (old, new) = (name(&e["before"]), name(&e["replacement"]));
        let mut a = old.split_whitespace().collect::<Vec<_>>();
        let mut b = new.split_whitespace().collect::<Vec<_>>();
        a.sort_unstable();
        b.sort_unstable();
        a == b && old != new && old.contains(';')
    }) {
        class = 1;
        let effects = c.edits.iter().any(|e| {
            let s = name(&e["before"]);
            s.contains('(') || s.contains('!') || s.contains('=')
        });
        cost = if effects {
            "order of effects changes"
        } else {
            "statement order changes"
        }
        .to_owned();
        if effects {
            priority = 5
        }
    } else if inserts("let ")
        && c.edits
            .iter()
            .any(|e| name(&e["replacement"]).contains('.'))
    {
        class = 3;
        cost = "local snapshot · check value size".into();
    } else if inserts("move ") {
        class = 1;
        cost = "moves captures".into();
    } else if c
        .edits
        .iter()
        .any(|e| name(&e["before"]).contains('(') && name(&e["replacement"]).contains('.'))
    {
        class = 2;
        cost = "direct field access".into();
    } else if inserts("{") || inserts("}") {
        class = 1;
        cost = "scope change · earlier drop".into();
    } else if inserts("mut ") {
        class = 0;
        cost = "binding mutability".into();
    } else {
        class = 2;
        cost = "review changed use".into();
    }
    if public && class != 2 {
        cost.push_str(" · public API change")
    }
    (
        class,
        cost,
        if priority == 0 { class * 2 } else { priority },
    )
}
pub(super) fn prepare(
    ctx: &Lab<'_>,
    c: &mut Candidate,
    cache: &mut BTreeMap<String, Vec<Function>>,
) {
    for e in &mut c.edits {
        let file = name(&e["file"]).to_owned();
        let src = name(&e["original"]);
        let start = e["start"].as_u64().unwrap() as usize;
        let hash = apply::hash(src.as_bytes());
        let line = src[..start].matches('\n').count() + 1;
        let col = src[..start].rsplit('\n').next().unwrap().chars().count() + 1;
        let fns = cache.entry(file.clone()).or_insert_with(|| functions(src));
        if let Some(f) = find(fns, start) {
            e["fn_start"] = json!(f.start);
            if f.opaque || e["end"].as_u64().unwrap_or(u64::MAX) > f.end as u64 {
                e["opaque"] = json!(true);
            }
            if start < f.body {
                e["signature"] = json!(f.public);
                if f.public {
                    e["api"] = json!(ctx.package(&file));
                }
            }
        }
        e["line"] = json!(line);
        e["col"] = json!(col);
        e["hash"] = json!(hash);
    }
}
