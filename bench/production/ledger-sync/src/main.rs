use ledger_sync::{memory, mock, settle, Transfer};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut db = memory()?;
    let (remote, worker) = mock(1);
    let transfer = Transfer {
        id: 7,
        memo: "transfer".into(),
    };
    let receipt = settle(&mut db, remote, transfer, 3).await?;
    assert_eq!(worker.await?.len(), 2);
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}
