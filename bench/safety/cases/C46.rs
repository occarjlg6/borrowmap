#[cfg(feature = "metrics")]
fn count(key: String) {
    println!("record {key}");
}

fn main() {
    let key = String::from("latency");
    #[cfg(feature = "metrics")]
    count(key);
    println!("commit {key}");
}
