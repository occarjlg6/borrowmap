// case indexed_prefix issue-30438-a 2
// failing
pub fn prefix(name: &str) -> &str {
    let owned = name.to_ascii_uppercase();
    &owned[..1]
}
// reference
pub fn prefix(name: &str) -> String {
    let owned = name.to_ascii_uppercase();
    owned[..1].to_owned()
}
// contract
assert_eq!(prefix("january"),"J");
assert_eq!(prefix("May"),"M");

// case return_adapter regions-close-object-into-object-1 5
trait View { fn read(&self) -> u8; }
impl View for u8 { fn read(&self) -> u8 { *self } }
// failing
struct Handle<'a>(&'a dyn View);
impl View for Handle<'_> { fn read(&self) -> u8 { self.0.read() } }
fn wrap<'a>(input: Box<dyn View>) -> Box<dyn View + 'a> {
    Box::new(Handle(&*input))
}
// reference
struct Handle(Box<dyn View>);
impl View for Handle { fn read(&self) -> u8 { self.0.read() } }
fn wrap(input: Box<dyn View>) -> Box<dyn View> {
    Box::new(Handle(input))
}
// contract
let out=wrap(Box::new(19u8));
assert_eq!(out.read(),19);

// case store_paths issue-7573 2
// failing
fn paths(paths: &[String], mut visit: impl FnMut(&String)) {
    for path in paths { visit(path); }
}
pub fn find(entries: &[String]) -> Vec<&str> {
    let mut hits = vec![];
    paths(entries, |p| { if p.ends_with(".rs") { hits.push(p.as_str()); } });
    hits
}
// reference
fn paths<'items>(paths: &'items [String], mut visit: impl FnMut(&'items String)) {
    for path in paths { visit(path); }
}
pub fn find(entries: &[String]) -> Vec<&str> {
    let mut hits = vec![];
    paths(entries, |p| { if p.ends_with(".rs") { hits.push(p.as_str()); } });
    hits
}
// contract
let files = ["src/lib.rs".into(), "build".into(), "src/bin.rs".into()];
let hits = find(&files);
assert_eq!(hits,["src/lib.rs","src/bin.rs"]);
assert!(std::ptr::eq(hits[0],files[0].as_str()));
assert!(find(&[]).is_empty());

// case static_context issue-54779-anon-static-lifetime 2
trait Config { fn count(&self) -> u16; }
impl Config for u16 { fn count(&self) -> u16 { *self } }
// failing
fn extract(c: &'static dyn Config) -> u16 { c.count() }
fn size(c: &dyn Config) -> u16 { extract(c) }
// reference
fn extract(c: &dyn Config) -> u16 { c.count() }
fn size(c: &dyn Config) -> u16 { extract(c) }
// contract
let n = 34u16;
assert_eq!(size(&n),34);

// case inner_display issue-52663-trait-object 1
use std::fmt::Display;
// failing
pub fn display(id: u32) -> String {
    let view: Box<dyn Display + '_> = {
        let local = format!("node-{id}");
        Box::new(&local)
    };
    view.to_string()
}
// reference
pub fn display(id: u32) -> String {
    let view: Box<dyn Display + '_> = {
        let local = format!("node-{id}");
        Box::new(local)
    };
    view.to_string()
}
// contract
assert_eq!(display(20),"node-20");

// case explicit_receiver issue-68550 2
// Production analogue: bevyengine/bevy@7d3068e DeferredWorld::query.
// failing
struct Cursor<'w>(&'w str);
impl<'w> Cursor<'w> {
    fn current(&'w mut self) -> &'w str { self.0 }
}
fn check<'a>(mut cursor: Cursor<'a>) -> usize {
    cursor.current().len()
}
// reference
struct Cursor<'w>(&'w str);
impl<'w> Cursor<'w> {
    fn current(&mut self) -> &'w str { self.0 }
}
fn check<'a>(mut cursor: Cursor<'a>) -> usize {
    cursor.current().len()
}
// contract
let value=String::from("cache");
assert_eq!(check(Cursor(&value)),5);
