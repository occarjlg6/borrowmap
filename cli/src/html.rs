// The JSON payload is inserted last. Neither a source snippet nor a compiler
// suggestion can close the script element or introduce another marker.
pub fn render(report: &serde_json::Value) -> String {
    // The local page only needs a display name and the evidence it
    // renders. Full paths can still appear in diagnostics and commands.
    let mut snapshot = report.clone();
    if let Some(fields) = snapshot.as_object_mut() {
        fields.remove("inputs");
        fields.remove("input_stamps");
        fields.remove("input_names");
        // Offline member resolution and cache paths belong to this machine.
        fields.remove("member_manifests");
        fields.remove("scratch_warning");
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

/// A separate, data-minimal page. Never embed the source snapshot, script,
/// paths, invocation, free-form diagnostics, package names, IDs or digests.
pub fn redacted(report: &serde_json::Value) -> String {
    use crate::list;
    let items = list(&report["cases"]);
    let other = list(&report["other"]).len();
    let mut counts = [0usize; 4];
    for f in items.iter().flat_map(|c| list(&c["fixes"])) {
        counts[match f["tests_verdict"].as_str() {
            Some("passed") => 0,
            Some("new-failure" | "existing-failures" | "failed-after") => 1,
            Some("not-requested" | "not-run" | "none-ran") => 2,
            _ => 3,
        }] += 1;
    }
    let kind = if report["audit"] == true {
        "Audit findings"
    } else {
        "Ownership diagnostics"
    };
    let [passing, failing, none, limited] = counts;
    format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>BorrowMap · Redacted snapshot</title>
<style>body{{margin:8vh auto;padding:1rem;max-width:40rem;font:1rem/1.6 system-ui;color:#162433;background:#f8fafc}}
p{{color:#415160}}table{{border-collapse:collapse;width:100%}}th,td{{border-bottom:1px solid #becada;padding:.5rem;text-align:left}}td{{text-align:right}}</style>
<main><h1>BorrowMap</h1><p>Redacted snapshot · Review counts only</p>
<h2>{kind} · {}</h2><p>Other compiler diagnostics · {other}</p>
<table><caption>Test outcomes per alternative</caption>
<tr><th>Selected tests passed</th><td>{passing}</td></tr>
<tr><th>Failures observed</th><td>{failing}</td></tr>
<tr><th>No tests ran or none requested</th><td>{none}</td></tr>
<tr><th>Limited or incomplete evidence</th><td>{limited}</td></tr></table>
<p>One patch may appear under several findings. Passing tests do not establish that an edited line ran. Inspect the full local evidence before making changes.</p></main></html>"#,
        items.len()
    )
}
