use ledger_sync::SettlementReceipt;

pub fn status(receipt: &SettlementReceipt) -> &'static str {
    if receipt.committed {
        "settled"
    } else {
        "rolled back"
    }
}

#[test]
fn declined() {
    assert_eq!(
        status(&SettlementReceipt {
            id: 7,
            attempts: 2,
            committed: false
        }),
        "rolled back"
    );
}
