fn display<'a>(s: &'a str) -> Box<dyn std::fmt::Display> {
    Box::new(s)
}
fn main() {
    let name = String::from("hi");
    println!("{}", display(&name));
}
