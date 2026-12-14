use std::future::Future;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
async fn update(m: &Mutex<i32>) {
    let mut guard = m.lock().unwrap();
    *guard += 1;
    async {}.await;
}
fn run(f: impl Send + Future<Output = ()>) {
    let mut f = std::pin::pin!(f);
    assert_eq!(
        f.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(())
    );
}
fn main() {
    let m = Mutex::new(1);
    run(update(&m));
    println!("{}", m.into_inner().unwrap());
}
