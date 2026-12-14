// Second, distinct panel, written after freezing the CLI at 2cdeaa2.
// These are small, dependency-free analogues. No upstream code is executed.

// change resolve_pattern E0502 3 rust-lang/rust-analyzer@61c09edb4af6973e9ac5a84c954470c1fd4c9a0f
struct Infer { types: Vec<String>, steps: usize }
impl Infer {
    fn resolve(&mut self, ty: String) -> String {
        self.steps += 1;
        format!("{ty}/{}", self.steps)
    }
    fn lookup(&mut self, slot: usize) -> Option<String> {
// failing
        let ty = self.types.get(slot)?;
        Some(Infer::resolve(&mut *self, ty.clone()))
    }
}
// reference
        let ty = self.types.get(slot)?.clone();
        Some(Infer::resolve(self, ty))
    }
}
// contract
let mut ctx = Infer { types: vec!["word".into()], steps: 2 };
assert_eq!(ctx.lookup(4), None);
assert_eq!(ctx.lookup(0).as_deref(), Some("word/3"));
assert_eq!(ctx.types, ["word"]);

// change notify_servers E0502 4 helix-editor/helix@ce351f4b11fe7fd7e578904fcea75edeab097397
use std::collections::BTreeMap;
struct Document { servers: BTreeMap<String, u32>, sent: Vec<u32> }
impl Document {
    fn notify(&mut self, id: u32) { self.sent.push(id); }
    fn saved(&mut self) {
// failing
        for &id in self.servers.values() {
            self.notify(id);
        }
    }
}
// reference
        let ids = self.servers.values().copied().collect::<Vec<_>>();
        for id in ids {
            self.notify(id);
        }
    }
}
// contract
let mut d = Document { servers: BTreeMap::from([("rust".into(), 7), ("fmt".into(), 5)]), sent: vec![] };
d.saved();
assert_eq!(d.sent, [5, 7]);
assert_eq!(d.servers.len(), 2);

// change enter_span E0502 2 tokio-rs/tokio@197f88f3bca4e230ff53b57f45dadf86db3e2cfd
struct Span { tag: String, visits: std::cell::Cell<u32> }
impl Span {
// failing
    fn enter<T>(&mut self, f: impl FnOnce() -> T) -> T {
        self.visits.set(self.visits.get() + 1);
        f()
    }
}
fn trace(span: &mut Span) -> String {
    let name = &span.tag;
    let code = span.enter(|| 200);
    format!("{name}:{code}")
}
// reference
    fn enter<T>(&self, f: impl FnOnce() -> T) -> T {
        self.visits.set(self.visits.get() + 1);
        f()
    }
}
fn trace(span: &mut Span) -> String {
    let name = &span.tag;
    let code = span.enter(|| 200);
    format!("{name}:{code}")
}
// contract
let mut span = Span { tag: "save".into(), visits: 0.into() };
assert_eq!(trace(&mut span), "save:200");
assert_eq!(span.visits.get(), 1);

// change undo_transaction E0499 3 helix-editor/helix@f5f46b1fed242f0b5a206753f7f977299fb2ff65
struct History { revisions: Vec<String>, at: usize }
impl History {
    fn undo(&mut self) -> Option<&str> {
        self.at = self.at.checked_sub(1)?;
        Some(&self.revisions[self.at])
    }
}
struct Editor { log: History, text: String }
impl Editor {
    fn apply(&mut self, old: &str) { self.text = old.to_string(); }
    fn back(&mut self) {
// failing
        if let Some(old) = self.log.undo() {
            self.apply(old);
        }
    }
}
// reference
        if let Some(old) = self.log.undo() {
            self.text = old.to_string();
        }
    }
}
// contract
let mut ed = Editor { log: History { revisions: vec!["v1".into(), "v2".into()], at: 2 }, text: "v3".into() };
ed.back();
assert_eq!(ed.text, "v2");
ed.back();
ed.back();
assert_eq!(ed.text, "v1");
assert_eq!(ed.log.at, 0);

// change layout_cache E0499 3 bevyengine/bevy@77f948d2bada4e5fa8e8704d0053f7e835dcb715
use std::collections::HashMap;
fn layout(cache: &mut HashMap<String, usize>, descriptor: String) -> &mut usize {
// failing
    if let Some(hit) = cache.get_mut(&descriptor) { return hit; }
    cache.entry(descriptor).or_insert(4)
}
// reference
    cache.entry(descriptor).or_insert(4)
}
// contract
let mut cache = HashMap::from([("v".into(), 19)]);
*layout(&mut cache, "v".into()) += 2;
*layout(&mut cache, "f".into()) += 1;
assert_eq!((cache["v"], cache["f"]), (21, 5));

// change owned_projects E0382 1 rust-lang/rust-analyzer@db722177947eca6c85843c5cfd0f8ad7b89ee42a
struct Project { name: String }
fn load(raw: Vec<String>) -> (usize, Vec<Project>) {
// failing
    let projects = raw.into_iter().map(|name| Project { name }).collect();
    (raw.len(), projects)
}
// reference
    let count = raw.len();
    let projects = raw.into_iter().map(|name| Project { name }).collect();
    (count, projects)
}
// contract
let (n, projects) = load(vec!["core".into(), "app".into()]);
assert_eq!(n, 2);
assert_eq!(projects[1].name, "app");

// change process_env E0382 2 helix-editor/helix@d031260180cf87dd713438f6bb1a6e7879dbb613
use std::collections::BTreeMap;
// failing
fn launch(env: BTreeMap<String, String>) -> usize { env.len() }
fn setup(env: BTreeMap<String, String>) -> (usize, Option<String>) {
    let size = launch(env);
    (size, env.get("RUST_LOG").cloned())
}
// reference
fn launch(env: &BTreeMap<String, String>) -> usize { env.len() }
fn setup(env: BTreeMap<String, String>) -> (usize, Option<String>) {
    let size = launch(&env);
    (size, env.get("RUST_LOG").cloned())
}
// contract
assert_eq!(setup(BTreeMap::new()), (0, None));
let env = BTreeMap::from([("RUST_LOG".into(), "trace".into())]);
assert_eq!(setup(env), (1, Some("trace".to_owned())));

// change serialize_fields E0382 2 DioxusLabs/dioxus@8183935f661cd489b3fa7e101c2ed147547912b3
struct Fields(Vec<String>);
// failing
fn encode(values: Fields) -> String { values.0.join(",") }
fn packet(fields: Fields) -> (String, Fields) {
    let body = encode(fields);
    (body, fields)
}
// reference
fn encode(values: &Fields) -> String { values.0.join(",") }
fn packet(fields: Fields) -> (String, Fields) {
    let body = encode(&fields);
    (body, fields)
}
// contract
let (text, fields) = packet(Fields(vec!["name".into(), "email".into()]));
assert_eq!(text, "name,email");
assert_eq!(fields.0.len(), 2);

// change path_member E0382 0 nushell/nushell@c95c1e845c35749412b50be90550c006cbb051b9
enum Member { Key(String), Index(usize) }
fn visit(member: Option<Member>, log: &mut Vec<usize>) -> Option<Member> {
// failing
    if let Some(Member::Key(name)) = member {
        log.push(name.len());
    }
    member
}
// reference
    if let Some(Member::Key(ref name)) = member {
        log.push(name.len());
    }
    member
}
// contract
let mut log = vec![];
let first = visit(Some(Member::Key("username".into())), &mut log);
let second = visit(Some(Member::Index(2)), &mut log);
assert!(matches!(first, Some(Member::Key(s)) if s == "username"));
assert!(matches!(second, Some(Member::Index(2))));
assert_eq!(log, [8]);

// change owned_permit E0373 1 tokio-rs/tokio@d6da67b2e612455e16c11967c762ae802c2ac428
use std::sync::mpsc::Sender;
fn reserve(tx: Sender<u8>) -> impl FnOnce(u8) {
// failing
    |value| tx.send(value).unwrap()
}
// reference
    move |value| tx.send(value).unwrap()
}
// contract
let (tx, rx) = std::sync::mpsc::channel();
let permit = reserve(tx);
permit(9);
assert_eq!(rx.try_recv().unwrap(), 9);
assert_eq!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
