use ledger_sync::{memory, mock, settle, Transfer};

async fn exercise(failures: usize, limit: usize, attempts: usize, committed: bool) {
    let mut db = memory().unwrap();
    let (remote, worker) = mock(failures);
    let transfer = Transfer {
        id: 7,
        memo: "£19 · café".into(),
    };
    let receipt = settle(&mut db, remote, transfer.clone(), limit)
        .await
        .unwrap();
    assert_eq!(worker.await.unwrap(), vec![transfer.clone(); attempts]);
    assert_eq!(
        serde_json::to_string(&receipt).unwrap(),
        format!(r#"{{"id":7,"attempts":{attempts},"committed":{committed}}}"#)
    );
    let rows: usize = db
        .query_row("SELECT COUNT(*) FROM transfers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, usize::from(committed));
    if committed {
        let memo: String = db
            .query_row("SELECT memo FROM transfers WHERE id=7", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(memo, transfer.memo);
        #[cfg(feature = "audit-schema")]
        assert_eq!(
            db.query_row("SELECT audited FROM transfers", [], |row| row
                .get::<_, u8>(0))
                .unwrap(),
            1
        );
    }
}

#[tokio::test]
async fn retry_then_commit() {
    exercise(1, 3, 2, true).await;
}

#[tokio::test]
async fn rollback_on_exhaustion() {
    exercise(4, 3, 3, false).await;
}

#[tokio::test]
async fn no_attempts_no_charge() {
    exercise(0, 0, 0, false).await;
}
