use std::collections::HashMap;
fn lookup(cache: &mut HashMap<String, usize>, key: String) -> &mut usize {
    if let Some(value) = cache.get_mut(&key) {
        return value;
    }
    cache.insert(key.clone(), 42);
    cache.get_mut(&key).unwrap()
}
fn main() {
    let mut m = HashMap::from([("hit".into(), 7)]);
    *lookup(&mut m, "hit".into()) += 1;
    *lookup(&mut m, "new".into()) += 1;
    println!("{} {}", m["hit"], m["new"]);
}
