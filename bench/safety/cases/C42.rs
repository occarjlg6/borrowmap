use std::thread;
fn main() {
    let data = vec![1, 2, 3];
    let a = thread::spawn(|| {
        assert_eq!(data.iter().sum::<i32>(), 6);
    });
    let b = thread::spawn(|| {
        assert_eq!(data.len(), 3);
    });
    a.join().unwrap();
    b.join().unwrap();
    println!("sum? {}", data.iter().sum::<i32>());
}
