fn use_val(s: String) {
    println!("{s}");
}

fn main() {
    let v: serde_json::Value = serde_json::json!({"source": "fn a() {}"});
    let ast = syn::parse_str::<syn::File>(v["source"].as_str().unwrap()).unwrap();
    let msg = format!("{} items", ast.items.len());
    use_val(msg);
}
