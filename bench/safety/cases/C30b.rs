fn make_badge(_prefix: &str, id: u32) -> &str {
    let s = format!("badge-{id}");
    s.as_str()
}
fn main() {
    println!("{}", make_badge("x", 1));
}
