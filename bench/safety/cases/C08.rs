fn main() {
    let mut count = 10i32;
    let snapshot = &count;
    count = 20;
    println!("before={snapshot} after={count}");
}
