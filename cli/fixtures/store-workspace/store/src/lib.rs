use std::collections::BTreeMap;

pub mod pricing;

#[derive(Default)]
pub struct Catalog {
    stock: BTreeMap<String, u32>,
}

impl Catalog {
    pub fn find(&self, sku: &str) -> Option<&u32> {
        self.stock.get(sku)
    }

    pub fn restock(&mut self, sku: &str, quantity: u32) {
        *self.stock.entry(sku.to_owned()).or_default() += quantity;
    }
}
