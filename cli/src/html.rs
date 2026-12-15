// The JSON payload is inserted last. Neither a source snippet nor a compiler
// suggestion can close the script element or introduce another marker.
pub fn render(report: &serde_json::Value) -> String {
    // The local page only needs a display name and the evidence it
    // renders. Full paths can still appear in diagnostics and commands.
    let mut snapshot = report.clone();
    if let Some(fields) = snapshot.as_object_mut() {
        fields.remove("inputs");
        if let Some(path) = fields.get("workspace").and_then(|v| v.as_str()) {
            let display = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Workspace")
                .to_owned();
            fields.insert("workspace".into(), display.into());
        }
    }
    let script = concat!(
        include_str!("../web/triage.js"),
        "\n",
        include_str!("../web/view.js")
    );
    include_str!("../web/index.html")
        .replace("<!--STYLE-->", include_str!("../web/style.css"))
        .replace("<!--APP-->", script)
        .replace(
            "<!--REPORT-->",
            &snapshot.to_string().replace('<', "\\u003c"),
        )
}
