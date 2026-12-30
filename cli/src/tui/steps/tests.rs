use super::*;
use ratatui::backend::TestBackend;
use serde_json::json;

/// A moved value, with one fix per number.
fn problem(line: u64, name: &str, numbers: &[u64]) -> Value {
    let fixes: Vec<_> = numbers
        .iter()
        .map(|n| {
            json!({"number":n,"check":"ok","tier":"local","edits":[{"file":"src/a.rs"}],
                "kind":"Clone","title":"Clone the moved value","remaining":0,
                "patch":format!("--- a/src/a.rs\n+++ b/src/a.rs\n@@ -{line} +{line} @@\n-    take({name});\n+    take({name}.clone{n}());\n")})
        })
        .collect();
    json!({"id":format!("a:{line}"),"code":"E0382","kind":"move","package":"p","function":"main",
    "title":format!("borrow of moved value: `{name}`"),"rendered":"error[E0382]: moved",
    "guidance":"Separate the read and update phases.",
    "cause":format!("take takes ownership of {name} on line {line}."),
    "fixes":fixes,
    "pins":[
        {"file":"src/a.rs","line":line,"role":"move","label":"value moved here","text":format!("    take({name});")},
        {"file":"src/a.rs","line":line+1,"primary":true,"role":"conflict","label":"value borrowed here after move",
         "text":format!("    show(&{name});"),"col":11,"end_col":15,"end_line":line+1},
    ]})
}
fn report(cases: Vec<Value>) -> Value {
    json!({"report_id":"r-1","ok":false,"audit":false,"cases":cases,"other":[],"selection":{}})
}
fn view(report: Value) -> Snapshot {
    Snapshot {
        root: "/tmp/demo".into(),
        report,
        warning: None,
    }
}
fn start(report: Value) -> Steps {
    let mut s = Steps::idle(Path::new("/tmp/demo"), Options::default());
    s.loaded(view(report));
    s.shown = None;
    s
}
fn tap(s: &mut Steps, key: Key) {
    s.shown = None;
    s.input(KeyEvent::new(key, Mods::NONE));
}
fn letter(s: &mut Steps, c: char) {
    tap(s, Key::Char(c));
}
fn render(s: &mut Steps, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| draw::steps::draw(frame, s)).unwrap();
    let cells = &term.backend().buffer().content;
    let rows = cells.chunks(width as usize);
    rows.map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
/// The save that the last key asked for, as (fixes, with tests).
fn saving(s: &mut Steps) -> Option<(Vec<usize>, bool)> {
    match s.next.take() {
        Some(Task::Save { numbers, tests, .. }) => Some((numbers, tests)),
        _ => None,
    }
}
fn looking(s: &mut Steps) -> Option<bool> {
    match s.next.take() {
        Some(Task::Analyze(o)) => Some(o.audit),
        _ => None,
    }
}
fn receipt(written: &[usize], proof: Value) -> Receipt {
    Receipt {
        written: written.to_vec(),
        files: vec!["src/a.rs".into()],
        held: vec![],
        proof,
    }
}
fn held(number: usize, why: Why, tests: Value) -> Receipt {
    Receipt {
        held: vec![engine::Held {
            number,
            why,
            proof: json!({"tests":tests}),
        }],
        ..Receipt::default()
    }
}

#[test]
fn one_enter_takes_the_recommended_fix_and_saves_it_with_tests() {
    let mut s = start(report(vec![problem(7, "user", &[1, 2])]));
    let screen = render(&mut s, 100, 30);
    for text in [
        "Problem 1 of 1",
        "`user` is gone after line 7, but line 8 needs it",
        "`take` takes it on line 7 and does not give it back.",
        "needed again here",
        "Fix 1 of 2 · recommended",
        "Give away a copy and keep the original",
        "Enter  Fix it and save",
    ] {
        let plain = text.replace('`', "");
        assert!(
            screen.contains(&plain) || screen.contains(text),
            "{text}\n{screen}"
        );
    }
    tap(&mut s, Key::Enter);
    assert_eq!(s.stage, Stage::Save);
    assert_eq!(saving(&mut s), Some((vec![1], true)));
    s.saved(receipt(
        &[1],
        json!({"remaining":0,"tests":{"new_failures":0,"incomplete":false,"passed":3}}),
    ));
    let screen = render(&mut s, 100, 30);
    assert!(
        screen.contains("Saved 1 fix. Your code compiles."),
        "{screen}"
    );
    assert!(screen.contains("3 tests pass."), "{screen}");
    assert_eq!(s.status(), 0);
    let summary = s.summary().unwrap();
    assert!(
        summary.starts_with("Saved 1 fix in src/a.rs. 3 tests pass."),
        "{summary}"
    );
    assert!(summary.contains("cargo borrowmap undo"));
    letter(&mut s, 'u');
    assert!(matches!(s.next.take(), Some(Task::Revert(id)) if id == "r-1"));
    s.finish(Ok(Outcome::Reverted), false);
    assert!(render(&mut s, 100, 30).contains("Undone. Your files are as they were."));
    assert!(s.saves.is_empty());
}

#[test]
fn arrows_change_the_fix_in_place_and_enter_takes_what_is_shown() {
    let mut s = start(report(vec![problem(7, "user", &[1, 2, 3])]));
    tap(&mut s, Key::Right);
    assert!(render(&mut s, 100, 30).contains("clone2()"));
    tap(&mut s, Key::Tab);
    tap(&mut s, Key::Right);
    assert!(render(&mut s, 100, 30).contains("clone1()"), "wraps around");
    tap(&mut s, Key::Left);
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("Fix 3 of 3") && !screen.contains("recommended"));
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![3], true)));
}

#[test]
fn problems_come_one_at_a_time_and_nothing_is_saved_before_the_last() {
    let cases = vec![
        problem(3, "a", &[1]),
        problem(13, "b", &[2]),
        problem(23, "c", &[3]),
    ];
    let mut s = start(report(cases));
    assert!(render(&mut s, 100, 30).contains("Enter  Fix it   "));
    tap(&mut s, Key::Enter);
    assert!(s.next.is_none());
    assert_eq!(s.position(), (2, 3));
    // Capital letters work too.
    letter(&mut s, 'S');
    assert!(render(&mut s, 100, 30).contains("Skip and save the rest"));
    // Going back forgets that answer, and only that one.
    tap(&mut s, Key::Esc);
    assert_eq!((s.position(), s.numbers()), ((2, 3), vec![1]));
    tap(&mut s, Key::Enter);
    letter(&mut s, 's');
    assert_eq!(saving(&mut s), Some((vec![1, 2], true)));
}

#[test]
fn a_fix_that_solves_two_problems_is_asked_once() {
    let cases = vec![problem(3, "a", &[1]), problem(13, "b", &[1, 2])];
    let mut s = start(report(cases));
    assert!(render(&mut s, 100, 30).contains("Fix it and save"));
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![1], true)));
}

#[test]
fn a_clean_check_goes_on_to_ideas_unless_only_a_check_was_asked_for() {
    let clean = json!({"report_id":"r-2","ok":true,"audit":false,"cases":[],"other":[]});
    let mut s = start(clean.clone());
    assert_eq!(s.stage, Stage::Look(Look::Ideas));
    assert_eq!(looking(&mut s), Some(true));
    assert!(render(&mut s, 100, 30).contains("Your code compiles. Nothing is broken."));
    // Enter shows what was found, or ends the search if that is nothing.
    assert_eq!(s.choices()[0].act, Act::Stop);
    s.found = 1;
    assert_eq!(s.choices()[0].act, Act::Enough);
    s.finish(Err("Stopped".into()), true);
    assert_eq!((s.stage.clone(), s.status()), (Stage::Done, 0));

    let opt = Options {
        only_check: true,
        ..Options::default()
    };
    let mut s = Steps::idle(Path::new("/tmp/demo"), opt);
    s.loaded(view(clean));
    assert_eq!(s.stage, Stage::Done);
    letter(&mut s, 'l');
    assert_eq!(looking(&mut s), Some(true));
}

#[test]
fn an_audit_of_broken_code_repairs_it_first() {
    let mut s = Steps::idle(Path::new("/tmp/demo"), Options::default());
    s.look(Look::Ideas);
    assert_eq!(looking(&mut s), Some(true));
    s.finish(Err("Audit requires a clean cargo check.".into()), false);
    assert_eq!(s.stage, Stage::Look(Look::Check));
    assert_eq!(looking(&mut s), Some(false));
    s.finish(Err("No such package".into()), false);
    assert!(render(&mut s, 100, 30).contains("No such package"));
    assert_eq!(s.status(), 2);
}

#[test]
fn a_failing_test_offers_another_fix_and_then_stops_insisting() {
    let mut s = start(report(vec![problem(7, "user", &[1, 2, 3])]));
    let failure = json!({"new_failures":1,"incomplete":false,
        "new_failure_details":[{"name":"adds_up","baseline_passed":false}]});
    tap(&mut s, Key::Enter);
    s.saved(held(1, Why::Tests, failure.clone()));
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("1 test fails with this fix"), "{screen}");
    assert!(screen.contains("adds_up") && screen.contains("may have failed before"));
    tap(&mut s, Key::Enter);
    let screen = render(&mut s, 100, 30);
    assert!(
        screen.contains("Here is another way") && screen.contains("clone2()"),
        "{screen}"
    );
    assert!(!screen.contains("recommended"));
    // The same test again. Now the test is the suspect, not the fix.
    tap(&mut s, Key::Enter);
    s.next = None;
    s.saved(held(2, Why::Tests, failure));
    assert!(render(&mut s, 100, 30).contains("the fix is probably not the reason"));
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![2], false)));
    s.saved(receipt(&[2], json!({"remaining":0,"tests":null})));
    assert!(render(&mut s, 100, 30).contains("1 test still fails: adds_up."));
}

#[test]
fn a_partial_save_checks_again_and_does_not_repeat_a_skipped_question() {
    let mut s = start(report(vec![problem(3, "a", &[1]), problem(13, "b", &[2])]));
    tap(&mut s, Key::Enter);
    letter(&mut s, 's');
    assert_eq!(saving(&mut s), Some((vec![1], true)));
    s.saved(receipt(&[1], json!({"remaining":1,"tests":null})));
    assert_eq!(s.stage, Stage::Look(Look::Again));
    assert_eq!(looking(&mut s), Some(false));
    // The skipped problem moved down by a line. A new one came to light.
    let mut next = report(vec![problem(14, "b", &[1]), problem(30, "c", &[2])]);
    next["report_id"] = json!("r-2");
    s.loaded(view(next));
    assert_eq!(s.case()["title"], "borrow of moved value: `c`");
    assert_eq!(s.position(), (1, 1));
    letter(&mut s, 's');
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("2 problems are still open"), "{screen}");
    assert_eq!(s.status(), 1);
}

#[test]
fn only_the_last_of_two_saves_can_be_taken_back() {
    let undo = |s: &Steps| s.choices().iter().any(|c| c.act == Act::Undo);
    let mut s = start(report(vec![problem(3, "a", &[1])]));
    tap(&mut s, Key::Enter);
    s.saved(receipt(&[1], json!({"remaining":1})));
    let mut next = report(vec![problem(9, "b", &[1])]);
    next["report_id"] = json!("r-2");
    s.loaded(view(next));
    tap(&mut s, Key::Enter);
    s.saved(receipt(&[1], json!({"remaining":0})));
    assert!(render(&mut s, 100, 30).contains("Saved 2 fixes."));
    assert!(s.summary().unwrap().contains("cargo borrowmap undo"));
    letter(&mut s, 'u');
    assert!(matches!(s.next.take(), Some(Task::Revert(id)) if id == "r-2"));
    s.finish(Ok(Outcome::Reverted), false);
    let screen = render(&mut s, 100, 30);
    assert!(
        screen.contains("The last save is undone. This fix stays:"),
        "{screen}"
    );
    assert!(!undo(&s));
    assert!(!s.summary().unwrap().contains("cargo borrowmap undo"));
    // A new check does not bring the way back for the first save.
    letter(&mut s, 'c');
    s.loaded(view(
        json!({"report_id":"r-3","ok":true,"audit":false,"cases":[],"other":[]}),
    ));
    assert_eq!(s.stage, Stage::Done);
    assert!(!undo(&s));
}

#[test]
fn an_idea_that_breaks_a_test_is_left_out_without_a_question() {
    let idea = |line: u64, owner: &str, n: u64, impact: &str| {
        json!({"kind":"audit","code":"Audit","category":"copy","impact":impact,"function":owner,
            "title":"Remove explicit .clone()",
            "pins":[{"file":"src/a.rs","line":line,"primary":true,"text":"  x.clone()"}],
            "fixes":[{"number":n,"check":"ok","tier":"local","edits":[{}],"kind":"RemoveCopy",
                "title":"Remove explicit .clone()","patch":"","remaining":0}]})
    };
    let mut audit = report(vec![
        idea(3, "one", 1, "direct"),
        idea(9, "two", 2, "direct"),
        idea(12, "three", 3, "indirect"),
    ]);
    audit["ok"] = json!(true);
    audit["audit"] = json!(true);
    let mut s = start(audit.clone());
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("Idea 1 of 2"), "{screen}");
    tap(&mut s, Key::Enter);
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![1, 2], true)));
    let mut result = held(2, Why::Tests, json!({"new_failures":1}));
    result.written = vec![1];
    s.saved(result);
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("Saved 1 fix."), "{screen}");
    assert!(screen.contains("a test fails with it"), "{screen}");
    assert_eq!(s.status(), 0);

    // An uncertain gain is offered at the end, never pushed.
    let mut s = start(audit);
    letter(&mut s, 's');
    letter(&mut s, 's');
    assert_eq!(s.stage, Stage::Done);
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("Nothing was changed."), "{screen}");
    assert!(!screen.contains("sure win"), "{screen}");
    letter(&mut s, 'i');
    assert_eq!((s.stage.clone(), s.position()), (Stage::Choose, (1, 1)));
    letter(&mut s, 's');
    assert!(!s.choices().iter().any(|c| c.act == Act::Small));
}

#[test]
fn the_last_page_says_what_the_search_for_cleanups_found() {
    let clean = |audit: bool, sites: u64| {
        json!({"report_id":format!("r-{audit}"),"ok":true,"audit":audit,"cases":[],"other":[],
            "audit_counts":{"sites":sites}})
    };
    let title = "Your code compiles, and there is nothing to clean up.";
    let mut s = start(clean(true, 0));
    assert!(render(&mut s, 100, 30).contains(title));

    // After a save, the search is optional. Its result still gets a line.
    let mut s = start(report(vec![problem(3, "name", &[1])]));
    tap(&mut s, Key::Enter);
    s.saved(receipt(&[1], json!({"remaining":0})));
    assert!(!render(&mut s, 100, 30).contains("clean up"));
    for (sites, text) in [
        (0, "BorrowMap found nothing to clean up."),
        (
            1,
            "BorrowMap tried 1 small cleanup on a copy. It is not a sure win.",
        ),
        (
            7,
            "BorrowMap tried 7 small cleanups on a copy. None of them is a sure win.",
        ),
    ] {
        s.searched = false;
        letter(&mut s, 'l');
        assert_eq!(looking(&mut s), Some(true));
        s.loaded(view(clean(true, sites)));
        let screen = render(&mut s, 100, 30);
        assert!(
            screen.contains("Saved 1 fix. Your code compiles."),
            "{screen}"
        );
        assert!(screen.contains(text), "{screen}");
        assert!(!s.choices().iter().any(|c| c.act == Act::Ideas));
    }

    // A search that ended early proves nothing.
    let mut s = start(clean(false, 0));
    s.finish(Err("The disk is full".into()), false);
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("The search for ideas stopped"), "{screen}");
    assert!(!screen.contains("nothing to clean up"), "{screen}");
}

#[test]
fn a_problem_without_a_fix_says_what_to_do_and_checks_again() {
    let mut s = start(report(vec![problem(7, "user", &[])]));
    let screen = render(&mut s, 100, 30);
    assert!(
        screen.contains("BorrowMap has no fix for this one"),
        "{screen}"
    );
    assert!(screen.contains("Read what you need first"), "{screen}");
    tap(&mut s, Key::Enter);
    assert_eq!(looking(&mut s), Some(false));
}

#[test]
fn the_last_page_leads_on_while_something_is_left_to_repair() {
    let mut s = start(report(vec![problem(3, "a", &[1]), problem(13, "b", &[])]));
    tap(&mut s, Key::Enter);
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![1], true)));
    s.saved(receipt(&[1], json!({"remaining":1,"tests":null})));
    assert_eq!(looking(&mut s), Some(false));
    let mut next = report(vec![problem(13, "b", &[])]);
    next["report_id"] = json!("r-2");
    s.loaded(view(next));
    assert_eq!(s.stage, Stage::Done);
    let screen = render(&mut s, 100, 30);
    for text in [
        "1 problem is still open",
        "Read what you need first",
        "once the rest is fixed",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    tap(&mut s, Key::Enter);
    assert_eq!(looking(&mut s), Some(false));

    // Repaired in an editor. The fix from before is not tested by that.
    let mut clean = report(vec![]);
    clean["report_id"] = json!("r-3");
    clean["ok"] = json!(true);
    s.loaded(view(clean));
    let screen = render(&mut s, 100, 30);
    assert!(
        screen.contains("Saved 1 fix. Your code compiles."),
        "{screen}"
    );
    assert!(
        screen.contains("Your tests have not run yet. Run cargo test"),
        "{screen}"
    );
    assert!(!screen.contains("once the rest is fixed"), "{screen}");
    assert!(s
        .summary()
        .unwrap()
        .contains("Your tests have not run yet."));
    tap(&mut s, Key::Enter);
    assert!(s.over());
}

#[test]
fn another_kind_of_error_says_that_it_can_hide_borrow_problems() {
    let mut r = report(vec![]);
    r["other"] = json!([{"code":"E0308","kind":"other","title":"mismatched types",
        "pins":[{"file":"src/a.rs","line":6,"primary":true}]}]);
    let mut s = start(r);
    let screen = render(&mut s, 100, 30);
    for text in ["Mismatched types", "may not look for borrow problems"] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    assert_eq!(s.status(), 3);
    tap(&mut s, Key::Enter);
    assert_eq!(looking(&mut s), Some(false));
}

#[test]
fn leaving_with_unsaved_answers_asks_once() {
    let mut s = start(report(vec![problem(3, "a", &[1]), problem(13, "b", &[2])]));
    tap(&mut s, Key::Enter);
    letter(&mut s, 'q');
    assert_eq!(s.stage, Stage::Leave);
    tap(&mut s, Key::Esc);
    assert_eq!((s.stage.clone(), s.position()), (Stage::Choose, (2, 2)));
    letter(&mut s, 'q');
    letter(&mut s, 's');
    assert_eq!(saving(&mut s), Some((vec![1], true)));

    let mut s = start(report(vec![problem(3, "a", &[1]), problem(13, "b", &[2])]));
    tap(&mut s, Key::Enter);
    letter(&mut s, 'q');
    letter(&mut s, 'q');
    assert!(s.over());
    assert_eq!(s.status(), 1);
    assert_eq!(s.summary().unwrap(), "2 problems are still open.");
}

#[test]
fn a_stopped_save_keeps_the_card_and_says_that_nothing_was_written() {
    let mut s = start(report(vec![problem(7, "user", &[1])]));
    tap(&mut s, Key::Enter);
    s.next = None;
    s.finish(Err("Stopped".into()), true);
    assert_eq!(s.stage, Stage::Choose);
    assert!(render(&mut s, 100, 30).contains("Stopped. Nothing was saved."));
}

#[test]
fn files_that_changed_are_checked_again_without_a_question() {
    let mut s = start(report(vec![problem(7, "user", &[1])]));
    tap(&mut s, Key::Enter);
    s.next = None;
    s.finish(Ok(Outcome::Invalidated("Source changed".into())), false);
    assert_eq!(s.stage, Stage::Look(Look::Check));
    assert_eq!(looking(&mut s), Some(false));
    assert!(render(&mut s, 100, 30).contains("Your files changed, so nothing was saved."));
    // On code that compiles, the search for ideas belongs to the same check.
    s.loaded(view(
        json!({"report_id":"r-2","ok":true,"audit":false,"cases":[],"other":[]}),
    ));
    assert_eq!(looking(&mut s), Some(true));
    assert!(render(&mut s, 100, 30).contains("This is a new check."));
    s.loaded(view(report(vec![problem(9, "user", &[1])])));
    assert!(render(&mut s, 100, 30).contains("This is a new check."));
    // Twice in a row means that something else is wrong. Do not go around.
    tap(&mut s, Key::Enter);
    s.next = None;
    s.finish(Ok(Outcome::Invalidated("Source changed".into())), false);
    let screen = render(&mut s, 100, 30);
    assert!(screen.contains("Source changed"), "{screen}");
    tap(&mut s, Key::Enter);
    assert_eq!(looking(&mut s), Some(false));
}

#[test]
fn extras_stay_behind_one_key_and_esc_always_goes_back() {
    let mut s = start(report(vec![problem(7, "user", &[1])]));
    letter(&mut s, '?');
    assert_eq!(s.sheet, Some(Sheet::More));
    letter(&mut s, 't');
    assert!(!s.tests);
    letter(&mut s, 'c');
    assert!(render(&mut s, 100, 30).contains("error[E0382]: moved"));
    tap(&mut s, Key::Esc);
    assert_eq!(s.sheet, Some(Sheet::More));
    tap(&mut s, Key::Esc);
    assert_eq!((s.sheet, s.stage.clone()), (None, Stage::Choose));
    assert!(render(&mut s, 100, 30).contains("Your tests will not run."));
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![1], false)));

    let mut s = start(report(vec![problem(7, "user", &[1])]));
    letter(&mut s, '?');
    letter(&mut s, 'i');
    assert!(s.over() && s.inspect);
    assert_eq!(s.handover().as_deref(), Some("r-1"));
}

#[test]
fn a_second_enter_or_click_does_not_answer_the_next_card() {
    let mut s = start(report(vec![problem(3, "a", &[1]), problem(13, "b", &[2])]));
    tap(&mut s, Key::Enter);
    s.input(KeyEvent::new(Key::Enter, Mods::NONE));
    assert_eq!(s.position(), (2, 2));
    s.shown = None;
    let screen = render(&mut s, 100, 30);
    let row = screen
        .lines()
        .position(|l| l.contains("Fix it and save"))
        .unwrap() as u16;
    let click = |s: &mut Steps, kind| {
        s.mouse(event::MouseEvent {
            kind,
            column: 10,
            row,
            modifiers: Mods::NONE,
        })
    };
    let left = event::MouseButton::Left;
    s.shown = Some(Instant::now());
    click(&mut s, event::MouseEventKind::Down(left));
    click(&mut s, event::MouseEventKind::Up(left));
    assert!(s.next.is_none());
    s.shown = None;
    click(&mut s, event::MouseEventKind::Down(left));
    click(&mut s, event::MouseEventKind::Up(left));
    assert_eq!(saving(&mut s), Some((vec![1, 2], true)));
}

#[test]
fn the_fix_and_its_trade_off_stay_visible_in_a_small_window() {
    let mut case = problem(7, "user", &[1, 2]);
    case["fixes"][0]["kind"] = json!("Drop");
    let long: String = (0..30).map(|n| format!("+    line{n}();\n")).collect();
    case["fixes"][0]["patch"] = json!(format!("--- a/a.rs\n+++ b/a.rs\n@@ -7 +7,30 @@\n{long}"));
    let mut s = start(report(vec![case]));
    // The terminal panel of an editor is wide and has few rows.
    for (width, height) in [(120, 13), (100, 30), (80, 24), (80, 12), (60, 18), (44, 14)] {
        s.scroll = 0;
        let screen = render(&mut s, width, height);
        for text in [
            "is gone after line 7",
            "Fix 1 of 2",
            "line0();",
            "It now ends sooner",
            "more lines",
            "Enter  Fix it and save",
            "Quit",
        ] {
            assert!(screen.contains(text), "{width}x{height} {text}\n{screen}");
        }
        tap(&mut s, Key::PageDown);
        assert!(s.scroll > 0);
        for _ in 0..60 {
            tap(&mut s, Key::Down);
        }
        let screen = render(&mut s, width, height);
        assert!(
            screen.contains("needed again here"),
            "{width}x{height}\n{screen}"
        );
    }
    // Nobody can accept what the window has no room to show.
    assert!(render(&mut s, 44, 10).contains("Make this window"));
    tap(&mut s, Key::Enter);
    assert!(s.next.is_none() && s.stage == Stage::Choose);
    render(&mut s, 80, 24);
    tap(&mut s, Key::Enter);
    assert_eq!(saving(&mut s), Some((vec![1], true)));
}

#[test]
fn wide_whitespace_at_the_start_of_a_line_is_not_cut_in_half() {
    let mut wide = problem(7, "user", &[1]);
    wide["pins"][0]["text"] = json!("\u{3000}take(user);");
    wide["pins"][1]["text"] = json!(" show(&user);");
    let screen = render(&mut start(report(vec![wide])), 100, 30);
    assert!(screen.contains("take(user);"), "{screen}");
}

#[test]
fn every_screen_offers_keys_that_differ_and_that_do_something() {
    let mut s = start(report(vec![
        problem(3, "a", &[1, 2]),
        problem(13, "b", &[3]),
    ]));
    let failing = Stage::Failing {
        names: vec!["t".into()],
        unsure: true,
        again: false,
    };
    let stuck = Stage::Stuck {
        title: "No".into(),
        lines: vec!["reason".into()],
    };
    let stages = [
        Stage::Look(Look::Check),
        Stage::Look(Look::Ideas),
        Stage::Look(Look::Again),
        Stage::Choose,
        Stage::Save,
        failing,
        Stage::Untested("No target".into()),
        Stage::Leave,
        Stage::Undo,
        Stage::Done,
        stuck,
    ];
    for stage in stages {
        s.stage = stage.clone();
        for sheet in [None, Some(Sheet::More), Some(Sheet::Words)] {
            s.sheet = sheet;
            let choices = s.choices();
            for (i, a) in choices.iter().enumerate() {
                assert!(
                    !choices[..i].iter().any(|b| b.key == a.key),
                    "{stage:?} {}",
                    a.name
                );
            }
            assert!(stage == Stage::Undo || !choices.is_empty(), "{stage:?}");
            let screen = render(&mut s, 100, 30);
            for c in &choices {
                assert!(screen.contains(&c.name), "{stage:?} {}\n{screen}", c.name);
            }
        }
    }
}
