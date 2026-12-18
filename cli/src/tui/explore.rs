//! Drill into evidence that is often longer than the terminal. Only recorded
//! rows enter the picker. The picker cannot start verification or an edit.
use super::*;

pub(super) struct List {
    pub title: String,
    pub pages: Vec<(String, Vec<String>)>,
    /// Opened from the Tests dialog, so Esc leads back there.
    pub tests: bool,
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
                "Audit coverage · {} unsuccessful or unconfirmed",
                gaps.len()
            ),
            pages,
            tests: false,
        }
    }

    pub fn tests(app: &App) -> Self {
        let before = app.baseline_tests();
        let after = &app.selected()["tests"];
        let it = detail::noun(app.report());
        let label = if after.is_object() {
            format!("{it} {}", handle(app.selected()))
        } else {
            format!("without any {it}")
        };
        let mut pages = vec![];
        let mut overview = vec![format!("› Without any {it}")];
        overview.extend(detail::tests(before, it).into_iter().skip(1));
        if after.is_object() {
            overview.push(String::new());
            overview.push(format!("› With {label}"));
            overview.extend(detail::tests(after, it).into_iter().skip(1));
        }
        pages.push((
            format!(
                "Overview   {}",
                detail::test_chip(app.report(), app.selected()).1
            )
            .trim_end()
            .to_owned(),
            overview,
        ));
        for (side, key, tag) in [
            (
                after,
                "new_failure_details",
                format!("Fails with this {it}"),
            ),
            (
                after,
                "existing_failure_details",
                "Already failing".to_owned(),
            ),
            (before, "failure_details", format!("Fails without any {it}")),
        ] {
            for d in list(&side[key]) {
                let tag = if d["baseline_passed"] == false {
                    format!("Fails with this {it} · could not run before it")
                } else {
                    tag.clone()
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
        // One row for each test target. What it said before the edit is
        // added only where the edit made a difference.
        let verdict = |t: &Value| {
            if t["custom_unparsed"] == true {
                "custom harness · no counts".to_owned()
            } else {
                detail::counts(t)
            }
        };
        let same = |a: &Value, b: &Value| {
            ["package", "kind", "file", "target"]
                .iter()
                .all(|key| a[*key] == b[*key])
        };
        let shown = if after.is_object() { after } else { before };
        let mut rows = list(&shown["targets"])
            .iter()
            .map(|t| (t, true))
            .collect::<Vec<_>>();
        if after.is_object() {
            let gone = list(&before["targets"])
                .iter()
                .filter(|b| !list(&after["targets"]).iter().any(|a| same(a, b)));
            rows.extend(gone.map(|t| (t, false)));
        }
        for (t, ran) in rows {
            let pkg = string(&t["package"]);
            let file = string(&t["file"]);
            let target = string(&t["target"]);
            let kind = string(&t["kind"]);
            let now = verdict(t);
            let earlier = list(&before["targets"])
                .iter()
                .find(|b| after.is_object() && same(b, t))
                .map(verdict);
            let outcome = match (&earlier, ran) {
                (_, false) => format!("did not run with the {it} · before it: {now}"),
                (Some(was), true) if *was != now => format!("{now} · before the {it}: {was}"),
                _ => now.clone(),
            };
            let heading = format!("{file} · {kind} · {outcome}");
            let mut lines = vec![format!("› {pkg} · {kind} · {target}"), file.into(), outcome];
            let side = if ran { shown } else { before };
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
            lines.push("Passing tests do not prove that the changed line ran.".into());
            pages.push((heading, lines));
        }
        Self {
            title: format!("Every test · {label}"),
            pages,
            tests: true,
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
                    lines.push("› Tests without any change".into());
                    lines.extend(detail::tests(&row["tests"], "change").into_iter().skip(1));
                }
                lines.push(format!("Filter findings with /config:{name}"));
            }
            lines.push("› Recheck this build separately".into());
            lines.push(string(&row["command"]).into());
            pages.push((heading, lines));
        }
        self.prompt(Prompt::Explore(List {
            title: format!(
                "Configurations · {}/{} completed",
                m["completed"],
                list(&m["rows"]).len()
            ),
            pages,
            tests: false,
        }));
    }
    pub fn test_browser(&mut self) {
        if !self.baseline_tests().is_object() && !self.selected()["tests"].is_object() {
            let reason = if self.report()["matrix"].is_object() {
                "No test details for this selection. M shows the tests of each build."
            } else if self.report()["invocation"]["tests"] == true {
                "No test ran for this result, because there was no fix to test."
            } else {
                "Tests were off for this result. Press Esc, then t, to turn them on."
            };
            self.info("Tests", vec![reason.into()]);
        } else {
            self.prompt(Prompt::Explore(List::tests(self)));
        }
    }
    pub fn gaps(&mut self) {
        if self.report()["audit"] != true {
            self.info(
                "Audit coverage",
                vec![
                    "This is a check, not an audit. Press Esc, then x, to switch to Audit.".into(),
                ],
            );
        } else if list(&self.report()["audit_gaps"]).is_empty() {
            self.info("Audit coverage",vec!["No unconfirmed or unsuccessful sites in this selection. Other builds may include different code.".into()]);
        } else {
            self.prompt(Prompt::Explore(List::gaps(self.report())));
        }
    }
}
