// case background_batch borrowck-escaping-closure-error-1 1
use std::thread;
// failing
pub fn run(mut jobs: Vec<u8>) -> usize {
    thread::spawn(|| { jobs.push(9); jobs.len() }).join().unwrap()
}
// reference
pub fn run(mut jobs: Vec<u8>) -> usize {
    thread::spawn(move || { jobs.push(9); jobs.len() }).join().unwrap()
}
// contract
assert_eq!(run(vec![2,1]), 3);
assert_eq!(run(vec![]), 1);

// case stateful_generator borrowck-escaping-closure-error-2 1
// failing
pub fn generator(start: u32) -> Box<dyn FnMut() -> u32> {
    let mut counter = start;
    Box::new(|| { counter += 2; counter })
}
// reference
pub fn generator(start: u32) -> Box<dyn FnMut() -> u32> {
    let mut counter = start;
    Box::new(move || { counter += 2; counter })
}
// contract
let mut first = generator(7);
let mut second = generator(1);
assert_eq!((first(),second(),first()), (9,3,11));

// case delayed_tag borrowck-3 1
struct Job { name: String, sequence: u32 }
impl Job {
    fn tag(&mut self) -> String { self.sequence += 1; format!("{}:{}", self.name, self.sequence) }
}
// failing
pub fn label(name: String) -> impl FnMut() -> String {
    let mut job = Job { name, sequence: 0 };
    || job.tag()
}
// reference
pub fn label(name: String) -> impl FnMut() -> String {
    let mut job = Job { name, sequence: 0 };
    move || job.tag()
}
// contract
let mut next = label("queued".into());
assert_eq!((next(),next()), ("queued:1".into(),"queued:2".into()));

// case send_callback suggest-constrain 2
use std::future::Future;
fn needs_send(_: impl Send) {}
// failing
pub fn schedule<T: Future<Output=u8>>(build: impl Fn() -> T) -> u8 {
    needs_send(build());
    7
}
// reference
pub fn schedule<T: Future<Output=u8> + Send>(build: impl Fn() -> T) -> u8 {
    needs_send(build());
    7
}
// contract
let calls = std::cell::Cell::new(0);
assert_eq!(schedule(|| { calls.set(calls.get() + 1); std::future::ready(1) }),7);
assert_eq!(calls.get(),1);

// case locked_counter field-assign-nonsend 1
use std::sync::Mutex;
fn needs_send<T: Send>(value: T) -> T { value }
// failing
pub fn record(lock: &Mutex<usize>) -> impl std::future::Future<Output=usize> + '_ {
    needs_send(async move {
        let mut locked = lock.lock().unwrap();
        *locked += 1;
        async {}.await;
        *lock.lock().unwrap()
    })
}
// reference
pub fn record(lock: &Mutex<usize>) -> impl std::future::Future<Output=usize> + '_ {
    needs_send(async move {
        {
            let mut locked = lock.lock().unwrap();
            *locked += 1;
        }
        async {}.await;
        *lock.lock().unwrap()
    })
}
// contract
use std::{future::Future, task::{Context, Poll, Waker}};
let lock = Mutex::new(8);
let mut f = Box::pin(record(&lock));
assert_eq!(*lock.try_lock().unwrap(),8);
assert!(matches!(f.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(9)));
assert_eq!(*lock.try_lock().unwrap(),9);

// case boxed_task issue-86507 5
use std::{future::Future, pin::Pin};
// failing
pub fn read(n: usize) -> Pin<Box<dyn Future<Output=usize> + Send>> {
    let cached = std::rc::Rc::new(n);
    Box::pin(async move { *cached + 2 })
}
// reference
pub fn read(n: usize) -> Pin<Box<dyn Future<Output=usize> + Send>> {
    let cached = std::sync::Arc::new(n);
    Box::pin(async move { *cached + 2 })
}
// contract
use std::task::{Context, Poll, Waker};
let mut task = read(13);
assert_eq!(task.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(15));
