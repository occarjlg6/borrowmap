//! Produce labels and prices for the inventory report.

use super::Catalog;

/// Known stock uses the prefix printed on the shelf.
/// For a new item, print its full identifier.
///
/// A product can appear in more than one colour. The suffix distinguishes
/// variants that share a shelf.
pub fn shelf_label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str {
    let known = catalog.find(sku).is_some();
    let short = sku.split('-').next().unwrap_or(sku);
    if known { short } else { sku }
}

/// Price after a discount, in whole cents.
pub fn discounted(price_cents: u64, percent: u64) -> u64 {
    price_cents / 100 * (100 - percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_items_have_short_labels() {
        let mut catalog = Catalog::default();
        let sku = "MUG-32";
        assert_eq!(shelf_label(&catalog, sku), "MUG-32");
        catalog.restock(sku, 2);
        assert_eq!(shelf_label(&catalog, sku), "MUG");
    }

    #[test]
    fn a_discount_keeps_the_cents() {
        // A 15 percent discount on $19.99 should give $16.99.
        assert_eq!(discounted(1999, 15), 1699);
    }
}
