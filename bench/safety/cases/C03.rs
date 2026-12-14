fn append(target: Option<&mut String>, suffix: &str) {
    if let Some(s) = target {
        s.push_str(suffix);
    }
}
fn main() {
    let mut title = String::from("Rust");
    let opt = Some(&mut title);
    append(opt, "!");
    append(opt, "?");
    println!("{title}");
}
