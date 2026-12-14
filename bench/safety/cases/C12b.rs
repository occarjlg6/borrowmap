fn main() {
    let mut list = vec![String::from("old")];
    match list.first() {
        Some(head) => {
            list.push("new".into());
            println!("{head} {}", list.len());
        }
        None => (),
    }
}
