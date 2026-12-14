use std::collections::HashMap;
fn clean(map: &mut HashMap<String, i32>) {
    for key in map.keys() {
        if key.starts_with("gone") {
            map.remove(key);
        }
    }
}
fn main() {
    let mut m = HashMap::from([("gone1".into(), 0), ("keep".into(), 7), ("gone2".into(), 1)]);
    clean(&mut m);
    println!("{} {}", m.len(), m["keep"]);
}
