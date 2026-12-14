fn main() {
    let mut log = vec![];
    let data = [1, 2, 3];
    let iter = data.iter().map(|n| {
        log.push(*n);
        n * 2
    });
    println!("before: {}", log.len());
    let output = iter.collect::<Vec<_>>();
    println!("after: {} {output:?}", log.len());
}
