fn longest(first: &str, second: &str) -> &str {
    if first.len() >= second.len() {
        first
    } else {
        second
    }
}

fn main() {
    let short = String::from("map");
    let long = String::from("borrow");
    println!("{} {}", longest(&short, &long), longest(&long, &short));
}
