use std::sync::Mutex;
fn finish(m: Mutex<Vec<i32>>) -> Vec<i32> {
    m.into_inner().unwrap()
}
fn main() {
    let lock = Mutex::new(vec![1, 2]);
    let mut g = lock.lock().unwrap();
    g.push(3);
    let out = finish(lock);
    println!("{out:?}");
}
