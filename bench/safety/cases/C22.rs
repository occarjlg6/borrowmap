use std::collections::HashSet;
fn main() {
    let mut words = HashSet::from(["old".to_string()]);
    let previous = words.get("old");
    words.insert("new".to_owned());
    println!("{} {}", previous.unwrap(), words.len());
}
