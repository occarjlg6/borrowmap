use std::rc::Rc;
fn main() {
    let name = Rc::new(String::from("ready"));
    let worker = Rc::clone(&name);
    let t = std::thread::spawn(move || worker.len());
    println!("{} {}", name, t.join().unwrap());
}
