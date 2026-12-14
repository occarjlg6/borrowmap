use wire::Payload;

fn use_val(s: String) {
    println!("{s}");
}

fn main() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let msg = rt.block_on(async {
        let (send, mut recv) = tokio::sync::mpsc::channel(1);
        tokio::spawn(async move {
            send.send(Payload {
                name: "test".into(),
            })
            .await
            .unwrap();
        });
        recv.recv().await.unwrap().name
    });
    use_val(msg);
}
