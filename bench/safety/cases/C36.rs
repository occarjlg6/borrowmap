fn head(values: &[String]) -> &str {
    &values[0]
}
fn main() {
    let mut values = vec![String::from("first")];
    let before = head(&values);
    values[0] = String::from("second");
    println!("{before} {}", values[0]);
}
