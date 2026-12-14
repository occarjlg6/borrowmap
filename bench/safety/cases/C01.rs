fn log_name(name: String) {
    println!("logging: {name}");
}
fn main() {
    let user = String::from("Ada");
    log_name(user);
    println!("done: {user}");
}
