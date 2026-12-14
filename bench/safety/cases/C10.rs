fn main() {
    let mut words = vec!["first".to_string()];
    let first = &words[0];
    words.push("last".into());
    println!("{first} len={}", words.len());
}
