//! Read-only index of evidence already present in a report. One row per
//! alternative prevents a passing test on one patch from endorsing another.
use crate::{list, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FIELDS: &[&str] = &[
    "package",
    "target",
    "path",
    "error",
    "kind",
    "impact",
    "fix",
    "id",
    "edits",
    "status",
    "eligibility",
    "tests",
    "test-kind",
    "allocation",
    "effects",
    "api",
    "sync",
    "panic",
    "confidence",
    "feature",
    "profile",
    "triple",
    "config",
    "git",
];

#[derive(Default)]
struct Facts {
    tags: Vec<(&'static str, String)>,
    text: String,
}

impl Facts {
    fn add(&mut self, field: &'static str, value: &str) {
        if !value.is_empty() {
            let pair = (field, value.replace('\\', "/").to_lowercase());
            if !self.tags.contains(&pair) {
                self.tags.push(pair);
            }
        }
    }
    fn text(&mut self, v: &Value) {
        if let Some(s) = v.as_str() {
            self.text.push(' ');
            self.text.push_str(&s.to_lowercase().replace('\\', "/"));
        }
    }
}

struct Row {
    case: Facts,
    choices: Vec<Facts>,
}
#[derive(Default)]
pub struct Index {
    rows: Vec<Row>,
    values: BTreeMap<&'static str, BTreeMap<String, usize>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub fixes: Vec<usize>,
}

pub fn items(report: &Value) -> impl Iterator<Item = &Value> {
    list(&report["cases"]).iter().chain(list(&report["other"]))
}
pub fn item(report: &Value, index: usize) -> &Value {
    let cases = list(&report["cases"]);
    cases
        .get(index)
        .unwrap_or_else(|| &report["other"][index.saturating_sub(cases.len())])
}
pub fn primary(case: &Value) -> &Value {
    let pins = list(&case["pins"]);
    pins.iter()
        .find(|p| p["macro_call"] == true)
        .or_else(|| pins.iter().find(|p| p["primary"] == true))
        .or_else(|| pins.first())
        .unwrap_or(&Value::Null)
}
pub fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn handle(f: &Value) -> String {
    f["number"]
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| string(&f["review_id"]).to_string())
}

fn slug(value: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    let mut lower = false;
    for c in value.chars() {
        if !c.is_alphanumeric() {
            dash = true;
            continue;
        }
        if !s.is_empty() && (dash || (lower && c.is_uppercase())) {
            s.push('-');
        }
        dash = false;
        lower = c.is_lowercase();
        s.extend(c.to_lowercase());
    }
    s
}
fn dimension(value: &str) -> String {
    match value {
        "Internal signature" => "internal".into(),
        "Public API · workspace only" => "public".into(),
        "No signature change" => "unchanged".into(),
        "Order of effects changes" => "reorders".into(),
        "Copies a value" => "copies".into(),
        "No added check" => "none-added".into(),
        "Scalar result" => "scalar".into(),
        "Replaces stored value" => "replaces-value".into(),
        other => slug(other),
    }
}
fn choice(f: &Value, package: &str, r: &Value) -> Facts {
    let mut out = Facts::default();
    out.text(&f["title"]);
    out.text(&f["cost"]);
    out.add("id", &handle(f));
    out.add("config", string(&f["configuration"]));
    out.add("fix", &slug(string(&f["kind"])));
    out.add("eligibility", string(&f["permission"]));
    out.add(
        "status",
        match string(&f["check"]) {
            "ok" => "verified",
            s => s,
        },
    );
    out.add("tests", string(&f["tests_verdict"]));
    for field in ["api", "effects", "sync", "panic", "allocation"] {
        let v = &f["dimensions"][if field == "sync" {
            "synchronization"
        } else {
            field
        }];
        out.add(field, &dimension(string(v)));
    }
    for file in list(&f["modified_files"]) {
        out.add("edits", string(file));
    }
    if let Some(kinds) = f["tests"]["by_kind"].as_object() {
        for (kind, n) in kinds {
            if n["passed"].as_u64().unwrap_or(0) > 0 || n["failed"].as_u64().unwrap_or(0) > 0 {
                out.add("test-kind", kind);
            }
        }
    }
    if f["verified_solo"] == true && f["check"] == "ok" {
        out.add("confidence", "solo");
    }
    if f["batch"].as_u64().is_some_and(|n| n > 1) {
        out.add("confidence", "batch");
    }
    if f["tests"]["incomplete"] == true {
        out.add("confidence", "incomplete");
    }
    if !list(&f["unchecked_dependents"]).is_empty() {
        out.add("confidence", "dependents-unchecked");
    }
    if !list(&f["configuration_checks"]).is_empty() {
        out.add("confidence", "defaults-checked");
    }
    if f["check"] == "unverified" {
        out.add("confidence", "unconfirmed");
    }
    let mut enabled = &f["checked_features"][package];
    if !enabled.is_array() && f["configuration"].is_string() {
        if let Some(row) = list(&r["matrix"]["rows"])
            .iter()
            .find(|row| row["name"] == f["configuration"])
        {
            enabled = &row["active_features"][package];
        }
    }
    if !enabled.is_array() && f.is_null() {
        enabled = &r["active_features"][package];
    }
    for feature in list(enabled) {
        out.add("feature", string(feature));
    }
    if enabled.is_array() && list(enabled).is_empty() {
        out.add("feature", "(empty)");
    }
    out
}

impl Index {
    pub fn new(report: &Value) -> Self {
        let mut me = Self::default();
        for c in items(report) {
            let mut case = Facts::default();
            let package = string(&c["package"]);
            let pin = primary(c);
            case.add("package", package);
            case.add("target", string(&c["target"]));
            case.add("path", string(&pin["file"]));
            case.add("error", string(&c["code"]));
            case.add("kind", string(&c["kind"]));
            case.add("kind", string(&c["category"]));
            case.add("impact", string(&c["impact"]));
            case.add("profile", string(&report["selection"]["profile"]));
            case.add("config", string(&c["configuration"]));
            if let Some(base) = report["audit_diff"]["revision"].as_str() {
                case.add("git", base);
            }
            let flags = list(&report["invocation"]["flags"]);
            for (i, arg) in flags.iter().enumerate() {
                if arg == "--target" {
                    if let Some(t) = flags.get(i + 1) {
                        case.add("triple", string(t));
                    }
                } else if let Some(t) = string(arg).strip_prefix("--target=") {
                    case.add("triple", t);
                }
            }
            for v in [
                &c["function"],
                &c["title"],
                &c["code"],
                &c["package"],
                &pin["file"],
                &c["cause"],
            ] {
                case.text(v);
            }
            let mut choices = Vec::new();
            for f in list(&c["fixes"]) {
                choices.push(choice(f, package, report));
            }
            if choices.is_empty() {
                case.add("eligibility", "none");
            }
            let any_verified = list(&c["fixes"]).iter().any(|f| f["check"] == "ok");
            if !any_verified {
                case.add("status", "no-verified-fix");
            }
            let mut distinct = BTreeSet::new();
            for tag in case.tags.iter().chain(choices.iter().flat_map(|f| &f.tags)) {
                if distinct.insert(tag) {
                    *me.values
                        .entry(tag.0)
                        .or_default()
                        .entry(tag.1.clone())
                        .or_default() += 1;
                }
            }
            me.rows.push(Row { case, choices });
        }
        me
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn fields(&self) -> impl Iterator<Item = &'static str> + '_ {
        FIELDS
            .iter()
            .copied()
            .filter(|f| self.values.contains_key(f))
    }
    pub fn values(&self, field: &str) -> impl Iterator<Item = (&str, usize)> {
        self.values
            .get(field)
            .into_iter()
            .flatten()
            .map(|(s, n)| (s.as_str(), *n))
    }
    pub fn search(&self, raw: &str) -> Result<Vec<Hit>> {
        let expr = Query::parse(raw)?;
        for (field, terms) in &expr.groups {
            if let Some(tag) = terms.include.iter().chain(&terms.exclude).find(|v| {
                matches!(
                    field.as_str(),
                    "status"
                        | "impact"
                        | "eligibility"
                        | "tests"
                        | "test-kind"
                        | "confidence"
                        | "allocation"
                        | "api"
                        | "panic"
                        | "sync"
                        | "effects"
                ) && !self
                    .values
                    .get(field.as_str())
                    .is_some_and(|a| a.contains_key(*v))
                    && !standard(field, v)
            }) {
                if field == "allocation" && tag == "none" {
                    return Err(
                        "Use allocation:no-explicit-copy. Allocation cost is not proven.".into(),
                    );
                }
                return Err(format!(
                    "Unknown {field} value {tag:?}. Press f for recorded values."
                ));
            }
            if matches!(
                field.as_str(),
                "target" | "triple" | "profile" | "feature" | "config" | "git" | "impact"
            ) && !self.values.contains_key(field.as_str())
            {
                return Err(format!(
                    "{field} was not recorded for these findings. Press f for available filters."
                ));
            }
        }
        let mut hits = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if row.choices.is_empty() {
                if expr.accepts(&row.case, None) {
                    hits.push(Hit {
                        index,
                        fixes: vec![],
                    });
                }
            } else {
                let fixes: Vec<_> = row
                    .choices
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| expr.accepts(&row.case, Some(f)))
                    .map(|(i, _)| i)
                    .collect();
                if !fixes.is_empty() {
                    hits.push(Hit { index, fixes });
                }
            }
        }
        Ok(hits)
    }
}

// Use the same token boundaries for editing, completion and parsing.
// In particular, a space inside a partial quoted path is not a separator.
pub fn last_start(raw: &str) -> usize {
    let (mut quote, mut start) = (false, 0);
    for (i, c) in raw.char_indices() {
        if c == '"' {
            quote = !quote;
        }
        if !quote && c.is_whitespace() {
            start = i + c.len_utf8();
        }
    }
    start
}
pub fn parts(raw: &str) -> Vec<String> {
    let mut quote = false;
    raw.split(|c: char| {
        if c == '"' {
            quote = !quote;
        }
        !quote && c.is_whitespace()
    })
    .filter(|s| !s.is_empty())
    .map(str::to_string)
    .collect()
}

pub fn can_save(query: &str) -> bool {
    Query::parse(query).is_ok_and(|q| {
        q.words.is_empty() && !q.groups.contains_key("id") && !q.groups.contains_key("config")
    })
}

fn standard(field: &str, value: &str) -> bool {
    let allowed=match field {
        "status"=>"verified partial rejected unverified no-verified-fix",
        "impact"=>"direct indirect low",
        "eligibility"=>"can-apply read-first review-only not-offered none",
        "tests"=>"passed not-requested not-run timeout feature-mismatch outside-scope failed-after new-failure incomplete existing-failures skipped none-ran custom-harness after-only",
        "test-kind"=>"unit integration doc example bench custom",
        "confidence"=>"solo batch incomplete dependents-unchecked defaults-checked unconfirmed",
        "allocation"=>"unknown may-allocate no-explicit-copy local-value scalar default-may-allocate conversion-may-still-allocate removes-an-explicit-clone key-may-allocate-on-a-hit shared-allocation",
        "api"=>"public internal unchanged",
        "effects"=>"reorders no-reorder copies replaces-value",
        "sync"=>"unchanged",
        "panic"=>"none-added",
        _=>return true
    };
    allowed.split_whitespace().any(|s| s == value)
}

#[derive(Default)]
struct Terms {
    include: Vec<String>,
    exclude: Vec<String>,
}
#[derive(Default)]
struct Query {
    groups: BTreeMap<String, Terms>,
    words: Vec<(String, bool, bool)>,
}
impl Query {
    fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 2048 {
            return Err("Use a filter of at most 2048 bytes.".into());
        }
        let mut q = Self::default();
        let mut quote = false;
        let mut token = String::new();
        let mut quoted_literal = false;
        let mut chars = raw.chars().chain([' ']).peekable();
        let mut commas = vec![];
        while let Some(c) = chars.next() {
            if c == '"' {
                if quote && chars.peek() == Some(&'"') {
                    chars.next();
                    token.push('"');
                    continue;
                }
                if !quote && (token.is_empty() || token == "-") {
                    quoted_literal = true;
                }
                quote = !quote;
            } else if !quote && c.is_whitespace() {
                if token.is_empty() {
                    quoted_literal = false;
                    continue;
                }
                let neg = token.starts_with('-');
                let word = token.strip_prefix('-').unwrap_or(&token);
                let normalize = |s: &str| s.replace('\\', "/").to_lowercase();
                if let Some((field, value)) = word.split_once(':').filter(|_| !quoted_literal) {
                    let field = field.to_lowercase();
                    if !FIELDS.contains(&field.as_str()) {
                        return Err(format!("Unknown field {field:?}. Use f to choose a field."));
                    }
                    let terms = q.groups.entry(field.clone()).or_default();
                    let mut start = token.len() - value.len();
                    for end in commas.iter().copied().chain([token.len()]) {
                        let s = &token[start..end];
                        if s.is_empty() {
                            return Err(format!("Enter a {field} value."));
                        }
                        if neg {
                            terms.exclude.push(normalize(s));
                        } else {
                            terms.include.push(normalize(s));
                        }
                        start = end + 1;
                    }
                } else if !word.is_empty() {
                    let fuzzy = word.starts_with('~') && !quoted_literal;
                    q.words
                        .push((normalize(&word[usize::from(fuzzy)..]), neg, fuzzy));
                }
                token.clear();
                commas.clear();
                quoted_literal = false;
            } else {
                if c == ',' && !quote && token.contains(':') {
                    commas.push(token.len());
                }
                token.push(c);
            }
        }
        if quote {
            return Err("Close the double quote to finish this filter.".into());
        }
        Ok(q)
    }
    fn accepts(&self, case: &Facts, alt: Option<&Facts>) -> bool {
        for (field, terms) in &self.groups {
            let mut known = false;
            let mut matched = terms.include.is_empty();
            for (tag, value) in case
                .tags
                .iter()
                .chain(alt.into_iter().flat_map(|a| &a.tags))
            {
                if tag != field {
                    continue;
                }
                known = true;
                let is = |s: &String| {
                    if matches!(*tag, "path" | "edits") {
                        path_match(s, value)
                    } else {
                        s == value
                    }
                };
                if terms.exclude.iter().any(is) {
                    return false;
                }
                matched |= terms.include.iter().any(is);
            }
            // Missing evidence never proves a negative about an alternative.
            if !matched || (!known && alt.is_some()) {
                return false;
            }
        }
        self.words.iter().all(|(word, neg, fuzzy)| {
            let has = |s: &str| {
                if !fuzzy {
                    return s.contains(word);
                }
                let mut it = s.chars();
                word.chars().all(|n| it.any(|c| c == n))
            };
            (has(&case.text) || alt.is_some_and(|v| has(&v.text))) != *neg
        })
    }
}

// Linear wildcard matching inside each path component. A complete ** can
// consume zero or more components. There is no recursive backtracking.
fn wild(pattern: &str, value: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return pattern == value;
    }
    let p = pattern.as_bytes();
    let t = value.as_bytes();
    let (mut i, mut j, mut star, mut resume) = (0, 0, None, 0);
    while j < t.len() {
        if p.get(i) == Some(&b'*') {
            star = Some(i);
            resume = j;
            i += 1;
        } else if p.get(i) == Some(&b'?') || p.get(i) == Some(&t[j]) {
            if p[i] == b'?' {
                if !value.is_char_boundary(j) {
                    return false;
                }
                j += value[j..].chars().next().unwrap().len_utf8();
            } else {
                j += 1;
            }
            i += 1;
        } else if let Some(s) = star {
            resume += 1;
            while resume < t.len() && !value.is_char_boundary(resume) {
                resume += 1;
            }
            j = resume;
            i = s + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == b'*')
}

fn path_match(pattern: &str, value: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return if pattern.ends_with('/') {
            value.starts_with(pattern)
        } else {
            value == pattern
        };
    }
    let mut patterns = pattern.split('/').peekable();
    let mut files = value.split('/').peekable();
    let mut after_glob = None;
    while let Some(file) = files.peek().copied() {
        match patterns.peek().copied() {
            Some("**") => {
                patterns.next();
                after_glob = Some((patterns.clone(), files.clone()));
            }
            Some(p) if wild(p, file) => {
                patterns.next();
                files.next();
            }
            _ => {
                if let Some((resume, remaining)) = &mut after_glob {
                    if remaining.next().is_none() {
                        return false;
                    }
                    patterns = resume.clone();
                    files = remaining.clone();
                } else {
                    return false;
                }
            }
        }
    }
    patterns.all(|s| s == "**")
}

pub fn subset(report: &mut Value, query: &str) -> Result<()> {
    let index = Index::new(report);
    let matches = index.search(query)?;
    let count = matches.len();
    let mut ordered = matches.into_iter().peekable();
    let mut i = 0;
    for field in ["cases", "other"] {
        if let Some(cases) = report[field].as_array_mut() {
            cases.retain_mut(|case| {
                let index = i;
                i += 1;
                let Some(hit) = ordered.next_if(|hit| hit.index == index) else {
                    return false;
                };
                // Record the match on this in-memory view only. Every choice,
                // ID and warning stays available, including non-matching ones.
                if let Some(fixes) = case["fixes"].as_array_mut() {
                    for (n, fix) in fixes.iter_mut().enumerate() {
                        fix["filter_match"] = json!(hit.fixes.binary_search(&n).is_ok());
                    }
                }
                true
            });
        }
    }
    report["subset"] = json!({"query":query,"matches":count,"total":index.len()});
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"cases":[{"code":"E0382","kind":"move","package":"api","pins":[{"file":"foo bar/src/lib.rs"}],
            "fixes":[{"permission":"can-apply","check":"ok","number":1,"tests_verdict":"passed","kind":"Clone","dimensions":{"allocation":"May allocate"}},
            {"permission":"review-only","check":"ok","review_id":"r1","tests_verdict":"none-ran","dimensions":{"allocation":"No explicit copy"}}]},
            {"package":"worker","code":"E0502","fixes":[]}]})
    }
    #[test]
    fn filter_one_alternative_at_a_time() {
        let idx = Index::new(&sample());
        assert!(idx
            .search("tests:passed allocation:no-explicit-copy")
            .unwrap()
            .is_empty());
        assert_eq!(
            idx.search(r#"path:"foo bar/**/*.rs" id:r1 eligibility:review-only"#)
                .unwrap(),
            [Hit {
                index: 0,
                fixes: vec![1]
            }]
        );
        assert_eq!(
            idx.search("package:api package:worker -tests:passed")
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            idx.search("package:api,worker eligibility:none")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(idx.search("E0382 -fix:clone").unwrap().len(), 0);
        for bad in [
            "staus:verified",
            "allocation:none",
            "path:\"unfinished",
            "tests:success",
            "status:",
            "git:HEAD",
        ] {
            assert!(idx.search(bad).is_err(), "{bad}");
        }
        let mut r = sample();
        subset(&mut r, "id:r1").unwrap();
        assert_eq!(list(&r["cases"]).len(), 1);
        assert_eq!(list(&r["cases"][0]["fixes"]).len(), 2);
        assert_eq!(r["subset"]["total"], 2);
        assert_eq!(r["cases"][0]["fixes"][0]["filter_match"], false);
        assert_eq!(r["cases"][0]["fixes"][1]["filter_match"], true);
    }
    #[test]
    fn file_patterns() {
        for p in [
            "a/b/*.rs",
            "a/**/*.rs",
            "**/b/**/?.rs",
            "a/",
            "**",
            "a/b/é.*",
            "a/b/é.rs",
        ] {
            assert!(path_match(p, "a/b/é.rs"), "{p}");
        }
        for p in ["a/*.rs", "a/**/b/x.rs", "a/b/??.rs", "c/", "a/*.rs/*"] {
            assert!(!path_match(p, "a/b/é.rs"), "{p}");
        }
    }
}
