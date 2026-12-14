fn tag<'a>(_ctx: &'a Vec<String>, label: &'a str) -> &'a str {
    label.trim()
}

fn main() {
    let mut ctx = vec![];
    let label = String::from(" checked ");
    let previous = tag(&ctx, &label);
    ctx.push(String::from("stored"));
    println!("{previous} {}", ctx.len());
}
