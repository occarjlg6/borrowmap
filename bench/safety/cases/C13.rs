fn render(template: String) {
    println!("{template}");
}
fn main() {
    let template = "a".to_string();
    for _ in 0..3 {
        render(template);
    }
}
