"""Independent, generated Cargo control for workspace verification.

No network, database or benchmark inputs required. Create the known-good
control first, then remove one allocation to expose a feature-gated E0502.
"""
from pathlib import Path
import json

# Explicit graph. Only orders and cli are unbuildable on the failing lane.
GRAPH = {
    "macros": [],
    "core": ["macros"],
    "catalog": ["core"],
    "codec": ["core"],
    "ledger": ["catalog", "codec"],
    "policy": ["core"],
    "routing": ["policy"],
    "audit": ["catalog"],
    "cash": ["ledger"],
    "facade": ["catalog", "routing", "cash"],
    "orders": ["facade"],
    "cli": ["orders"],
}
BROKEN = {"hub_orders", "hub_cli"}
LANE = ["--workspace", "-F", "hub_orders/labels,hub_routing/express"]
FILE = "packages/orders/src/receive.rs"
CLEAN = """use hub_facade::{Catalog, label};

#[cfg(feature = "labels")]
pub fn receive(catalog: &mut Catalog, sku: &str) -> String {
    let before = label(catalog, sku).to_owned();
    catalog.restock();
    format!("received {before}")
}

#[cfg(not(feature = "labels"))]
pub fn receive(catalog: &mut Catalog, sku: &str) -> String {
    let message = format!("received {}", label(catalog, sku));
    catalog.restock();
    message
}
"""
FAIL = CLEAN.replace("label(catalog, sku).to_owned()", "label(catalog, sku)")
CONTRACT = """
/// A label must hold the original catalog borrow through its last use.
/// ```compile_fail,E0502
/// let mut stock = hub_catalog::Catalog::default();
/// let before = hub_catalog::label(&stock, "MUG-32");
/// stock.restock();
/// println!("{before}");
/// ```
pub fn negative_contract() {}
"""


def write(root, file, body):
    path = root / file
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8", newline="\n")


def unit_tests(name):
    lines = ["use super::*;"]
    for i in range(24):
        title = f"case_{i:02}" if i else "test_roundtrip"
        if name == "orders" and i < 18:
            # Plus two integration tests and two doctests for 22 regressions.
            body = f'assert_eq!(sample("SKU-{i}"), "received SKU-{i}");'
        else:
            body = f"assert_eq!(fee({i}), {i * 3});"
        lines.append(f"#[test] fn {title}() {{ {body} }}")
    if name in ("ledger", "orders"):
        lines.append('#[test] #[ignore="manual"] fn remote() { panic!("should stay ignored"); }')
    if name == "policy":
        lines.append('#[test] #[should_panic] fn invalid() { panic!("invalid"); }')
    if name == "routing":
        lines.append('#[cfg(feature="express")] #[test] fn verify_express() { assert!(express()); }')
    return "\n".join(lines) + "\n"


def generate(root: Path):
    members = [f"packages/{name}" for name in GRAPH]
    write(root, "Cargo.toml", f"""[workspace]
resolver = "2"
members = {json.dumps(members)}
default-members = ["packages/cli", "packages/routing"]

[workspace.metadata.borrowmap.profiles.ci]
args = {json.dumps(LANE)}
""")
    for name, deps in GRAPH.items():
        dest = root / "packages" / name
        manifest = f'[package]\nname="hub_{name}"\nversion="0.1.0"\nedition="2024"\n'
        if name == "macros":
            write(dest, "Cargo.toml", manifest + "\n[lib]\nproc-macro=true\n")
            write(dest, "src/lib.rs", """use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn tracked(_: TokenStream, input: TokenStream) -> TokenStream { input }
""")
            continue
        if name in ("routing", "orders"):
            feature = "express" if name == "routing" else "labels"
            manifest += f"\n[features]\n{feature}=[]\n"
        if name == "cli":
            manifest += """
[features]
admin=[]
[[bin]]
name="hub_cli_admin"
path="src/admin.rs"
required-features=["admin"]
"""
        manifest += "\n[dependencies]\n" + "".join(f'hub_{d}={{path="../{d}"}}\n' for d in deps)
        write(dest, "Cargo.toml", manifest)
        lib = "mod amounts;\npub use amounts::fee;\n#[cfg(test)] mod tests;\n"
        if name != "core":
            # Make all declared graph edges real code paths.
            expr = " + ".join(f"hub_{dep}::fee(1)" for dep in deps)
            lib += "pub fn upstream_cost() -> u32 { " + expr + " }\n"
        doc = ""
        for kind in ("", "", "no_run"):
            doc += f'/// ```{kind}\n/// assert_eq!(hub_{name}::fee(2), 6);\n/// ```\n'
        attr = "#[hub_macros::tracked]\n" if name == "core" else ""
        write(dest, "src/amounts.rs", doc + attr + "pub fn fee(n:u32) -> u32 { n * 3 }\n")
        write(dest, "src/tests.rs", unit_tests(name))
        if name == "catalog":
            lib += "mod display;\npub use display::tag::{label, Catalog};\n"
            write(dest, "src/display/mod.rs", "pub mod tag;\n")
            write(dest, "src/display/tag.rs", """#[derive(Default)]
pub struct Catalog(bool);
impl Catalog {
    pub fn restock(&mut self) { self.0 = true; }
}
pub fn label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str {
    if catalog.0 { sku.split('-').next().unwrap() } else { sku }
}
""")
        if name == "facade":
            lib += "pub use hub_catalog::{Catalog, label};\n"
        if name == "routing":
            lib += '#[cfg(feature="express")] pub fn express() -> bool { true }\n'
        if name == "orders":
            lib += """mod receive;
pub fn sample(sku: &str) -> String {
    receive::receive(&mut hub_facade::Catalog::default(), sku)
}
"""
            write(dest, "src/receive.rs", CLEAN)
        if name == "audit":
            lib += CONTRACT
        if name == "core":
            lib += """/// ```ignore
/// panic!("manual");
/// ```
pub fn remote() {}
"""
        if name in ("orders", "cli"):
            lib += """/// ```
/// assert_eq!(hub_orders::sample("BOX-22"), "received BOX-22");
/// ```
pub fn expected() {}
"""
        if name == "cli":
            write(dest, "src/admin.rs", """fn main() {}
#[test] fn verify_admin() { assert_eq!(hub_cli::fee(2),6); }
""")
            write(dest, "src/main.rs", """fn main() { println!("{}",hub_orders::sample("BOX")); }
#[test] fn test_roundtrip() { assert_eq!(hub_cli::fee(1),3); }
""")
            write(dest, "tests/data/expected.txt", "received BOX\n")
            write(dest, "tests/command.rs", """#[test]
fn test_roundtrip() {
    let p = std::process::Command::new(env!("CARGO_BIN_EXE_hub_cli")).output().unwrap();
    assert!(p.status.success());
    assert_eq!(String::from_utf8(p.stdout).unwrap().trim(),include_str!("data/expected.txt").trim());
}
""")
        write(dest, "src/lib.rs", lib)
        for group in ("export", "input"):
            lines = [f"use hub_{name}::fee;"]
            for i in range(12):
                title = f"row_{i}" if i else "test_roundtrip"
                if name == "orders" and not i:
                    lines.append('#[test] fn test_roundtrip() { assert_eq!(hub_orders::sample("ELE-3"), "received ELE-3"); }')
                else:
                    lines.append(f"#[test] fn {title}() {{ assert_eq!(fee({i}), {i * 3}); }}")
            write(dest, f"tests/hub_{name}_{group}.rs", "\n".join(lines)+"\n")
