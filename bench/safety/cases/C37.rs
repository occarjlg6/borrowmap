fn main() {
    let mut total = 0;
    let mut add = |amount: i32| total += amount;
    let mut sub = |amount: i32| total -= amount;
    add(10);
    sub(3);
    println!("{total}");
}
