use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

fn greeting(name: String) -> impl Future<Output = String> {
    async { format!("Hello {name}") }
}

struct Ready;
impl Wake for Ready {
    fn wake(self: Arc<Self>) {}
}

fn main() {
    let waker = Waker::from(Arc::new(Ready));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(greeting(String::from("Ada")));
    let Poll::Ready(text) = future.as_mut().poll(&mut context) else {
        panic!("no suspension expected")
    };
    println!("{text}");
}
