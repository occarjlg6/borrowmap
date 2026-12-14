fn transfer(v: &mut [i32], i: usize, j: usize) {
    assert_ne!(i, j);
    let a = &mut v[i];
    let b = &mut v[j];
    *a -= 1;
    *b += 1;
}
fn main() {
    let mut v = vec![5, 7, 9];
    transfer(&mut v, 2, 0);
    transfer(&mut v, 0, 1);
    println!("{v:?}");
}
