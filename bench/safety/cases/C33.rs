trait Lookup {
    type Item;
    fn first(&self) -> &Self::Item;
}

struct Data {
    entries: Vec<String>,
}
impl Lookup for Data {
    type Item = String;
    fn first(&self) -> &String {
        &self.entries[0]
    }
}

fn main() {
    let mut d = Data {
        entries: vec![String::from("old")],
    };
    let val = d.first();
    d.entries.push(String::from("new"));
    println!("{val} {}", d.entries.len());
}
