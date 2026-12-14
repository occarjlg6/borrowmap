fn log(value: String) {
    println!("{value}");
}
fn main() {
    let entrée = String::from("café → λ");
    log(entrée);
    println!("done: {entrée}");
}
