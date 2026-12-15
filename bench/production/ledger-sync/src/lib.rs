//! Small, deterministic test fixture. It deliberately holds an in-memory
//! transaction across a local channel request. A live payment service would
//! need durable idempotency and recovery, neither exercised by this fixture.
use rusqlite::{params, Connection};
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

include!(concat!(env!("OUT_DIR"), "/schema.rs"));

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transfer {
    pub id: i64,
    pub memo: String,
}

pub struct RemoteRequest {
    pub transfer: Transfer,
    pub reply: oneshot::Sender<bool>,
}

#[derive(Serialize, Debug)]
pub struct SettlementReceipt {
    pub id: i64,
    pub attempts: usize,
    pub committed: bool,
}

/// ```
/// let db = ledger_sync::memory().unwrap();
/// let rows: usize = db.query_row("SELECT COUNT(*) FROM transfers", [], |row| row.get(0)).unwrap();
/// assert_eq!(rows, 0);
/// ```
pub fn memory() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(DDL)?;
    Ok(db)
}

pub async fn settle(
    db: &mut Connection,
    remote: mpsc::Sender<RemoteRequest>,
    transfer: Transfer,
    limit: usize,
) -> Result<SettlementReceipt> {
    let tx = db.transaction()?;
    let id = transfer.id;
    tx.execute(
        "INSERT INTO transfers (id, memo) VALUES (?1, ?2)",
        params![id, transfer.memo],
    )?;
    for attempts in 1..=limit {
        let sender = remote.clone();
        let attempt_transfer = transfer.clone();
        let sent = tokio::spawn(async move {
            let (reply, result) = oneshot::channel();
            let request = RemoteRequest {
                transfer: attempt_transfer,
                reply,
            };
            sender.send(request).await.is_ok() && result.await == Ok(true)
        })
        .await?;
        if sent {
            tx.commit()?;
            return Ok(SettlementReceipt {
                id,
                attempts,
                committed: true,
            });
        }
    }
    drop(tx);
    Ok(SettlementReceipt {
        id,
        attempts: limit,
        committed: false,
    })
}

pub fn mock(
    failures: usize,
) -> (
    mpsc::Sender<RemoteRequest>,
    tokio::task::JoinHandle<Vec<Transfer>>,
) {
    let (sender, mut inbox) = mpsc::channel::<RemoteRequest>(1);
    let worker = tokio::spawn(async move {
        let mut received = Vec::new();
        while let Some(request) = inbox.recv().await {
            received.push(request.transfer);
            request.reply.send(received.len() > failures).unwrap();
        }
        received
    });
    (sender, worker)
}
