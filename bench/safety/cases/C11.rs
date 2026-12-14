fn send(payload: String) {
    println!("sent: {payload}");
}
fn main() {
    let payload = String::from("payload");
    if !payload.is_empty() {
        send(payload);
    }
    println!("final: {payload}");
}
