// Hand-written analogues of documented changes. These are development
// scenarios with explicit application contracts, not upstream bug checkouts.

// change query_receiver E0597 2 bevyengine/bevy@7d3068e6c382e87a98ceac62c407621c79dbbecf
struct World<'w> { items: &'w mut [u32] }
impl<'w> World<'w> {
// failing
    fn query<'s>(&'w mut self, count: &'s mut usize) -> (&'w [u32], &'s mut usize) {
        (self.items, count)
    }
}
fn count<'w>(mut world: World<'w>, seen: &mut usize) {
    let (items, counter) = world.query(seen);
    *counter += items.len();
}
// reference
    fn query<'s>(&mut self, count: &'s mut usize) -> (&[u32], &'s mut usize) {
        (self.items, count)
    }
}
fn count<'w>(mut world: World<'w>, seen: &mut usize) {
    let (items, counter) = world.query(seen);
    *counter += items.len();
}
// contract
let mut n = 2;
count(World { items: &mut [10, 11] }, &mut n);
assert_eq!(n, 4);

// change scene_closure E0521 3 bevyengine/bevy@6d4f6979cf018ab84c7f630b7192577c62afdda5
#[derive(Debug,PartialEq)]
enum Field { Level(usize) }
fn schedule(f: impl FnOnce() -> Field + 'static) -> Box<dyn FnOnce() -> Field> { Box::new(f) }
fn generate(levels: &[usize]) -> Box<dyn FnOnce() -> Field> {
// failing
    schedule(move || Field::Level(levels[0]))
}
// reference
    let level = levels[0];
    schedule(move || Field::Level(level))
}
// contract
let mut levels = vec![3,4];
let draw = generate(&levels);
levels.clear();
assert_eq!(draw(), Field::Level(3));

// change tile_cache E0499 3 bevyengine/bevy@284fed357c87c4ea689133e434a8277c3b1a5e67
#[derive(Default)]
struct World { keys: std::collections::BTreeMap<u8, usize>, assets: Vec<u8> }
impl World {
    fn assets(&mut self) -> &mut Vec<u8> { &mut self.assets }
    fn keys(&mut self) -> &mut std::collections::BTreeMap<u8, usize> { &mut self.keys }
}
fn mesh(world: &mut World, size: u8) -> usize {
    if let Some(&id) = world.keys().get(&size) { return id; }
// failing
    let assets = world.assets();
    assets.push(size);
    world.keys().insert(size, assets.len() - 1);
    assets.len() - 1
}
// reference
    let assets = world.assets();
    assets.push(size);
    let id = assets.len() - 1;
    world.keys().insert(size, id);
    id
}
// contract
let mut w = World::default();
assert_eq!(mesh(&mut w, 9), 0);
assert_eq!(mesh(&mut w, 10), 1);
assert_eq!(mesh(&mut w, 9), 0);
assert_eq!(w.assets, [9,10]);

// change blocking_job Send 2 tokio-rs/tokio@20a2b9e26316e704d16c62a28dfb74a505b92b25
// failing
fn submit<R: 'static>(job: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::spawn(job).join().unwrap()
}
// reference
fn submit<R: Send + 'static>(job: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::spawn(job).join().unwrap()
}
// contract
let caller = std::thread::current().id();
assert_eq!(submit(move || (caller != std::thread::current().id(), 8)), (true, 8));

// change handshake E0373 1 tokio-rs/tokio@f69ee652e6f28994c55850a3f546b84bae8dfa92
fn handshake(domain: String) -> impl FnOnce(String) -> String {
// failing
    |peer| format!("{domain}/{peer}")
}
// reference
    move |peer| format!("{domain}/{peer}")
}
// contract
let go = handshake(String::from("service"));
assert_eq!(go("client".into()), "service/client");

// change wrapping_add E0502 3 rust-lang/rust-clippy@a2f9b9311656afd18468f242db3507157371c545
use std::num::Wrapping;
fn add(pair: &mut Vec<Wrapping<u32>>) {
// failing
    pair[0] += pair[1];
}
// reference
    pair[0] = pair[0] + pair[1];
}
// contract
let mut v = vec![Wrapping(u32::MAX), Wrapping(5)];
add(&mut v);
assert_eq!(v, [Wrapping(4), Wrapping(5)]);

// change register_target E0502 3 rust-lang/rust-clippy@98dbce4fe4a6f63a4d1f9e2fdd6b2752ed097af4
struct Session { target: String }
struct Registry<'a> { sess: &'a Session, names: Vec<String> }
fn log(reg: &mut Registry, target: &str) { reg.names.push(target.to_owned()); }
fn register(reg: &mut Registry) {
// failing
    log(&mut *reg, &reg.sess.target);
}
// reference
    let target = &reg.sess.target;
    log(reg, target);
}
// contract
let mut r = Registry { sess: &Session { target: "x86".into() }, names: vec![] };
register(&mut r);
assert_eq!(r.names, ["x86"]);

// change shell_lifetime E0499 1 rust-lang/cargo@8a4a291dd7cc4f8f37d877a79be962ec029d9b53
#[derive(Default)]
struct Config { shell: Vec<String> }
impl Config {
    fn shell(&mut self) -> &mut Vec<String> { &mut self.shell }
    fn resolve(&mut self) -> usize {
        self.shell().push("resolving".into());
        2
    }
}
fn run(c: &mut Config) {
// failing
    let writer = c.shell();
    let count = c.resolve();
    writer.push(format!("found {count}"));
}
// reference
    let count = c.resolve();
    let writer = c.shell();
    writer.push(format!("found {count}"));
}
// contract
let mut c = Config::default();
run(&mut c);
assert_eq!(c.shell, ["resolving", "found 2"]);

// change view_position E0502 0 helix-editor/helix@1d0a3d49d38e9d882fed573b836729f5b1410076
struct Editor { documents: Vec<usize>, positions: Vec<usize> }
impl Editor {
    fn doc_mut(&mut self, i: usize) -> &mut usize { &mut self.documents[i] }
    fn scroll(&mut self, i: usize) {
// failing
        let doc = self.doc_mut(i);
        *doc = self.positions[i].min(*doc);
    }
}
// reference
        let doc = &mut self.documents[i];
        *doc = self.positions[i].min(*doc);
    }
}
// contract
let mut editor = Editor { documents: vec![10,20], positions: vec![3,25] };
editor.scroll(1);
editor.scroll(0);
assert_eq!(editor.documents, [3,20]);
assert_eq!(editor.positions, [3,25]);

// change temporary_props E0515 4 DioxusLabs/dioxus@d559fdaeab7a3f69541aae0c61e6d6672f348e9e
// failing
fn props() -> &'static [u32] {
    let values = vec![1, 2, 3];
    &values
}
// reference
fn props() -> Vec<u32> {
    let values = vec![1, 2, 3];
    values
}
// contract
let rendered = props();
assert_eq!(rendered.as_ref() as &[u32], &[1, 2, 3]);
