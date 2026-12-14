fn increment(v: &mut [i32], mid: usize) {
    let a = &v[..mid];
    let b = &mut v[mid..];
    for (x, y) in b.iter_mut().zip(a.iter()) {
        *x += *y;
    }
}
fn main() {
    let mut data = vec![1, 2, 3, 4];
    increment(&mut data, 2);
    increment(&mut data, 0);
    increment(&mut data, 4);
    println!("{data:?}");
}
