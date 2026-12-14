#[derive(Debug)]
struct User {
    name: String,
    visits: usize,
}

fn print(user: &User) {
    println!("{} visits {}", user.name, user.visits);
}

fn main() {
    let user = User {
        name: "Ada".into(),
        visits: 3,
    };
    let name = user.name;
    println!("Welcome {name}");
    print(&user);
}
