fn main() {
    let mut buckets = vec![vec![1, 2, 3]];
    if let Some(first) = buckets.first() {
        buckets.push(vec![]);
        println!("{} {}", first.len(), buckets.len());
    }
}
