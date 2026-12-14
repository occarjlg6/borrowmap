use cargo_borrowmap::{diagnostic, list};
use serde_json::{json, Value};
use std::path::Path;

#[test]
#[ignore = "node tests/rustc-ui.mjs <rust checkout> stable beta"]
fn rustc_suite() {
    let input = std::env::var("BORROWMAP_DIAGNOSTICS").unwrap();
    let root = std::env::var("BORROWMAP_SOURCE").unwrap();
    let errors: Vec<Value> = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let mut total = 0;
    let mut evidence = 0;
    let mut main = 0;
    let mut suggestions = 0;
    let mut single = std::collections::BTreeMap::new();
    for message in errors {
        let case = diagnostic(Path::new(&root), "sample", &message).unwrap();
        if case["kind"] == "other" {
            continue;
        }
        total += 1;
        let pins = list(&case["pins"]);
        let primary = pins.iter().find(|p| p["primary"] == true).unwrap();
        let displayed = pins.iter().find(|p| p["role"] == "conflict").unwrap();
        if displayed["macro_call"] == true {
            assert_ne!(displayed["primary"], true);
            assert!(!list(&displayed["context"]).is_empty());
        } else {
            assert_eq!(primary, displayed);
        }
        if let Some(span) = list(&message["spans"])
            .iter()
            .find(|s| s["is_primary"] == true)
        {
            assert_eq!(span["line_start"], primary["line"]);
            assert_eq!(span["column_start"], primary["col"]);
        }
        if list(&message["spans"]).len() > 1 {
            main += 1;
        }
        if pins.iter().any(|p| p["role"] == "suggestion") {
            suggestions += 1;
        } else if pins.len() > 1 {
            evidence += 1;
        } else {
            *single.entry(case["code"].to_string()).or_insert(0) += 1;
        }
    }
    println!("{evidence}/{total} ({:.1}%) ownership errors have at least two locations. Single pin counts by code: {single:?}",100.*evidence as f64/total as f64);
    println!("{main} with secondary main spans. {} with additional compiler notes. Another {suggestions} have a separate suggestion span only. Combined navigation {:.1}%.",evidence-main,100.*(evidence+suggestions) as f64/total as f64);
    assert!(total > 0);
}

#[test]
fn unknown_label_keeps_the_primary_span_first() {
    let diag = json!({"level":"error", "message":"cannot borrow", "code":{"code":"E0502"}, "spans":[
        {"file_name":"file.rs","line_start":3,"column_start":1,"label":"New label"},
        {"file_name":"file.rs","line_start":5,"column_start":2,"is_primary":true},
    ]});
    let case = diagnostic(Path::new("."), "package", &diag).unwrap();
    assert_eq!(case["pins"][0]["line"], 5);
    assert_eq!(case["pins"][1]["label"], "New label");
}

#[test]
fn html_never_interpolates_source_as_markup() {
    let html = cargo_borrowmap::html::render(&json!({"title":"</script><img src=x><!--STYLE-->"}));
    assert!(!html.contains("</script><img"));
    assert!(html.contains("\\u003c/script>"));
}

#[test]
fn lifetime_sync_and_file_only_locations() {
    for (code, title, kind) in [
        ("E0495", "cannot infer an appropriate lifetime", "lifetime"),
        ("E0623", "lifetime mismatch", "lifetime"),
        ("E0759", "data has an anonymous lifetime", "lifetime"),
        (
            "E0277",
            "`Cell<bool>` cannot be shared between threads safely",
            "send",
        ),
        ("E0601", "`main` function not found", "other"),
    ] {
        let diag = json!({"level":"error","message":title,"code":{"code":code},"spans":[{"is_primary":true,"file_name":"main.rs","line_start":0,"column_start":0}]});
        let case = diagnostic(Path::new("."), "sample", &diag).unwrap();
        assert_eq!(case["kind"], kind);
        assert_eq!(case["pins"][0]["line"], 1);
        assert_eq!(case["pins"][0]["file_only"], true);
    }
}
