#[derive(Debug)]
struct Site {
    host: String,
    port: u16,
}
fn main() {
    let site = Site {
        host: "host.example".into(),
        port: 8080,
    };
    let Site { host, .. } = site;
    let site_ref = &site;
    println!("{host}:{}", site_ref.port);
}
