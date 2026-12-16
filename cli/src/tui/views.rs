//! Only explicit, structured presets are persistent. Search text, source,
//! shell commands and report-local fix numbers are never saved.
use super::*;
use std::collections::BTreeMap;

pub const BUILTINS: &[(&str, &str)] = &[
    ("All findings", ""),
    ("Can apply", "eligibility:can-apply"),
    ("Read first", "eligibility:read-first"),
    ("Review only", "eligibility:review-only"),
    ("No verified fix", "status:no-verified-fix"),
    ("Failures with an edit", "tests:new-failure,failed-after"),
    (
        "Limited testing",
        "tests:none-ran,not-run,not-requested,incomplete,timeout,skipped,after-only",
    ),
];

#[derive(Default)]
pub(super) struct Views {
    pub local: BTreeMap<String, (String, Sort)>,
}

impl Views {
    pub fn read(root: &Path) -> Self {
        let mut out = Self::default();
        if let Ok(data) = apply::read_views(root) {
            for (name, v) in data.as_object().into_iter().flatten().take(64) {
                let Some(sort) = Sort::ALL.into_iter().find(|s| v["sort"] == s.name()) else {
                    continue;
                };
                let Some(query) = v["query"].as_str() else {
                    continue;
                };
                if Self::valid(name, query).is_ok() {
                    out.local.insert(name.clone(), (query.into(), sort));
                }
            }
        }
        out
    }
    fn valid(name: &str, query: &str) -> Result<()> {
        if name.trim().is_empty()
            || name.len() > 48
            || name
                .chars()
                .any(|c| !c.is_alphanumeric() && !" -_".contains(c))
        {
            return Err("Use a short name with letters, numbers, spaces, - or _.".into());
        }
        if BUILTINS.iter().any(|(s, _)| s.eq_ignore_ascii_case(name)) {
            return Err("Use a different name from the built-in views.".into());
        }
        if query.chars().any(char::is_control) || !filter::can_save(query) {
            return Err(
                "Save structured filters only. Remove literal text, fix IDs and configuration IDs."
                    .into(),
            );
        }
        Ok(())
    }
    pub fn update(
        &mut self,
        root: &Path,
        old: Option<&str>,
        new: Option<(&str, &str, Sort)>,
    ) -> Result<()> {
        let mut next = self.local.clone();
        if let Some(name) = old {
            next.remove(name);
        }
        if let Some((name, q, s)) = new {
            Self::valid(name, q)?;
            if next.contains_key(name) {
                return Err("A view with that name already exists.".into());
            }
            if next.len() >= 64 {
                return Err("Remove a saved view first. Maximum 64 per workspace.".into());
            }
            next.insert(name.to_owned(), (q.to_owned(), s));
        }
        let mut data = serde_json::json!({});
        for (k, (q, s)) in &next {
            data[k] = serde_json::json!({"query":q,"sort":s.name()});
        }
        apply::save_views(root, &data)?;
        self.local = next;
        Ok(())
    }
}
