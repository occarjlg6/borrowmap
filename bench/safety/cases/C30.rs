fn local() -> &str {
    let label = String::from("unknown");
    &label
}

fn main() {
    println!("{}", local());
}
