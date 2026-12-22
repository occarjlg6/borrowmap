//! What a person is asked, and in which order. One card per problem, the
//! ones with a fix first, so that the first screen has something to say yes
//! to. A card only points into the report and never copies a claim from it.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::tui) enum Kind {
    /// At least one fix can be saved.
    Offer,
    /// A change that BorrowMap shows but never writes.
    ByHand,
    /// Nothing that was tried worked.
    Open,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::tui) enum Reply {
    /// Yes to the fix with this number.
    Fix(usize),
    Skip,
    /// Skipped before the last save. Do not ask a second time.
    Before,
}

#[derive(Clone, Debug)]
pub(in crate::tui) struct Card {
    pub case: usize,
    pub kind: Kind,
    /// Positions in the fixes of the case, best first.
    pub picks: Vec<usize>,
    pub pick: usize,
    /// How many fixes left the card because a test failed with them.
    pub dropped: usize,
    pub reply: Option<Reply>,
    /// Finds the same problem again after an edit moved its line.
    pub key: String,
}
impl Card {
    fn new(report: &Value, case: usize) -> Self {
        let c = &report["cases"][case];
        let with = |wanted: &[&str]| -> Vec<usize> {
            let allowed = |f: &Value| wanted.contains(&actions::permission(f));
            (0..)
                .zip(list(&c["fixes"]))
                .filter_map(|(i, f)| allowed(f).then_some(i))
                .collect()
        };
        let offers = with(&["can-apply", "read-first"]);
        let manual = with(&["review-only"]);
        let (kind, picks) = match (offers.is_empty(), manual.is_empty()) {
            (false, _) => (Kind::Offer, offers),
            (_, false) => (Kind::ByHand, manual),
            _ => (Kind::Open, vec![]),
        };
        let at = primary(c);
        let key = [
            &c["package"],
            &c["code"],
            &c["title"],
            &c["function"],
            &at["file"],
        ]
        .map(string)
        .join("\n")
            + string(&at["text"]).trim();
        Self {
            case,
            kind,
            picks,
            pick: 0,
            dropped: 0,
            reply: None,
            key,
        }
    }
    pub fn fix<'r>(&self, report: &'r Value) -> &'r Value {
        self.picks
            .get(self.pick)
            .map_or(&Value::Null, |i| &report["cases"][self.case]["fixes"][*i])
    }
    pub fn number(&self, report: &Value) -> Option<usize> {
        if self.kind != Kind::Offer {
            return None;
        }
        self.fix(report)["number"].as_u64()?.try_into().ok()
    }
    /// One fix can solve several problems. It carries the same number then.
    pub fn solved_by(&self, report: &Value, numbers: &[usize]) -> bool {
        let fixes = list(&report["cases"][self.case]["fixes"]);
        self.kind == Kind::Offer
            && self.picks.iter().any(|i| {
                fixes[*i]["number"]
                    .as_u64()
                    .is_some_and(|n| numbers.contains(&(n as usize)))
            })
    }
    /// Take the shown fix off the card, because it did not hold up.
    pub fn drop_pick(&mut self) {
        if self.pick < self.picks.len() {
            self.picks.remove(self.pick);
            self.dropped += 1;
        }
        self.pick = 0;
        if self.picks.is_empty() {
            self.kind = Kind::Open;
        }
    }
}

/// Every problem of a check, fixable ones first. `skipped` holds the keys
/// of problems that were skipped earlier in this session.
pub(super) fn problems(report: &Value, skipped: &[String]) -> Vec<Card> {
    let mut cards: Vec<_> = (0..list(&report["cases"]).len())
        .map(|i| Card::new(report, i))
        .collect();
    for card in &mut cards {
        if skipped.contains(&card.key) {
            card.reply = Some(Reply::Before);
        }
    }
    cards.sort_by_key(|c| match c.kind {
        Kind::Offer => 0,
        Kind::ByHand => 1,
        Kind::Open => 2,
    });
    cards
}

/// Cleanups worth asking about, and the rest. The rest saves nothing for
/// certain or is a change that only a person can judge, so it stays
/// optional and never delays someone who only wants to know what to do.
pub(super) fn ideas(report: &Value) -> (Vec<Card>, Vec<Card>) {
    let cards = problems(report, &[]);
    cards.into_iter().partition(|card| {
        let case = &report["cases"][card.case];
        card.kind == Kind::Offer && !matches!(string(&case["impact"]), "indirect" | "low")
    })
}

/// One row of a change. Line numbers match the file before the edit for a
/// removed row and after it for an added one.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::tui) enum Row<'a> {
    File(&'a str),
    Old(usize, &'a str),
    New(usize, &'a str),
    /// An unchanged row between two edits. A line that moves would look
    /// like it was removed and added back without it.
    Same(usize, &'a str),
}

/// Only what changes. The unchanged rows around it are for `git apply`, and
/// the card already shows the lines that matter.
pub(in crate::tui) fn rows(patch: &str) -> Vec<Row<'_>> {
    let mut rows = vec![];
    // Unchanged rows since the last edit, kept until another edit follows.
    let mut between = vec![];
    let mut edited = false;
    let (mut old, mut new) = (0, 0);
    let mut header = true;
    for line in patch.lines() {
        if header {
            if let Some(path) = line.strip_prefix("+++ ") {
                rows.push(Row::File(path.strip_prefix("b/").unwrap_or(path)));
            }
        }
        if let Some(at) = line.strip_prefix("@@ -") {
            let start = |s: &str| s.split([',', ' ']).next().and_then(|n| n.parse().ok());
            old = start(at).unwrap_or(0);
            new = at.split_once(" +").and_then(|(_, s)| start(s)).unwrap_or(0);
            header = false;
            edited = false;
            between.clear();
        } else if line.starts_with("--- ") && (header || line.starts_with("--- a/")) {
            header = true;
        } else if header || line.starts_with('\\') {
            continue;
        } else if let Some(code) = line.strip_prefix('-') {
            rows.append(&mut between);
            rows.push(Row::Old(old, code));
            old += 1;
            edited = true;
        } else if let Some(code) = line.strip_prefix('+') {
            rows.append(&mut between);
            rows.push(Row::New(new, code));
            new += 1;
            edited = true;
        } else {
            if edited {
                between.push(Row::Same(new, line.get(1..).unwrap_or("")));
            }
            old += 1;
            new += 1;
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fix(number: Option<u64>, review: bool) -> Value {
        let mut f = json!({"check":"ok","tier":"local","edits":[{}]});
        if let Some(n) = number {
            f["number"] = json!(n);
        } else if review {
            f["review_id"] = json!("r1");
            f["edits"] = json!([]);
            f["advisory"] = json!("Look at the callers.");
        } else {
            f["check"] = json!("partial");
        }
        f
    }
    fn case(title: &str, impact: &str, fixes: Vec<Value>) -> Value {
        json!({"title":title,"impact":impact,"fixes":fixes,
            "pins":[{"primary":true,"file":"a.rs","line":3,"text":"  use_it(x);"}]})
    }

    #[test]
    fn problems_with_a_fix_come_first_and_a_skipped_one_is_not_asked_again() {
        let report = json!({"cases":[
            case("stuck", "", vec![fix(None, false)]),
            case("manual", "", vec![fix(None, false), fix(None, true)]),
            case("easy", "", vec![fix(None, true), fix(Some(4), false), fix(Some(5), false)]),
        ]});
        let cards = problems(&report, &[]);
        let order: Vec<_> = cards.iter().map(|c| (c.case, c.kind)).collect();
        assert_eq!(
            order,
            [(2, Kind::Offer), (1, Kind::ByHand), (0, Kind::Open)]
        );
        assert_eq!(cards[0].picks, [1, 2]);
        assert_eq!(cards[0].number(&report), Some(4));
        assert_eq!(cards[1].number(&report), None);
        assert!(cards[0].solved_by(&report, &[5]) && !cards[0].solved_by(&report, &[1]));

        // The line moved because of an edit above it.
        let mut later = report.clone();
        later["cases"][2]["pins"][0]["line"] = json!(9);
        let again = problems(&later, &[cards[0].key.clone()]);
        assert_eq!(again[0].reply, Some(Reply::Before));
        assert_eq!(again[1].reply, None);
    }

    #[test]
    fn an_idea_without_a_certain_gain_is_optional() {
        let report = json!({"cases":[
            case("by hand", "direct", vec![fix(None, true)]),
            case("maybe", "indirect", vec![fix(Some(1), false)]),
            case("saves a copy", "direct", vec![fix(Some(2), false)]),
        ]});
        let (now, later) = ideas(&report);
        assert_eq!(now.iter().map(|c| c.case).collect::<Vec<_>>(), [2]);
        assert_eq!(later.iter().map(|c| c.case).collect::<Vec<_>>(), [1, 0]);
    }

    #[test]
    fn a_failed_fix_leaves_the_card_and_the_next_one_takes_its_place() {
        let report =
            json!({"cases":[case("x", "", vec![fix(Some(1), false), fix(Some(2), false)])]});
        let mut card = problems(&report, &[]).remove(0);
        card.drop_pick();
        assert_eq!(card.number(&report), Some(2));
        card.drop_pick();
        assert_eq!((card.kind, card.number(&report)), (Kind::Open, None));
        card.drop_pick();
        assert!(card.fix(&report).is_null());
    }

    #[test]
    fn a_change_shows_only_edited_lines_with_their_numbers() {
        let patch = "--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,2 +1,2 @@\n-fn f(name: String) {\n+fn f(name: &str) {\n     body();\n@@ -6,3 +6,4 @@\n     let user = name();\n-    f(user);\n+    f(&user);\n+    done();\n     end();\n\\ No newline at end of file\n--- a/b.rs\n+++ b/b.rs\n@@ -9 +10 @@\n--- old\n+++ new\n";
        assert_eq!(
            rows(patch),
            [
                Row::File("src/main.rs"),
                Row::Old(1, "fn f(name: String) {"),
                Row::New(1, "fn f(name: &str) {"),
                Row::Old(7, "    f(user);"),
                Row::New(7, "    f(&user);"),
                Row::New(8, "    done();"),
                Row::File("b.rs"),
                // Code that starts with a minus sign is not a file header.
                Row::Old(9, "-- old"),
                Row::New(10, "++ new"),
            ]
        );
        // A moved line only makes sense next to the one it moved past.
        let patch = "--- a/a.rs\n+++ b/a.rs\n@@ -6,4 +6,4 @@\n before();\n-take(x);\n show(&x);\n+take(x);\n after();\n";
        assert_eq!(
            rows(patch)[1..],
            [
                Row::Old(7, "take(x);"),
                Row::Same(7, "show(&x);"),
                Row::New(8, "take(x);"),
            ]
        );
    }
}
