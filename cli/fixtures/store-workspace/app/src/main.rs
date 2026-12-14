mod report;

fn main() {
    let mut catalog = store::Catalog::default();
    let sku = "MUG-32";
    catalog.restock(sku, 1);
    report::restock_and_print(&mut catalog, sku);
}
