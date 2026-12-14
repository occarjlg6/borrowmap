struct Page {
    prefix: String,
    titles: Vec<String>,
}
impl Page {
    fn save(&mut self, value: &str) {
        self.titles.push(value.to_string());
    }
    fn add(&mut self) {
        let p = &self.prefix;
        self.save(p);
    }
}
fn main() {
    let mut page = Page {
        prefix: "intro".into(),
        titles: vec![],
    };
    page.add();
    println!("{}", page.titles[0]);
}
