//! Drill into evidence that is often longer than the terminal. Only recorded
//! rows enter the picker. The picker cannot start verification or an edit.
use super::*;

pub(super) struct List {
    pub title: String,
    pub pages: Vec<(String, Vec<String>)>,
}
impl List {
    pub fn gaps(r: &Value) -> Self {
        let gaps = list(&r["audit_gaps"]);
        let pages=gaps.iter().map(|g|{
            let file=format!("{}:{}:{}",string(&g["file"]),g["line"],g["col"]);
            let owner=string(&g["package"]);
            let status=string(&g["check"]);
            let label=string(&g["title"]);
            let why=string(&g["reason"]);
            let build=string(&g["configuration"]);
            let heading=format!("{build} {status}  {file}  ·  {label}  ·  {owner}");
            let mut lines=vec![format!("› {owner}  {file}"),label.into(),format!("! {why}")];
            if let Some(config)=g["configuration"].as_str(){lines.push(format!("Selection  {config}"));}
            lines.push("An unconfirmed site may be disabled, unreachable, or outside the compiler probe. A rejected edit failed its check.".into());
            lines.push("No patch is authorized here. Inspect the source under the intended package and feature selection.".into());
            (heading,lines)
        }).collect();
        Self {
            title: format!(
                "Audit coverage · {} unsuccessful or unconfirmed · type to filter",
                gaps.len()
            ),
            pages,
        }
    }

    pub fn tests(app: &App) -> Self {
        let before = app.baseline_tests();
        let after = &app.selected()["tests"];
        let label = if after.is_object() {
            format!("Fix {}", handle(app.selected()))
        } else {
            "Baseline only".to_string()
        };
        let mut pages = vec![];
        let mut overview = vec!["› Baseline".to_owned()];
        overview.extend(detail::tests(before));
        if after.is_object() {
            overview.push(format!("› {label}"));
            overview.extend(detail::tests(after));
        }
        pages.push((
            format!(
                "Overview   {}   ·   {}",
                string(&before["summary"]),
                string(&app.selected()["tests_label"])
            ),
            overview,
        ));
        for (side, key, tag) in [
            (after, "new_failure_details", "New failure"),
            (after, "existing_failure_details", "Also failed before"),
            (before, "failure_details", "Baseline failure"),
        ] {
            for d in list(&side[key]) {
                let tag = if d["baseline_passed"] == false {
                    "Failed after edit · no matching baseline"
                } else {
                    tag
                };
                let name = string(&d["name"]);
                let heading = format!(
                    "{tag}  ·  {name}  ·  {} {} {}",
                    string(&d["package"]),
                    string(&d["kind"]),
                    string(&d["file"])
                );
                let mut lines = vec![format!("! {tag}"), name.into()];
                for (field, title) in [
                    ("package", "Package"),
                    ("kind", "Kind"),
                    ("target", "Target"),
                    ("file", "Source"),
                    ("id", "Identity"),
                    ("message", "Message"),
                ] {
                    if let Some(value) = d[field].as_str() {
                        lines.push(format!("{title}  {value}"));
                    }
                }
                pages.push((heading, lines));
            }
        }
        for (side, title) in [(after, "After"), (before, "Before")] {
            for t in list(&side["targets"]) {
                let pkg = string(&t["package"]);
                let file = string(&t["file"]);
                let target = string(&t["target"]);
                let kind = string(&t["kind"]);
                let verdict = if t["custom_unparsed"] == true {
                    "custom harness · counts unavailable".to_owned()
                } else {
                    format!(
                        "{} passed · {} failed · {} ignored",
                        t["passed"], t["failed"], t["ignored"]
                    )
                };
                let heading = format!("{title:<6} {pkg} · {kind} · {verdict}  {target}  {file}");
                let mut lines = vec![
                    format!("› {title} · {pkg} · {kind} · {target}"),
                    file.into(),
                    verdict,
                ];
                if let Some(enabled) = side["active_features"][pkg].as_array() {
                    let features = enabled.iter().map(string).collect::<Vec<_>>().join(", ");
                    lines.push(format!(
                        "Features  {}",
                        if features.is_empty() {
                            "(empty)"
                        } else {
                            &features
                        }
                    ));
                }
                for key in [
                    "failure_details",
                    "new_failure_details",
                    "existing_failure_details",
                ] {
                    for d in list(&side[key])
                        .iter()
                        .filter(|d| d["package"] == pkg && d["kind"] == kind && d["file"] == file)
                    {
                        lines.push(format!("! {}", string(&d["name"])));
                    }
                }
                lines.push("A passing target does not establish that the edited line ran.".into());
                pages.push((heading, lines));
            }
        }
        Self {
            title: format!("Test evidence · {label} · type a name, package or test kind"),
            pages,
        }
    }
}

impl App {
    pub fn baseline_tests(&self) -> &Value {
        let r = self.report();
        if let Some(row) = list(&r["matrix"]["rows"])
            .iter()
            .find(|row| row["name"] == self.selected()["configuration"])
        {
            &row["tests"]
        } else {
            &r["tests"]
        }
    }
    pub fn configurations(&mut self) {
        let m = &self.report()["matrix"];
        if !m.is_object() {
            self.info("Build configurations",vec![
                "This report covers one Cargo selection. Press i on the main screen to inspect it.".into(),
                "Plan a read-only comparison of feature builds from the shell with".into(),
                "cargo borrowmap audit --matrix --plan".into(),
                "Omit --plan to run the builds. Press M to compare their evidence.".into()]);
            return;
        }
        let mut pages = vec![];
        for row in list(&m["rows"]).iter().chain(list(&m["omitted"])) {
            let name = string(&row["name"]);
            let status = row["status"].as_str().unwrap_or("not planned");
            let flags = detail::joined(&row["flags"]);
            let heading = format!("{name}  {status}  ·  {flags}");
            let mut lines = vec![
                format!("› {name}  {status}"),
                string(&row["reason"]).into(),
                string(&row["check"]).into(),
            ];
            if let Some(problem) = row["problem"].as_str() {
                lines.push(format!("! {problem}"));
            }
            if row["status"] == "complete" {
                let counts = &row["audit_counts"];
                lines.push(format!(
                    "{} checks  ·  {} findings  ·  {} unconfirmed",
                    row["cargo_checks"], counts["findings"], counts["unconfirmed"]
                ));
                if let Some(features) = row["active_features"].as_object() {
                    for (pkg, v) in features {
                        lines.push(format!("{pkg}  ·  {}", detail::joined(v)));
                    }
                }
                if row["tests"].is_object() {
                    lines.push("› Baseline".into());
                    lines.extend(detail::tests(&row["tests"]));
                }
                lines.push(format!("Filter findings with /config:{name}"));
            }
            lines.push("› Recheck this build separately".into());
            lines.push(string(&row["command"]).into());
            pages.push((heading, lines));
        }
        self.prompt(Prompt::Explore(List {
            title: format!(
                "Configurations · {}/{} completed · type to filter",
                m["completed"],
                list(&m["rows"]).len()
            ),
            pages,
        }));
    }
    pub fn test_browser(&mut self) {
        if !self.baseline_tests().is_object() && !self.selected()["tests"].is_object() {
            let reason = if self.report()["invocation"]["tests"] == true {
                "No test details for this selection. In a matrix press M to inspect the baseline for each build."
            } else {
                "No tests were requested. Press Esc then t to review scope and request execution."
            };
            self.info("Test evidence", vec![reason.into()]);
        } else {
            self.prompt(Prompt::Explore(List::tests(self)));
        }
    }
    pub fn gaps(&mut self) {
        if self.report()["audit"] != true {
            self.info(
                "Audit coverage",
                vec![
                    "This is a compiler check. Press Esc then x to review the audit scope.".into(),
                ],
            );
        } else if list(&self.report()["audit_gaps"]).is_empty() {
            self.info("Audit coverage",vec!["No unconfirmed or unsuccessful sites in this selection. Other builds may include different code.".into()]);
        } else {
            self.prompt(Prompt::Explore(List::gaps(self.report())));
        }
    }
}
