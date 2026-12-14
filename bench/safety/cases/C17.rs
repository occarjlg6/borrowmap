struct Counter {
    value: i32,
    label: String,
}
impl Counter {
    fn view(&self) -> &str {
        &self.label
    }
    fn inc(&mut self) {
        self.value += 1;
        self.label = format!("count={}", self.value);
    }
}
fn step(c: &mut Counter) -> String {
    let before = c.view();
    c.inc();
    format!("before={before}")
}
fn run() -> String {
    let mut c = Counter {
        value: 0,
        label: "count=0".into(),
    };
    let r = step(&mut c);
    assert_eq!(c.label, "count=1");
    r
}
#[test]
fn before() {
    assert_eq!(run(), "before=count=0");
}
fn main() {
    println!("{}", run());
}
