struct Parser<'s> {
    input: &'s str,
    at: usize,
}
impl<'s> Parser<'s> {
    fn next(&'s mut self) -> &'s str {
        let i = self.at;
        self.at += 1;
        &self.input[i..i + 1]
    }
}
fn main() {
    let mut p = Parser { input: "ab", at: 0 };
    let a = p.next();
    let b = p.next();
    println!("{a}{b}");
}
