use store::pricing;
use store::Catalog;

pub fn restock_and_print(catalog: &mut Catalog, sku: &str) {
    let label = pricing::shelf_label(catalog, sku);
    catalog.restock(sku, 10);
    println!("restocked {label}");
}
