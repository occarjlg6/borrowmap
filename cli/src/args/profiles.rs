//! Explicit check selections in Cargo metadata. There is deliberately no
//! default profile and no path for metadata to request commands or tests.
use super::{Options, Result};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Members,
    Exclude,
    Features,
    Targets,
    Triple,
    Lock,
    Network,
    Frozen,
}

fn selector(arg: &str) -> Option<(Group, bool)> {
    use Group::*;
    let (key, inline) = arg.split_once('=').map_or((arg, false), |(k, _)| (k, true));
    let (group, value) = match key {
        "--workspace" | "--all" => (Members, false),
        "-p" | "--package" => (Members, true),
        "--exclude" => (Exclude, true),
        "--no-default-features" | "--all-features" => (Features, false),
        "--features" | "-F" => (Features, true),
        "--target" => (Triple, true),
        "--lib" | "--bins" | "--tests" | "--examples" | "--benches" | "--all-targets" => {
            (Targets, false)
        }
        "--bin" | "--test" | "--example" | "--bench" => (Targets, true),
        "--locked" => (Lock, false),
        "--offline" => (Network, false),
        "--frozen" => (Frozen, false),
        s if s.starts_with("-p") && s.len() > 2 => (Members, false),
        s if s.starts_with("-F") && s.len() > 2 => (Features, false),
        _ => return None,
    };
    (value || !inline).then_some((group, value && !inline))
}

impl Options {
    pub fn resolve_profile(&mut self, meta: &Value) -> Result<()> {
        let Some(profile) = &self.profile else {
            return Ok(());
        };
        let profiles = &meta["metadata"]["borrowmap"]["profiles"];
        let Some(settings) = profiles.get(profile) else {
            let names = profiles
                .as_object()
                .map(|m| m.keys().cloned().collect::<Vec<_>>().join(", "))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "none defined".to_string());
            return Err(format!("Unknown BorrowMap profile {profile:?}. Available profiles: {names}. See cargo borrowmap help profiles."));
        };
        let invalid = || {
            format!("Profile {profile:?} needs an args array of Cargo selectors. See cargo borrowmap help profiles.")
        };
        if !settings.as_object().is_some_and(|s| s.len() == 1) {
            return Err(invalid());
        }
        let args = settings["args"].as_array().ok_or_else(invalid)?;
        let mut preset = vec![];
        let mut it = args.iter();
        // Validate even options overridden by the user. Never interpret a
        // profile value as another option or pass through an arbitrary flag.
        while let Some(item) = it.next() {
            let arg = item.as_str().ok_or_else(invalid)?;
            let Some((group, takes)) = selector(arg).filter(|_| arg != "--tests") else {
                return Err(format!("{arg:?} is not allowed in BorrowMap profiles. Use Cargo selectors only. See cargo borrowmap help profiles."));
            };
            let mut chunk = vec![arg.to_owned()];
            if takes {
                let v = it
                    .next()
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or_else(invalid)?;
                chunk.push(v.to_string());
            }
            if chunk.iter().any(|a| a.chars().any(char::is_control)) || arg.ends_with('=') {
                return Err(invalid());
            }
            preset.push((group, chunk));
        }
        let mut replaced = BTreeSet::new();
        for arg in &self.flags {
            if let Some((group, _)) = selector(arg) {
                replaced.insert(group);
                if group == Group::Members {
                    replaced.insert(Group::Exclude);
                }
            }
        }
        let mut flags = preset
            .into_iter()
            .filter(|(g, _)| !replaced.contains(g))
            .flat_map(|(_, args)| args)
            .collect::<Vec<_>>();
        flags.append(&mut self.flags);
        self.flags = flags;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn explicit_cli_selectors_replace_their_group() {
        let meta = json!({"metadata":{"borrowmap":{"profiles":{"ci":{"args":["--workspace","--exclude","other","--all-features","--locked","--all-targets"]}}}}});
        let mut o = Options {
            profile: Some("ci".into()),
            flags: vec!["-p".into(), "ui".into(), "-Flabels".into()],
            ..Default::default()
        };
        o.resolve_profile(&meta).unwrap();
        assert_eq!(
            o.flags,
            ["--locked", "--all-targets", "-p", "ui", "-Flabels"]
        );
        assert!(!o.tests);
    }
    #[test]
    fn profiles_cannot_request_execution_or_extra_cargo_flags() {
        for args in [
            json!(["apply", "1"]),
            json!(["--tests"]),
            json!(["--verify-tests"]),
            json!(["--open"]),
            json!(["--features", "--config"]),
            json!(["--config", "x"]),
            json!(["--target-dir=b"]),
        ] {
            let mut o = Options {
                profile: Some("fast".into()),
                ..Default::default()
            };
            let meta = json!({"metadata":{"borrowmap":{"profiles":{"fast":{"args":args}}}}});
            assert!(o.resolve_profile(&meta).is_err());
        }
    }
}
