//! Bounded, read-only configuration comparisons. A proposal from one
//! build must never become permission to write code in a different build.
use super::*;
use cargo_borrowmap::actions;
mod planner;

pub fn preview(start: &Path, mut opt: Options) -> Result<i32> {
    let meta = metadata(start, &opt.run)?;
    opt.resolve_profile(&meta)?;
    let root = Path::new(
        meta["workspace_root"]
            .as_str()
            .ok_or("Missing workspace root")?,
    );
    let mut plan = planner::prepare(start, root, &meta, &opt)?;
    if opt.tests {
        let lab = lab::Lab::new(root, root, start, &meta, &opt);
        plan.description["test_plan"] = lab.audit_test_plan(plan.rows.len())?;
    }
    opt.run.checkpoint()?;
    let d = &plan.description;
    if opt.json {
        println!("{d}");
        return Ok(0);
    }
    let names = |key: &str| {
        list(&d["selection"][key])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!(
        "Configuration plan · {} builds · {} Cargo checks maximum · {}s",
        plan.rows.len(),
        plan.checks,
        plan.seconds
    );
    println!("Packages   {}", terminal::clean(&names("selected")));
    if !names("omitted").is_empty() {
        println!("Excluded   {}", terminal::clean(&names("omitted")));
    }
    println!("Preview only. No builds, tests or reports written.");
    if opt.tests {
        let plan = &d["test_plan"];
        println!(
            "Tests      Up to {} passes across {} builds · {} · provisional",
            plan["passes_at_most"],
            list(&d["rows"]).len(),
            string(&plan["scope"])
        );
        if !list(&plan["excluded"]).is_empty() {
            let names = list(&plan["excluded"])
                .iter()
                .map(string)
                .collect::<Vec<_>>()
                .join(", ");
            println!("Policy     Skips {}", terminal::clean(&names));
        }
        println!("Includes baselines and potential edits before probes or Git filtering. A pass can contain zero tests. Tests can modify data and contact services.");
    }
    for row in &plan.rows {
        println!(
            "\n{}  {}",
            row.name,
            terminal::clean(string(&row.description["reason"]))
        );
        println!("    {}", terminal::clean(string(&row.description["check"])));
        println!(
            "    {}",
            terminal::clean(string(&row.description["command"]))
        );
    }
    if d["omitted_count"] != 0 {
        println!(
            "\n{} proposals outside --max-configs. Run individually or increase the limit.",
            d["omitted_count"]
        );
        for r in list(&d["omitted"]).iter().take(6) {
            println!("    {}", terminal::clean(string(&r["command"])));
        }
        if list(&d["omitted"]).len() > 6 {
            println!("    Use --plan --json for more commands.");
        }
    }
    for note in list(&d["notes"]) {
        println!("\n{}", terminal::clean(string(note)));
    }
    println!(
        "Run the selected builds with {}",
        terminal::clean(&opt.plain_command())
    );
    Ok(0)
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
type Key = (String, String, String, String);
fn site(v: &Value) -> Key {
    (
        string(&v["package"]).into(),
        string(&v["id"]).into(),
        string(&v["category"]).into(),
        string(&v["title"]).into(),
    )
}

#[derive(Default)]
struct Observations {
    cases: BTreeMap<Key, Value>,
    gaps: Vec<Value>,
    trace: Vec<Value>,
    missed: BTreeMap<Key, bool>,
    evidence: BTreeMap<Key, Vec<Value>>,
    review_id: usize,
}
impl Observations {
    fn record(&mut self, report: &mut Value, name: &str, requested: bool) {
        for mut line in take(report, "trace") {
            line["configuration"] = json!(name);
            self.trace.push(line);
        }
        for mut gap in take(report, "audit_gaps") {
            let key = site(&gap);
            gap["configuration"] = json!(name);
            let unseen = gap["reason"] == "could not confirm this site is compiled";
            *self.missed.entry(key.clone()).or_default() |= unseen;
            self.evidence.entry(key).or_default().push(json!({"configuration":name,"result":if unseen{"unconfirmed"}else{"unsuccessful"},"reason":gap["reason"]}));
            self.gaps.push(gap);
        }
        for mut case in take(report, "cases") {
            let key = site(&case);
            let mut fixes = take(&mut case, "fixes");
            for f in &mut fixes {
                if let Some(fields) = f.as_object_mut() {
                    fields.remove("number");
                    fields.remove("review_id");
                }
                if !string(&f["patch"]).is_empty() && f["check"] == "ok" {
                    self.review_id += 1;
                    f["review_id"] = json!(format!("r{}", self.review_id));
                }
                f["tier"] = json!("blocked");
                f["edits"] = json!([]);
                f["configuration"] = json!(name);
                f["title"] = json!(format!("[{name}] {}", string(&f["title"])));
                let mut warning =
                    "Configuration comparison only. Run a single audit to check this edit."
                        .to_owned();
                if let Some(s) = f["summary_warning"].as_str() {
                    warning.push(' ');
                    warning.push_str(s);
                }
                f["advisory"] = json!(warning);
                actions::annotate(f, requested);
                self.evidence.entry(key.clone()).or_default().push(json!({"configuration":name,"result":"compiled","tests":f["tests_label"],"review_id":f["review_id"]}));
            }
            let merged=self.cases.entry(key).or_insert_with(||{
                case["guidance"]=json!("Inspect each configuration separately. The same change may fail in another build.");
                case["fixes"]=json!([]);
                case
            });
            merged["fixes"].as_array_mut().unwrap().append(&mut fixes);
        }
    }
    fn finish(mut self, out: &mut Value) {
        for k in self.cases.keys() {
            self.missed.remove(k);
        }
        let unconfirmed = self.missed.values().filter(|x| **x).count();
        let found = self.cases.len();
        let count = found + self.missed.len();
        out["examined"] = json!(count);
        out["audit_counts"] = json!({"sites":count,"findings":found,"unconfirmed":unconfirmed,"other":self.missed.len()-unconfirmed});
        let mut cases = self
            .cases
            .into_iter()
            .map(|(key, mut v)| {
                v["matrix_evidence"] = Value::Array(self.evidence.remove(&key).unwrap_or_default());
                v
            })
            .collect::<Vec<_>>();
        // Preserve source order within packages when several rows discover
        // different sites. Distinct lines are distinct, even for namesakes.
        cases.sort_by(|a, b| {
            let by_position =
                |c: &Value| (c["pins"][0]["line"].as_u64(), c["pins"][0]["col"].as_u64());
            lab::audit::priority(a)
                .cmp(&lab::audit::priority(b))
                .then_with(|| string(&a["package"]).cmp(string(&b["package"])))
                .then_with(|| string(&a["pins"][0]["file"]).cmp(string(&b["pins"][0]["file"])))
                .then_with(|| by_position(a).cmp(&by_position(b)))
        });
        out["cases"] = Value::Array(cases);
        out["trace"] = Value::Array(self.trace);
        out["audit_gaps"] = Value::Array(self.gaps);
    }
}
fn take(report: &mut Value, key: &str) -> Vec<Value> {
    report[key]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default()
}

pub fn execute(
    start: &Path,
    root: &Path,
    meta: &Value,
    opt: &Options,
) -> Result<(Value, workspace::Inputs)> {
    let plan = planner::prepare(start, root, meta, opt)?;
    opt.run.set_budget(plan.checks, plan.seconds)?;
    let mut first: Option<(Value, workspace::Inputs)> = None;
    let mut obs = Observations::default();
    let mut results = vec![];
    let mut complete = 0;
    let planned = plan.rows.len();
    let mut builds = opt.run.stage("builds", planned);
    for mut row in plan.rows {
        opt.run.checkpoint()?;
        let record = &mut row.description;
        let before = opt.run.trial_count();
        if let Some(reason) = opt.run.bound_reason() {
            record["status"] = json!("skipped");
            record["problem"] = json!(reason);
        } else {
            let label = format!(
                "Configuration {} of {planned} · {}",
                row.name,
                string(&record["reason"])
            );
            if opt.run.interactive() {
                opt.run.event(runner::Event::Phase(label));
            } else if !opt.short && !opt.json {
                eprintln!("{}", terminal::clean(&label));
            }
            let result = engine::analyze_row(start, root, meta, &row.opt, true);
            opt.run.checkpoint()?;
            if let Some(reason) = opt.run.bound_reason() {
                record["status"] = json!("incomplete");
                record["problem"] = json!(reason);
            } else {
                match result {
                    Ok((mut report, inputs)) => {
                        if let Some((previous, sources)) = &first {
                            if *sources != inputs
                                || previous["by"]["version"] != report["by"]["version"]
                                || previous["git"] != report["git"]
                            {
                                return Err("Workspace or compiler changed between builds. The previous report was kept.".into());
                            }
                        }
                        complete += 1;
                        record["status"] = json!("complete");
                        for k in [
                            "selection",
                            "active_features",
                            "tests",
                            "audit_counts",
                            "compiled_packages",
                            "warnings",
                            "seeded_units",
                            "retained_units",
                            "scratch_bytes",
                        ] {
                            if let Some(value) = report.get(k) {
                                record[k] = value.clone();
                            }
                        }
                        obs.record(&mut report, &row.name, opt.tests);
                        if first.is_none() {
                            first = Some((report, inputs));
                        }
                    }
                    Err(problem) => {
                        record["status"] = json!("failed");
                        record["problem"] = json!(terminal::cut(&terminal::clean(&problem), 512));
                    }
                }
            }
        }
        record["cargo_checks"] = json!(opt.run.trial_count() - before);
        results.push(row.description);
        builds.finish(1);
    }
    drop(builds);
    let Some((mut out, inputs)) = first else {
        return Err(format!("No configuration completed. {} The previous report was kept. Inspect cargo borrowmap audit --matrix --plan.",string(&results[0]["problem"])));
    };
    obs.finish(&mut out);
    if let Some(base) = out.as_object_mut() {
        for field in [
            "active_features",
            "tests",
            "warnings",
            "retained_units",
            "scratch_bytes",
        ] {
            base.remove(field);
        }
    }
    out["seeded_units"] = json!(results
        .iter()
        .filter_map(|r| r["seeded_units"].as_u64())
        .sum::<u64>());
    out["compiled_packages"] = json!(results
        .iter()
        .flat_map(|r| list(&r["compiled_packages"]))
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>());
    out["matrix"] = plan.description;
    out["matrix"]["rows"] = Value::Array(results);
    out["matrix"]["kind"] = json!("borrowmap-matrix");
    out["matrix"]["completed"] = json!(complete);
    out["matrix"]["site_attempts"] = json!(list(&out["matrix"]["rows"])
        .iter()
        .filter_map(|row| row["audit_counts"]["sites"].as_u64())
        .sum::<u64>());
    out["matrix"]["partial"] = json!(complete != planned);
    out["matrix"]["cargo_checks"] = json!(opt.run.trial_count());
    out["selection"] = out["matrix"]["selection"].clone();
    out["selection"]["features"] =
        json!(format!("{complete}/{planned} configurations · review only"));
    out["selection"]["hints"] = json!([]);
    out["invocation"]["plain"] = json!(opt.plain_command());
    out["invocation"]["matrix"] = json!(true);
    out["by"]["command"] = json!(opt.plain_command());
    out["by"]["check"] = json!("See matrix.rows for the Cargo command of each configuration");
    Ok((out, inputs))
}
