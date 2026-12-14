// case used_after_extract issue-66958-non-copy-infered-type-arg 0
struct Packet<T> { data: T, ready: bool }
fn show<T: AsRef<str>>(text: T) -> usize { text.as_ref().len() }
fn deliver(packet: Packet<String>) -> String { assert!(packet.ready); packet.data }
// failing
pub fn send(msg: String) -> (usize,String) {
    let packet = Packet { data: msg, ready: true };
    let bytes = show(packet.data);
    (bytes, deliver(packet))
}
// reference
pub fn send(msg: String) -> (usize,String) {
    let packet = Packet { data: msg, ready: true };
    let bytes = show(&packet.data);
    (bytes, deliver(packet))
}
// contract
assert_eq!(send("é".into()), (2,"é".into()));

// case boxed_samples borrowck-consume-unsize-vec 2
// failing
fn total(data: Box<[u16]>) -> u16 { data.iter().sum() }
pub fn repeat(data: Box<[u16;2]>) -> u16 {
    total(data) + total(data)
}
// reference
fn total(data: &[u16]) -> u16 { data.iter().sum() }
pub fn repeat(data: Box<[u16;2]>) -> u16 {
    total(&*data) + total(&*data)
}
// contract
assert_eq!(repeat(Box::new([2,5])),14);

// case combine_scores borrowck-loan-in-overloaded-op 4
#[derive(Clone, Debug)]
struct Score(Box<i64>);
impl std::ops::Add for Score {
    type Output = i64;
    fn add(self, right: Self) -> i64 { *self.0 + *right.0 }
}
// failing
pub fn double(n: i64) -> i64 {
    let value = Score(Box::new(n));
    value + value
}
// reference
pub fn double(n: i64) -> i64 {
    let value = Score(Box::new(n));
    value.clone() + value
}
// contract
assert_eq!((double(-2),double(5)),(-4,10));

// case repeat_future cloning-in-async-block-121547 4
async fn consume(s: String) -> usize { s.len() }
// failing
pub async fn post_all(topic: String) -> usize {
    let mut total = 0;
    for _ in 0..3 {
        total += async { consume(topic).await }.await;
    }
    total
}
// reference
pub async fn post_all(topic: String) -> usize {
    let mut total = 0;
    for _ in 0..3 {
        total += async { consume(topic.clone()).await }.await;
    }
    total
}
// contract
use std::{future::Future,task::{Context,Poll,Waker}};
let mut all=Box::pin(post_all("log".into()));
assert_eq!(all.as_mut().poll(&mut Context::from_waker(Waker::noop())),Poll::Ready(9));

// case fallible_entry moved-into-question-mark 3
// failing
pub fn classify(entry: Result<String, u8>) -> Result<String, u8> {
    if entry?.starts_with('.') { return Ok(String::new()); }
    Ok(entry?)
}
// reference
pub fn classify(entry: Result<String, u8>) -> Result<String, u8> {
    let name = entry?;
    if name.starts_with('.') { return Ok(String::new()); }
    Ok(name)
}
// contract
assert_eq!(classify(Ok(".git".into())),Ok(String::new()));
assert_eq!(classify(Ok("notes".into())),Ok("notes".into()));
assert_eq!(classify(Err(7)),Err(7));

// case channel_fanout moved-value-in-thread-loop-12041 0
// failing
pub fn transmit() -> Vec<i32> {
    let (sender, inbox) = std::sync::mpsc::channel();
    for i in 1..=4 {
        let local = sender;
        local.send(i).unwrap();
    }
    inbox.try_iter().collect()
}
// reference
pub fn transmit() -> Vec<i32> {
    let (sender, inbox) = std::sync::mpsc::channel();
    for i in 1..=4 {
        let local = &sender;
        local.send(i).unwrap();
    }
    inbox.try_iter().collect()
}
// contract
assert_eq!(transmit(), [1,2,3,4]);

// case enum_action closure-origin-multi-variant-diagnostics 0
pub enum Mode { Idle, Sent(u8) }
fn once(mut f: impl FnMut()) { f() }
// failing
pub fn advance(mut mode: Mode) -> u8 {
    let mut step = || if let Mode::Sent(n) = &mut mode { *n += 2; };
    once(step);
    once(step);
    if let Mode::Sent(n) = mode { n } else { 0 }
}
// reference
pub fn advance(mut mode: Mode) -> u8 {
    let mut step = || if let Mode::Sent(n) = &mut mode { *n += 2; };
    once(&mut step);
    once(step);
    if let Mode::Sent(n) = mode { n } else { 0 }
}
// contract
assert_eq!(advance(Mode::Sent(2)),6);
assert_eq!(advance(Mode::Idle),0);

// case nested_action closure-origin-struct-diagnostics 0
struct Key { seq: usize }
struct Session { key: Key }
// failing
pub fn run() -> usize {
    let mut session = Session { key: Key { seq: 10 } };
    let mut update = || session.key.seq += 1;
    let mut first = update;
    first();
    update();
    session.key.seq
}
// reference
pub fn run() -> usize {
    let mut session = Session { key: Key { seq: 10 } };
    let mut update = || session.key.seq += 1;
    let first = &mut update;
    first();
    update();
    session.key.seq
}
// contract
assert_eq!(run(),12);
