struct Config {
    timeout: i32,
}
impl Config {
    fn describe(&self) -> String {
        format!("t={}", self.timeout)
    }
}
fn main() {
    let mut cfg = Config { timeout: 30 };
    let t = &mut cfg.timeout;
    println!("{}", cfg.describe());
    *t += 10;
    println!("{}", cfg.timeout);
}
