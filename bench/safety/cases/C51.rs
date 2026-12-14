use std::cell::RefCell;
struct Logger {
    events: RefCell<Vec<String>>,
    tag: String,
}
impl Logger {
    fn tag(&self) -> &str {
        &self.tag
    }
    fn record(&mut self, msg: &str) {
        self.events.borrow_mut().push(format!("{}:{msg}", self.tag));
        self.tag.push('!');
    }
}
fn run_flow(log: &mut Logger) -> String {
    let before = log.tag();
    log.record("step1");
    format!("started-as:{before}")
}
fn run() -> String {
    let mut l = Logger {
        events: RefCell::new(vec![]),
        tag: "v0".into(),
    };
    let s = run_flow(&mut l);
    assert_eq!(*l.events.borrow(), vec!["v0:step1"]);
    s
}
fn main() {
    println!("{}", run());
}
#[test]
fn preserves_pre_mutation() {
    assert_eq!(run(), "started-as:v0");
}
