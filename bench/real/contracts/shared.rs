// case conditional_observation borrowck-lend-flow-if 3
fn bump(v:&mut u32){ *v += 7; }
// failing
fn run(mut n:u32, active:bool) -> (u32,u32) {
    let saved = &n;
    if active { bump(&mut n); }
    (*saved,n)
}
// reference
fn run(mut n:u32, active:bool) -> (u32,u32) {
    let saved = n;
    if active { bump(&mut n); }
    (saved,n)
}
// contract
assert_eq!(run(9,false),(9,9));
assert_eq!(run(9,true),(9,16));

// case observing_order borrowck-lend-flow 3
fn commit(msg:&mut String){msg.push_str(" committed");}
// failing
fn run(mut msg: String) -> (usize,String) {
    let saved = &msg;
    commit(&mut msg);
    (saved.len(),msg)
}
// reference
fn run(mut msg: String) -> (usize,String) {
    let before = msg.len();
    commit(&mut msg);
    (before,msg)
}
// contract
assert_eq!(run("ok".into()),(2,"ok committed".into()));
assert_eq!(run(String::new()), (0," committed".into()));

// case reassign_box borrowck-loan-blocks-mut-uniq 3
fn apply(v:&u32,mut f:impl FnMut(u32)) { f(*v + 1); }
// failing
fn run(mut p:Box<u32>) -> u32 {
    apply(&*p,|v| { p=Box::new(v); });
    *p
}
// reference
fn run(mut p:Box<u32>) -> u32 {
    let old = *p;
    apply(&old,|v| { p=Box::new(v); });
    *p
}
// contract
assert_eq!(run(Box::new(8)),9);

// case neighbors borrowck-loan-vec-content 3
fn visit(old:&u16, mut f: impl FnMut(u16)){ f(*old); }
// failing
fn pair(values:&mut [u16]) {
    let first = &values[0];
    let next = &mut values[1];
    visit(first,|n| { *next += n; });
}
// reference
fn pair(values:&mut [u16]) {
    let (a,b) = values.split_at_mut(1);
    visit(&a[0],|n| { b[0] += n; });
}
// contract
let mut scores=[5,3,2];
pair(&mut scores);
assert_eq!(scores,[5,8,2]);

// case swap_previous borrowck-swap-mut-base-ptr 3
// failing
fn rotate(mut a:Box<u32>,mut b:Box<u32>) -> (u32,u32,u32) {
    let old = &a;
    std::mem::swap(&mut a,&mut b);
    (**old,*a,*b)
}
// reference
fn rotate(mut a:Box<u32>,mut b:Box<u32>) -> (u32,u32,u32) {
    let old = *a;
    std::mem::swap(&mut a,&mut b);
    (old,*a,*b)
}
// contract
assert_eq!(rotate(Box::new(3),Box::new(14)),(3,14,3));

// case close_over_update closure-borrow-conflict-11192 0
struct Page { bytes: usize }
impl Page {
    fn edit(&mut self, f: impl FnOnce(&mut Self)->usize) -> usize {
        self.bytes += 1;
        f(self)
    }
// failing
    fn run(&mut self) -> usize {
        self.edit(|page| self.bytes * 2)
    }
}
// reference
    fn run(&mut self) -> usize {
        self.edit(|page| page.bytes * 2)
    }
}
// contract
let mut p=Page{bytes:7};
assert_eq!(p.run(),16);
assert_eq!(p.bytes,8);

// case pop_after_loan immutable-borrow-prevents-mut-method 4
// failing
fn take(mut list:Vec<String>) -> (String,usize) {
    let name = &list[0];
    list.pop();
    (name.to_uppercase(),list.len())
}
// reference
fn take(mut list:Vec<String>) -> (String,usize) {
    let name = list[0].clone();
    list.pop();
    (name.to_uppercase(),list.len())
}
// contract
assert_eq!(take(vec!["first".into()]),("FIRST".into(),0));
assert_eq!(take(vec!["left".into(),"right".into()]),("LEFT".into(),1));

// case heap_guard issue-47646 1
use std::collections::BinaryHeap;
// failing
fn has_data(heap:&mut BinaryHeap<i32>) -> usize {
    if let Some(_) = heap.peek_mut() {
        heap.len()
    } else { 0 }
}
// reference
fn has_data(heap:&mut BinaryHeap<i32>) -> usize {
    if heap.peek_mut().is_some() {
        heap.len()
    } else { 0 }
}
// contract
let mut h=BinaryHeap::from([5,2,7]);
assert_eq!(has_data(&mut h),3);
assert_eq!(h.peek(),Some(&7));
assert_eq!(has_data(&mut BinaryHeap::new()),0);

// case extend_first issue-82462 3
// failing
fn echo(buf:&mut Vec<i16>) {
    for entry in buf.iter().take(1) { buf.push(*entry); }
}
// reference
fn echo(buf:&mut Vec<i16>) {
    if let Some(n) = buf.first().copied() { buf.push(n); }
}
// contract
let mut v=vec![3,4];
echo(&mut v);
assert_eq!(v,[3,4,3]);
echo(&mut vec![]);

// case tail_index suggest-storing-local-var-for-vector 3
// failing
fn mark(buf:&mut Vec<u8>) {
    buf[buf.len()-1] = 9;
}
// reference
fn mark(buf:&mut Vec<u8>) {
    let last = buf.len()-1;
    buf[last] = 9;
}
// contract
let mut v=vec![4,7];
mark(&mut v);
assert_eq!(v,[4,9]);

// case nested_push two-phase-cannot-nest-mut-self-calls 3
// failing
fn ensure(buf:&mut Vec<u16>) -> Option<u16> {
    buf.get({buf.push(8);0}).copied()
}
// reference
fn ensure(buf:&mut Vec<u16>) -> Option<u16> {
    buf.push(8);
    buf.first().copied()
}
// contract
let mut v=vec![1];
assert_eq!(ensure(&mut v),Some(1));
assert_eq!(v,[1,8]);
assert_eq!(ensure(&mut vec![]),Some(8));

// case sequential_closures borrowck-closures-mut-and-imm 1
// failing
fn allocate(mut n: i32) -> (i32,i32) {
    let read = || n;
    let mut next = || { n += 1; n };
    let old = read();
    (old, next())
}
// reference
fn allocate(mut n: i32) -> (i32,i32) {
    let read = || n;
    let old = read();
    let mut next = || { n += 1; n };
    (old, next())
}
// contract
assert_eq!(allocate(5),(5,6));
