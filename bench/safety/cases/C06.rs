struct Document {
    title: String,
}
fn take_title_mut(doc: &mut Document) -> String {
    doc.title
}
fn take_title_ref(doc: &Document) -> String {
    doc.title
}
fn main() {
    let mut d = Document {
        title: "draft".into(),
    };
    let a = take_title_ref(&d);
    let b = take_title_mut(&mut d);
    println!("{a}/{b}");
}
