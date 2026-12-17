//! Expand a display diff only from the report's saved context. Never read a
//! newer working tree or change the bytes sent to Copy, Apply or Undo.
use super::*;
use std::collections::BTreeMap;
use std::fmt::Write as _;

fn range(word: &str, sign: char) -> Option<(usize, usize)> {
    let n = word.strip_prefix(sign)?;
    let (at, count) = n.split_once(',').unwrap_or((n, "1"));
    Some((at.parse().ok()?, count.parse().ok()?))
}

fn header(line: &str) -> Option<(usize, usize, usize, usize)> {
    let mut words = line.strip_prefix("@@ ")?.split_whitespace();
    let (old, n) = range(words.next()?, '-')?;
    let (new, m) = range(words.next()?, '+')?;
    (n > 0 && m > 0 && words.next()? == "@@").then_some((old, n, new, m))
}

pub(super) fn expand(case: &Value, raw: &str) -> String {
    let mut files = BTreeMap::new();
    for pin in list(&case["pins"]) {
        let lines = files
            .entry(string(&pin["file"]))
            .or_insert_with(BTreeMap::new);
        for row in list(&pin["context"]) {
            if let (Some(n), Some(text)) = (row["line"].as_u64(), row["text"].as_str()) {
                lines.insert(n as usize, text);
            }
        }
    }
    let mut result = String::new();
    let mut file = "";
    let mut floor = 1;
    let mut rows = raw.lines().peekable();
    while let Some(row) = rows.next() {
        if let Some(name) = row.strip_prefix("--- a/") {
            file = name;
            floor = 1;
        }
        let (Some((old, n, new, m)), Some(lines)) = (header(row), files.get(file)) else {
            let _ = writeln!(result, "{row}");
            continue;
        };
        // Add at most three contiguous, unchanged lines on each side.
        // Never repeat a line already shown in a neighbouring hunk.
        let mut start = old;
        while start > floor
            && old - start < 3
            && new > old - start + 1
            && lines.contains_key(&(start - 1))
        {
            start -= 1;
        }
        let end = old.saturating_add(n);
        let mut body = Vec::new();
        while rows
            .peek()
            .is_some_and(|s| !s.starts_with("@@ ") && !s.starts_with("--- a/"))
        {
            body.push(rows.next().unwrap());
        }
        let ceiling = rows
            .peek()
            .and_then(|line| header(line))
            .map_or(usize::MAX, |h| h.0);
        let mut stop = end;
        while stop < ceiling && stop - end < 3 && lines.contains_key(&stop) {
            stop += 1;
        }
        let extra = (old - start) + (stop - end);
        let _ = writeln!(
            result,
            "@@ -{start},{} +{},{} @@",
            n.saturating_add(extra),
            new.saturating_sub(old - start),
            m.saturating_add(extra)
        );
        for i in start..old {
            let _ = writeln!(result, " {}", clean(lines[&i]));
        }
        for item in body {
            let _ = writeln!(result, "{item}");
        }
        for i in end..stop {
            let _ = writeln!(result, " {}", clean(lines[&i]));
        }
        floor = stop;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neighbouring_hunks_do_not_repeat_context_or_cross_files() {
        let case = serde_json::json!({"pins":[{"file":"foo.rs","context":[
            {"line":1,"text":"begin"},{"line":3,"text":"middle"},{"line":4,"text":"last"},
            {"line":6,"text":"end"},{"line":8,"text":"gap"}]}]});
        let raw = "--- a/foo.rs\n+++ b/foo.rs\n@@ -2 +2,2 @@\n-x\n+y\n+z\n@@ -5 +6 @@\n-a\n+b\n--- a/bar.rs\n+++ b/bar.rs\n@@ -2 +2 @@\n-u\n+v";
        let expanded = expand(&case, raw);
        assert!(expanded.contains(
            "@@ -1,4 +1,5 @@\n begin\n-x\n+y\n+z\n middle\n last\n@@ -5,2 +6,2 @@\n-a\n+b\n end"
        ));
        assert!(!expanded.contains("gap"));
        assert_eq!(expanded.matches("begin").count(), 1);
    }
}
