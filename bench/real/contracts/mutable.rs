// case one_field borrowck-anon-fields-struct 0
struct Stock(u32, u32);
// failing
fn count(mut stock: Stock) -> (u32,u32) {
    let before = &mut stock.0;
    let after = &mut stock.0;
    *before += 1;
    *after *= 2;
    (stock.0, stock.1)
}
// reference
fn count(mut stock: Stock) -> (u32,u32) {
    let value = &mut stock.0;
    *value += 1;
    *value *= 2;
    (stock.0, stock.1)
}
// contract
assert_eq!(count(Stock(2,7)), (6,7));

// case balance borrowck-anon-fields-tuple 0
// failing
fn transfer(mut pair:(i32,i32)) -> (i32,i32) {
    let (ref mut from, _) = pair;
    let (ref mut to, _) = pair;
    *from -= 1;
    *to += 1;
    pair
}
// reference
fn transfer(mut pair:(i32,i32)) -> (i32,i32) {
    let (ref mut from, ref mut to) = pair;
    *from -= 1;
    *to += 1;
    pair
}
// contract
assert_eq!(transfer((4,2)),(3,3));

// case snapshot_count borrowck-borrow-mut-object-twice 3
trait Counter { fn count(&mut self) -> &u32; fn bump(&mut self); }
impl Counter for u32 {
    fn count(&mut self) -> &u32 { self }
    fn bump(&mut self) { *self += 1; }
}
// failing
fn update(counter: &mut dyn Counter) -> u32 {
    let snapshot = counter.count();
    counter.bump();
    *snapshot
}
// reference
fn update(counter: &mut dyn Counter) -> u32 {
    let snapshot = *counter.count();
    counter.bump();
    snapshot
}
// contract
let mut counter=18;
assert_eq!(update(&mut counter),18);
assert_eq!(counter,19);

// case aliased_receiver deref-and-mut-borrow-conflict 3
struct Slot<'a>(&'a mut u32);
impl Slot<'_> {
    fn add(&self, out: &mut u32) { *out += *self.0; }
}
// failing
pub fn double(n: &mut u32) {
    Slot(n).add(n);
}
// reference
pub fn double(n: &mut u32) {
    let mut before = *n;
    Slot(&mut before).add(n);
}
// contract
let mut n=6;
double(&mut n);
assert_eq!(n,12);

// case remove_optional issue-51117 3
// failing
fn list(item: &mut Option<String>) -> usize {
    if let Some(text) = item {
        item.take();
        text.len()
    } else { 0 }
}
// reference
fn list(item: &mut Option<String>) -> usize {
    if let Some(text) = item.take() {
        text.len()
    } else { 0 }
}
// contract
let mut cur=Some("abc".into());
assert_eq!(list(&mut cur),3);
assert!(cur.is_none());
assert_eq!(list(&mut cur),0);

// case two_columns multiple-mutable-borrows-error-65131 3
fn transfer(a:&mut i32,b:&mut i32){*a-=1;*b+=1;}
// failing
fn apply(values:&mut [i32], left:usize, right:usize) {
    transfer(&mut values[left], &mut values[right]);
}
// reference
fn apply(values:&mut [i32], left:usize, right:usize) {
    let [a,b]=values.get_disjoint_mut([left,right]).unwrap();
    transfer(a,b);
}
// contract
let mut values=[2,4,5];
apply(&mut values,2,0);
assert_eq!(values,[3,4,4]);
apply(&mut values,0,1);
assert_eq!(values,[2,5,4]);

// case push_while_appending two-phase-sneaky 1
// failing
fn extend(rows: &mut Vec<String>) {
    rows[0].push_str({rows.push("next".into());"!"});
}
// reference
fn extend(rows: &mut Vec<String>) {
    rows.push("next".into());
    rows[0].push_str("!");
}
// contract
let mut log=vec!["start".to_string()];
extend(&mut log);
assert_eq!(log, ["start!", "next"]);

// case closure_capture borrowck-1 1
#[derive(Default)]
struct Log { current: usize, calls: usize }
// failing
fn bump(log: &mut Log) -> usize {
    let count = &mut log.calls;
    let step = |log:&mut Log| { log.current += 1; log.calls += 1; log.current };
    let value = step(log);
    *count += 1;
    value
}
// reference
fn bump(log: &mut Log) -> usize {
    let step = |log:&mut Log| { log.current += 1; log.calls += 1; log.current };
    let value = step(log);
    let count = &mut log.calls;
    *count += 1;
    value
}
// contract
let mut log=Log::default();
assert_eq!(bump(&mut log),1);
assert_eq!(log.calls,2);
