fn record(event: String) {
    println!("logged {event}");
}

fn main() {
    let task = String::from("directory");
    record(task);
    println!("done {task}");
}
