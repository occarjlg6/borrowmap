//! Describe the user's selection separately from artifacts Cargo happened
//! to compile as dependencies. On a clean check use compiler-artifact
//! features so "default" is not mistaken for "no features".
use super::*;
use crate::args;

impl Lab<'_> {
    pub fn selection(&self, report: &Value) -> Value {
        let members = list(&self.meta["packages"]);
        let selected = self
            .selected
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let names = members
            .iter()
            .map(|p| name(&p["name"]))
            .collect::<BTreeSet<_>>();
        let exact = selected.is_subset(&names);
        let omitted = names.difference(&selected).copied().collect::<Vec<_>>();
        let mut available = vec![];
        let mut inactive = vec![];
        for p in members {
            let pkg = name(&p["name"]);
            if !selected.contains(pkg) {
                continue;
            }
            if let Some(features) = p["features"].as_object() {
                for f in features.keys().filter(|f| *f != "default") {
                    let display = if selected.len() == 1 {
                        f.clone()
                    } else {
                        format!("{pkg}/{f}")
                    };
                    available.push(display.clone());
                    let seen = &report["active_features"][pkg];
                    if report["ok"] == true
                        && seen.is_array()
                        && !list(seen).iter().any(|key| key == f)
                    {
                        inactive.push(display);
                    }
                }
            }
        }
        let mut features = vec![];
        let mut requested = vec![];
        let mut targets = vec![];
        let mut it = self.opt.flags.iter().map(String::as_str);
        while let Some(flag) = it.next() {
            match flag {
                "--no-default-features" => features.push("no default features".to_string()),
                "--all-features" => features.push("all features".to_string()),
                "-F" | "--features" => requested.extend(it.next()),
                _ if flag.starts_with("-F") => requested.push(flag[2..].trim_start_matches('=')),
                _ if flag.starts_with("--features=") => {
                    requested.push(&flag["--features=".len()..])
                }
                "--target" | "--bin" | "--bench" | "--test" | "--example" => {
                    targets.push(flag);
                    targets.extend(it.next());
                }
                _ if matches!(
                    flag.split('=').next(),
                    Some(
                        "--target"
                            | "--lib"
                            | "--bin"
                            | "--bench"
                            | "--example"
                            | "--test"
                            | "--tests"
                            | "--bins"
                            | "--benches"
                            | "--examples"
                            | "--all-targets"
                    )
                ) =>
                {
                    targets.push(flag)
                }
                _ => {}
            }
        }
        if features.is_empty() {
            features.push("default features".to_string())
        }
        features.extend(requested.iter().map(ToString::to_string));
        let manifest = self.opt.manifest.as_ref().map(|_| {
            self.root
                .join(self.cwd.strip_prefix(self.scratch).unwrap_or(Path::new("")))
                .join("Cargo.toml")
        });
        let suffix = args::manifest_suffix(manifest.as_deref());
        let selected_packages = selected.iter().copied().collect::<Vec<_>>();
        let mut hints = vec![];
        let mut mode = String::from("cargo borrowmap");
        if self.opt.audit {
            mode.push_str(" audit");
        }
        if self.opt.public {
            mode.push_str(" --public");
        }
        if let Some(rev) = &self.opt.diff {
            mode.push_str(&format!(" --diff {}", args::quote(rev)));
        }
        let offline = if self
            .opt
            .flags
            .iter()
            .any(|f| f == "--offline" || f == "--frozen")
        {
            " --offline"
        } else {
            ""
        };
        if exact && !omitted.is_empty() {
            hints.push(format!("{mode} --workspace{offline}{suffix}"));
        }
        if !inactive.is_empty() && !self.opt.flags.iter().any(|a| a == "--all-features") {
            // Offer a focused example even when all features cannot coexist.
            let package = if selected.len() == 1 && names.len() > 1 {
                let pkg = selected.first().unwrap();
                let spec = self.member_spec(pkg);
                // A scratch path is meaningful to internal commands only.
                if spec.starts_with("path+") && self.root != self.scratch {
                    // Reuse a member selection from the original invocation.
                    // Do not suggest a filesystem URL into the private mirror.
                    String::new()
                } else {
                    format!(" -p {}", args::quote(&spec))
                }
            } else if selected.len() > 1 {
                " --workspace".into()
            } else {
                String::new()
            };
            hints.push(format!(
                "{mode}{package} -F {}{offline}{suffix}",
                args::quote(&inactive[0])
            ));
        }
        json!({"selected":selected_packages, "exact":exact, "omitted": if exact {omitted}else{vec![]},
            "features":features.join(" + "),"available_features":available,"inactive_features":inactive,
            "targets":targets,"profile":self.opt.profile,"effective":args::command("cargo check",&self.opt.flags),
            "hints":hints,"manifest_path":manifest,"manifest_suffix":suffix})
    }
}
