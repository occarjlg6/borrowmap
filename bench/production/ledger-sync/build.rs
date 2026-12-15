use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "audit-schema")]
    let extra = ", audited INTEGER NOT NULL DEFAULT 1";
    #[cfg(not(feature = "audit-schema"))]
    let extra = "";
    let sql =
        format!("CREATE TABLE transfers (id INTEGER PRIMARY KEY, memo TEXT NOT NULL{extra});");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("schema.rs"),
        format!("const DDL: &str = {sql:?};\n"),
    )
    .unwrap();
}
