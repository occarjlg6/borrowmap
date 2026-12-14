fn consume(_: String) {}
fn wrong() {
    let _: u32 = false;
}
fn log_0(s: String) {
    consume(s);
    println!("{s}");
}
fn log_1(s: String) {
    consume(s);
    println!("{s}");
}
fn log_2(s: String) {
    consume(s);
    println!("{s}");
}
fn log_3(s: String) {
    consume(s);
    println!("{s}");
}
fn log_4(s: String) {
    consume(s);
    println!("{s}");
}
fn log_5(s: String) {
    consume(s);
    println!("{s}");
}
fn main() {}
