fn main() {
    let words = vec![String::from("rust"), String::from("map")];
    for w in words {
        println!("{w}");
    }
    println!("size {}", words.len());
}
