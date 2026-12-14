// The JSON payload is inserted last. Neither a source snippet nor a compiler
// suggestion can close the script element or introduce another marker.
pub fn render(report: &serde_json::Value) -> String {
    include_str!("../web/index.html")
        .replace("<!--STYLE-->", include_str!("../web/style.css"))
        .replace("<!--APP-->", include_str!("../web/view.js"))
        .replace("<!--REPORT-->", &report.to_string().replace('<', "\\u003c"))
}
