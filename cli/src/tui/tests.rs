use super::*;
use ratatui::backend::TestBackend;
use serde_json::json;

fn fixture(count: usize) -> Value {
    let mut cases = Vec::with_capacity(count);
    for i in 0..count {
        let package = if i % 2 == 0 { "storage" } else { "server" };
        let path = format!("{package}/src/entry{i}.rs");
        let number = 2 * i + 1;
        let mut choices = json!([
            {"number":number,"patch_id":format!("first{i}"),"check":"ok","title":"Borrow the input",
             "patch":format!("--- a/{path}\n+++ b/{path}\n@@ -8 +8 @@\n-   run(name)\n+   run(&name)"),
             "tier":"local","cost":"signature change","edits":[{"file":path}]},
            {"number":number+1,"patch_id":format!("second{i}"),"check":"ok",
             "title":"Move later","tier":"review","cost":"order of effects changes",
             "patch":"@@ -5 +5 @@\n- a();\n+ b();","edits":[{"file":path}]},
            {"review_id":format!("r{}",i+1),"patch_id":format!("third{i}"),"check":"ok",
             "title":"Consider shared access","tier":"local","edits":[{"file":path}],
             "advisory":"Keep this signature under manual review."}
        ]);
        for f in choices.as_array_mut().unwrap() {
            actions::annotate(f, false);
        }
        cases.push(json!({
            "package":package, "kind":"move", "code":"E0382", "id":format!("case{i}"),
            "title":"borrow of moved value 🦀", "cause":"This value has moved.",
            "pins":[{"file":path,"line":8,"col":12,"primary":true,"text":"    run(name);"}],
            "fixes":choices
        }));
    }
    json!({"report_id":"abc123","cases":cases,"other":[],"selection":{"selected":["storage","server"]}})
}

fn prepared(report: Value) -> Prepared {
    let index = Index::new(&report);
    Prepared {
        index,
        view: Snapshot {
            report,
            root: "demo".into(),
            warning: None,
        },
        views: views::Views::default(),
    }
}

fn make(report: Value) -> App {
    let mut app = App::idle(Path::new("demo"), Options::default());
    app.load(prepared(report));
    app
}

/// The app as a newcomer gets it: tests on, and a report that ran them.
fn tested(mut report: Value) -> App {
    report["invocation"]["tests"] = json!(true);
    for case in report["cases"].as_array_mut().unwrap() {
        for fix in case["fixes"].as_array_mut().unwrap() {
            actions::annotate(fix, true);
        }
    }
    let mut opt = Options::default();
    opt.review_defaults();
    let mut app = App::idle(Path::new("demo"), opt);
    app.load(prepared(report));
    app
}

/// What one run of the tests left on a fix, and the verdict that follows.
fn verdict(fix: &mut Value, mut tests: Value) {
    for (key, value) in [("new_failures", json!(0)), ("incomplete", json!(false))] {
        if tests[key].is_null() {
            tests[key] = value;
        }
    }
    fix["tests"] = tests;
    actions::annotate(fix, true);
}

/// A crate like serde_json: no unit tests, many integration and doc tests.
fn no_unit_tests() -> Value {
    json!({
        "unit":{"passed":0,"failed":0,"ignored":0},
        "integration":{"passed":147,"failed":0,"ignored":1},
        "doc":{"passed":97,"failed":0,"ignored":0}
    })
}

/// A check or an audit that is still running, without Cargo behind it.
fn running(opt: Options) -> App {
    let mut app = App::idle(Path::new("demo"), opt.clone());
    app.worker = Some(Worker::idle(Task::Analyze(Box::new(opt))));
    app
}

fn tap(app: &mut App, key: Key) {
    app.input(KeyEvent::new(key, Mods::NONE));
}
fn render(app: &mut App, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| draw::draw(frame, app)).unwrap();
    term.backend()
        .buffer()
        .content
        .chunks(width as usize)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn arrow_keys_choose_a_fix_and_back_preserves_selection() {
    let mut app = make(fixture(1));
    assert_eq!(app.cursor.pane, Pane::Fixes);
    // The first screen shows the error, and Enter leads to the fix.
    assert!(render(&mut app, 100, 30).contains("Enter see the fix   ↑↓ other fixes"));
    tap(&mut app, Key::Down);
    assert_eq!(handle(app.selected()), "2");
    for (w, h) in [(140, 40), (80, 24), (60, 18), (44, 11)] {
        let screen = render(&mut app, w, h);
        assert!(screen.contains("Inspector · Patch"), "{screen}");
        assert!(screen.contains("Read first"));
        assert_eq!(app.cursor.fix, 1);
    }
    // With the patch in view, Enter is the way forward to its preview. The
    // footer says so wherever the patch is read.
    assert!(render(&mut app, 100, 30).contains("Enter apply this fix   ↑↓ other fixes"));
    app.shortcut('p');
    assert_eq!(app.cursor.pane, Pane::Patch);
    assert!(render(&mut app, 100, 30).contains("Enter apply this fix   ↑↓ scroll"));
    tap(&mut app, Key::Char('e'));
    let about = render(&mut app, 80, 24);
    for text in ["About this fix", "Is it safe?", "What to do", "Esc back"] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    tap(&mut app, Key::Esc);
    assert_eq!(app.cursor.pane, Pane::Patch);
    tap(&mut app, Key::Esc);
    assert_eq!(app.cursor.pane, Pane::Fixes);
    assert_eq!(handle(app.selected()), "2");
    app.shortcut('d');
    assert!(render(&mut app, 100, 25).contains("Compare · read only"));
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none());
    tap(&mut app, Key::Esc);
    assert_eq!(handle(app.selected()), "2");
    tap(&mut app, Key::Down);
    app.shortcut('a');
    assert!(app.worker.is_none());
    assert!(app.marks.is_empty());
    // A fix that BorrowMap does not write has no preview to go to. The
    // key says so, and Enter says what to do instead.
    assert_eq!(handle(app.selected()), "r1");
    assert!(render(&mut app, 100, 30).contains("This one is done by hand · e why"));
    tap(&mut app, Key::Enter);
    assert!(matches!(app.dialog, Some(Dialog::Why { more: false })));
    assert!(app.worker.is_none());
}

#[test]
fn invalid_filter_keeps_the_last_valid_result_and_escape_restores_the_start() {
    let mut app = make(fixture(4));
    app.choose_row(3);
    app.shortcut(' ');
    assert_eq!(app.marks.len(), 1);
    app.shortcut('/');
    app.paste("package:storage");
    assert_eq!(app.hits.len(), 2);
    assert_eq!(app.current()["package"], "storage");
    app.paste(" testz:passed");
    assert!(!app.invalid.is_empty());
    assert_eq!(app.hits.len(), 2);
    tap(&mut app, Key::Esc);
    assert_eq!(app.cursor.row, 3);
    assert_eq!(app.hits.len(), 4);
    assert_eq!(app.marks[0].number, 7);
    app.search("id:4").unwrap();
    assert_eq!(app.current()["id"], "case1");
    assert_eq!(handle(app.selected()), "4");
    app.search("").unwrap();
    assert_eq!(app.cursor.row, 1);
    assert_eq!(handle(app.selected()), "4");
    app.load(prepared(fixture(4)));
    assert!(app.marks.is_empty());
    assert_eq!(handle(app.selected()), "4");
}

#[test]
fn confirmation_is_inert_on_paste_resize_or_wrong_id() {
    let mut app = make(fixture(1));
    app.open(Dialog::Confirm(Preview {
        title: "Apply 2".into(),
        lines: vec!["Risk".into()],
        required: "2".into(),
        commit: Task::Apply {
            id: "fake".into(),
            targets: vec![],
            hidden: 0,
            confirm: None,
        },
    }));
    app.paste("2\ny");
    assert!(app.field.is_empty());
    tap(&mut app, Key::Char('1'));
    tap(&mut app, Key::Enter);
    assert!(!app.invalid.is_empty());
    tap(&mut app, Key::Backspace);
    tap(&mut app, Key::Char('2'));
    assert!(render(&mut app, 32, 9).contains("Enlarge"));
    tap(&mut app, Key::Enter);
    assert!(app.worker.is_none());
    assert!(app.dialog.is_some());
    tap(&mut app, Key::Esc);
    assert!(app.dialog.is_none());
    render(&mut app, 80, 24);
    app.shortcut('t');
    app.paste("t");
    app.paste("oy");
    assert!(matches!(
        app.dialog,
        Some(Dialog::Tests { options: false, .. })
    ));
    assert!(!app.tests_on && app.worker.is_none());
}

#[test]
fn no_alternatives_clean_runs_and_control_characters_render_safely() {
    let mut r = fixture(1);
    r["cases"][0]["fixes"] = json!([]);
    r["cases"][0]["title"] = json!("\u{1b}]52;c;payload\u{7}\r\nwide 寿命");
    let mut app = make(r);
    for c in [
        'f', 's', 'p', 'd', 'e', '?', 'i', 'g', 'v', 'V', 'S', 'h', 'y', 'G',
    ] {
        app.shortcut(c);
        for (w, h) in [(1, 1), (44, 11), (78, 21), (100, 28), (150, 36)] {
            let frame = render(&mut app, w, h);
            assert!(!frame.contains(['\u{1b}', '\u{7}', '\r']));
        }
        app.close();
    }
    app.load(prepared(fixture(0)));
    let screen = render(&mut app, 80, 24);
    assert!(screen.contains("Compiler check incomplete"), "{screen}");
    assert!(!screen.contains("Audit working code"));
    assert!(app.reason().is_some());
}

#[test]
fn a_clean_check_says_so_and_offers_the_audit_first() {
    let mut r = fixture(0);
    r["ok"] = json!(true);
    r["selection"]["inactive_features"] = json!(["alloc", "b", "c", "d", "e", "f"]);
    r["selection"]["hints"] = json!(["cargo borrowmap -F alloc"]);
    let mut app = make(r);
    for (w, h) in [(132, 34), (80, 24), (60, 18), (44, 11)] {
        let screen = render(&mut app, w, h);
        assert!(screen.contains("No borrow or ownership errors"), "{screen}");
        assert!(screen.contains("Audit working code"), "{screen}");
    }
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("● Check  ○ Audit"), "{screen}");
    assert!(screen.contains("alloc and 5 more"), "{screen}");
    // The card names the gap. The command that closes it is one key away.
    assert!(screen.contains("i shows how to include them"), "{screen}");
    assert!(!screen.contains("cargo borrowmap -F alloc"));
    // Every action keeps its key, and the list moves with the arrows.
    let keys: Vec<char> = app.actions().iter().map(|a| a.key).collect();
    assert_eq!(keys, ['x', 'r', 'W', 'i']);
    tap(&mut app, Key::Down);
    tap(&mut app, Key::Down);
    tap(&mut app, Key::Up);
    assert_eq!(app.menu, 1);
    // Choosing a row is the yes. Nothing on this screen is lost to a new run.
    assert!(!app.asks('x', true) && !app.asks('x', false) && !app.asks('r', false));
    tap(&mut app, Key::Char('i'));
    assert!(matches!(app.dialog, Some(Dialog::Info { .. })));
    let details = render(&mut app, 100, 30);
    assert!(details.contains("alloc, b, c, d, e, f"), "{details}");
    assert!(details.contains("cargo borrowmap -F alloc"), "{details}");
}

#[test]
fn the_app_tests_by_default_and_a_script_never_does() {
    // What a script, a pipe or --plain gets is unchanged: no tests unasked.
    let plain = Options::default();
    assert!(!plain.tests && !plain.lazy_tests);
    assert!(!plain.plain_command().contains("--verify-tests"));
    let mut review = plain.clone();
    review.review_defaults();
    assert!(review.tests && review.lazy_tests && !review.no_tests);
    assert!(review.plain_command().contains("--verify-tests"));
    // --no-tests is the opt-out. A comparison of builds repeats the tests for
    // every build, so it stays explicit too.
    let opt_out: [fn(&mut Options); 2] = [|o| o.no_tests = true, |o| o.matrix = true];
    for change in opt_out {
        let mut review = Options::default();
        change(&mut review);
        review.review_defaults();
        assert!(!review.tests && review.lazy_tests);
    }
    // The choice made in the app is the one that the next run gets.
    let mut review = Options::default();
    review.review_defaults();
    let mut app = App::idle(Path::new("demo"), review);
    assert!(app.tests_on && app.next_run().tests);
    app.tests_on = false;
    let next = app.next_run();
    assert!(!next.tests && next.no_tests && next.lazy_tests);
}

#[test]
fn a_new_run_asks_only_when_it_would_lose_something() {
    // Findings on screen: r checks again at once, a stray x asks first.
    let mut app = make(fixture(2));
    assert!(!app.asks('r', false) && app.asks('x', false));
    app.shortcut('x');
    let Some(Dialog::Consent(next)) = &app.dialog else {
        panic!("expected the audit prompt")
    };
    assert!(next.audit && !next.tests);
    assert!(app.worker.is_none());
    let screen = render(&mut app, 100, 30);
    for text in [
        "Switch to Audit?",
        "Audit looks at code that already compiles.",
        "! The result on screen is replaced.",
        "Off · t on the main screen turns them on",
        "as cargo check does. Only use it on code you trust.",
        "y start audit",
        "Esc cancel",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    tap(&mut app, Key::Esc);
    // Marks are work in progress, so every new run asks.
    app.shortcut(' ');
    assert!(app.asks('r', false) && app.asks('x', true));
    app.shortcut('r');
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("Check again?"), "{screen}");
    assert!(screen.contains("! Your marks are cleared"), "{screen}");
    assert!(app.worker.is_none());
    // With tests on, the question says that they run.
    let mut app = tested(fixture(2));
    app.shortcut('x');
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("On · your tests run on every change that compiles")
            && screen.contains("runs its tests, as cargo test does"),
        "{screen}"
    );
    let Some(Dialog::Consent(next)) = &app.dialog else {
        panic!("expected the audit prompt")
    };
    assert!(next.audit && next.tests && !next.no_tests && next.lazy_tests);
}

#[test]
fn a_filter_that_hides_everything_offers_the_way_back() {
    let mut app = make(fixture(2));
    app.search("package:missing").unwrap();
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("No matching findings"), "{screen}");
    assert!(screen.contains("Clear the filter"));
    tap(&mut app, Key::Enter);
    assert!(app.query.is_empty());
    assert_eq!(app.hits.len(), 2);
}

/// One space between words, so that a test reads a row and not its padding.
fn squeeze(screen: &str) -> String {
    screen
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_tests_dialog_says_what_ran_and_holds_the_one_switch() {
    let mut r = fixture(1);
    let summary = "244 passed · 0 failed · 1 ignored";
    verdict(
        &mut r["cases"][0]["fixes"][0],
        json!({"passed":244,"before":summary,"after":summary,"by_kind":no_unit_tests()}),
    );
    let mut app = tested(r);
    // The answer is on the fix and in the header before any key is pressed.
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("#1  Can apply · ✓ compiles · ✓ 244 tests pass"),
        "{screen}"
    );
    assert!(screen.contains("tests on   t tests"), "{screen}");
    // Either case of the key opens the one place for tests.
    app.shortcut('T');
    let screen = squeeze(&render(&mut app, 100, 30));
    for text in [
        "Tests are on.",
        "✓ 244 tests pass with this fix, the same as before it.",
        "Unit tests none",
        "Integration tests 147 passed · 1 ignored",
        "Doc tests 97 passed",
        "t turn tests off",
        "Enter every test",
        "o options",
        "Esc back",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    // The words that left people guessing are gone, and so are the settings.
    for text in [
        "0 passed",
        "0 failed",
        "behavioral coverage",
        "No tests ran",
        "Evidence",
        "unit tests only",
        "Time limit",
    ] {
        assert!(!screen.contains(text), "{text}\n{screen}");
    }
    let small = render(&mut app, 44, 11);
    assert!(
        small.contains("t turn tests off") && small.contains("Esc back"),
        "{small}"
    );
    // Turning tests off needs no Cargo. The tested result stays on screen.
    tap(&mut app, Key::Char('t'));
    assert!(!app.tests_on && app.dialog.is_none() && app.worker.is_none());
    let next = app.next_run();
    assert!(!next.tests && next.no_tests);
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("tests off   t tests"), "{screen}");
    assert!(screen.contains("Tests off from the next check"), "{screen}");
    assert!(screen.contains("✓ 244 tests pass"), "{screen}");
    // Turning them back on is the moment to say what a test can do.
    app.shortcut('t');
    let screen = squeeze(&render(&mut app, 100, 30));
    for text in [
        "Tests are off from the next check.",
        "The result on screen was still tested.",
        "t turns them on. Tests are your project's own code.",
        "t turn tests on",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
}

#[test]
fn every_test_verdict_reads_as_a_plain_sentence() {
    let ran = "3 passed · 0 failed";
    let broke = "No test results · skipped storage";
    for (tests, chip, sentence) in [
        (
            json!({"passed":3,"before":ran,"after":ran}),
            "✓ 3 tests pass",
            "3 tests pass with this fix, the same as before it.",
        ),
        (
            json!({"passed":1,"before":"0 passed","after":"1 passed"}),
            "✓ 1 test passes",
            "1 test passes with this fix.",
        ),
        // Broken code has no tests to run first. That is not a weaker result.
        (
            json!({"passed":3,"before":broke,"after":ran,"before_skipped":["storage"],
                "edited_tested_after_only":["storage"]}),
            "✓ 3 tests pass",
            "3 tests pass with this fix. The tests could not run before it",
        ),
        (
            json!({"passed":2,"before":ran,"after":"2 passed · 1 failed","new_failures":1,
                "uncompared_failures":0,"after_failures":["storage::total"],
                "new_failure_details":[{"name":"storage::total"}]}),
            "✗ 1 test fails",
            "1 test fails with this fix, and passed before it.",
        ),
        (
            json!({"passed":0,"before":broke,"after":"0 passed · 1 failed",
                "before_skipped":["storage"],"new_failures":1,"uncompared_failures":1,
                "after_failures":["storage::total"],
                "new_failure_details":[{"name":"storage::total","baseline_passed":false}]}),
            "✗ 1 test fails",
            "1 test fails with this fix. The tests could not run before it",
        ),
        (
            json!({"passed":0,"before":"No tests ran","after":"No tests ran"}),
            "no tests found",
            "No tests found, so only the compiler checked this fix.",
        ),
        (
            json!({"passed":3,"before":ran,"after":ran,"timed_out":true}),
            "tests ran out of time",
            "The tests ran out of time (300s for each command).",
        ),
        (
            json!({"passed":3,"before":ran,"after":ran,"incomplete":true}),
            "tests did not finish",
            "The tests did not finish, so there is no result to compare.",
        ),
    ] {
        let mut r = fixture(1);
        verdict(&mut r["cases"][0]["fixes"][0], tests);
        let mut app = tested(r);
        let screen = render(&mut app, 120, 30);
        assert!(screen.contains(chip), "{chip}\n{screen}");
        app.shortcut('e');
        let about = squeeze(&render(&mut app, 120, 40));
        assert!(about.contains(sentence), "{sentence}\n{about}");
        assert!(
            !about.contains("baseline") && !about.contains("coverage"),
            "{about}"
        );
    }
    // The one case that puzzled people: a narrow choice that matches nothing.
    let mut r = fixture(1);
    r["invocation"]["unit_only"] = json!(true);
    verdict(
        &mut r["cases"][0]["fixes"][0],
        json!({"passed":0,"before":"No tests ran","after":"No tests ran","by_kind":{}}),
    );
    let mut app = tested(r);
    let screen = render(&mut app, 120, 30);
    assert!(
        screen.contains("#1  Can apply · ✓ compiles · no tests ran"),
        "{screen}"
    );
    assert!(screen.contains("unit tests only   t tests"), "{screen}");
    app.shortcut('t');
    let sheet = squeeze(&render(&mut app, 120, 40));
    for text in [
        "! No tests ran. Only unit tests were chosen and this code has none.",
        "Unit tests none",
        "Integration tests not run · only unit tests were chosen",
        "Doc tests not run · only unit tests were chosen",
        "Fewer tests than usual were chosen. o shows the options.",
    ] {
        assert!(sheet.contains(text), "{text}\n{sheet}");
    }
    // Inside the dialog its options are one key away, not two.
    assert!(
        !sheet.contains("Press t") && !sheet.contains("Examples"),
        "{sheet}"
    );
    tap(&mut app, Key::Esc);
    app.shortcut('e');
    let about = squeeze(&render(&mut app, 120, 40));
    assert!(
        about.contains("then o, to choose which tests run."),
        "{about}"
    );
    // Tests off is a state, not a warning.
    let mut app = make(fixture(1));
    let screen = render(&mut app, 120, 30);
    assert!(
        screen.contains("#1  Can apply · ✓ compiles · tests off"),
        "{screen}"
    );
    app.shortcut('e');
    assert!(squeeze(&render(&mut app, 120, 40))
        .contains("Tests Not tested. Tests were off when this was checked."));
    // Two errors: no test can run on one fix while the other error stops
    // the build. The fix stays as applicable as it is without tests, and
    // says when the tests will run.
    let mut r = fixture(2);
    for case in r["cases"].as_array_mut().unwrap() {
        case["fixes"][0]["remaining"] = json!(1);
        case["fixes"][0]["proof"] = json!("resolved · 1 other error");
    }
    let mut app = tested(r);
    assert!(detail::waits(app.selected()));
    let screen = render(&mut app, 120, 30);
    assert!(
        screen.contains("#1  Can apply · ✓ fixes this error · not tested yet"),
        "{screen}"
    );
    app.shortcut('e');
    let about = squeeze(&render(&mut app, 120, 40));
    for text in [
        "✓ Compiler This error is gone with this change. 1 other error is left.",
        "Not tested yet. 1 other error still stops the build",
        "They run on the fix that clears the last error.",
        "Press a to apply this fix.",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    tap(&mut app, Key::Char('t'));
    let sheet = squeeze(&render(&mut app, 120, 40));
    assert!(
        sheet.contains("When a fix makes your project build, BorrowMap runs your tests on it")
            && sheet.contains("Not tested yet. 1 other error still stops the build"),
        "{sheet}"
    );
}

#[test]
fn test_options_stay_behind_one_key_and_name_their_own_keys() {
    let mut app = tested(fixture(1));
    app.shortcut('t');
    tap(&mut app, Key::Char('o'));
    let screen = render(&mut app, 100, 30);
    for text in [
        "Which tests run",
        "Most projects never need these.",
        "Tab · Packages",
        "● selected   ○ affected   ○ workspace",
        "Test the packages that this check covers.",
        "i · Kinds",
        "● all tests   ○ unit tests only",
        "Time limit",
        "They can change files and reach the network.",
        "y start with these",
        "Tab packages",
        "i unit only",
        "o back",
        "Esc close",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    app.offset = 200;
    tap(&mut app, Key::Tab);
    assert_eq!(app.offset, 0);
    tap(&mut app, Key::Tab);
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("○ selected   ○ affected   ● workspace")
            && screen.contains("Test every package in the workspace."),
        "{screen}"
    );
    tap(&mut app, Key::Char('i'));
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("○ all tests   ● unit tests only")
            && screen.contains("A project without unit tests then runs no tests."),
        "{screen}"
    );
    // The smallest supported terminal still shows how to start and to leave.
    let small = render(&mut app, 44, 11);
    assert!(
        small.contains("y start with these") && small.contains("Esc close"),
        "{small}"
    );
    // Nothing starts before y, and pasted text is never a key.
    app.paste("y");
    assert!(app.worker.is_none());
    let Some(Dialog::Tests { opt, options: true }) = &app.dialog else {
        panic!("expected the test options")
    };
    assert!(opt.tests && opt.unit_only && opt.test_scope == args::TestScope::Workspace);
    tap(&mut app, Key::Char('o'));
    assert!(matches!(
        app.dialog,
        Some(Dialog::Tests { options: false, .. })
    ));
    // Leaving without y changes nothing for the next run.
    tap(&mut app, Key::Esc);
    let next = app.next_run();
    assert!(next.tests && !next.unit_only && next.test_scope == args::TestScope::Selected);
}

#[test]
fn saved_inputs_are_never_silently_executed() {
    let mut app = make(fixture(1));
    app.saved = true;
    app.opt.flags = vec!["--config".into(), "untrusted".into()];
    app.shortcut('r');
    let Some(Dialog::Consent(next)) = &app.dialog else {
        panic!("expected scope prompt")
    };
    assert!(next.flags.is_empty() && !next.tests);
    assert!(app.worker.is_none());
    // Tests are on by default, and a saved report still starts nothing on
    // its own: not for r, not for x and not for the tests switch.
    let mut r = fixture(1);
    r["invocation"]["tests"] = json!(false);
    let mut app = tested(r);
    app.saved = true;
    for key in ['r', 'x'] {
        app.shortcut(key);
        let Some(Dialog::Consent(next)) = &app.dialog else {
            panic!("expected a question before {key}")
        };
        assert!(next.tests && app.worker.is_none());
        let screen = render(&mut app, 100, 30);
        assert!(
            screen.contains("Nothing saved in the report is executed.")
                && screen.contains("runs its tests, as cargo test does"),
            "{screen}"
        );
        tap(&mut app, Key::Esc);
    }
    app.tests_on = false;
    app.shortcut('t');
    tap(&mut app, Key::Char('t'));
    assert!(app.tests_on && app.worker.is_none());
    assert!(matches!(app.dialog, Some(Dialog::Consent(_))));
}

#[test]
fn sort_uses_every_matching_choice_and_preserves_selection() {
    let mut r = fixture(3);
    for i in 0..3 {
        r["cases"][i]["fixes"][0]["tests_verdict"] = json!("passed");
    }
    r["cases"][2]["fixes"][1]["tests_verdict"] = json!("new-failure");
    r["cases"][0]["fixes"][1]["permission"] = json!("can-apply");
    let mut app = make(r);
    app.choose_row(1);
    app.choose_fix(1);
    app.sort = Sort::Evidence;
    app.search("").unwrap();
    assert_eq!(app.hits[0].index, 2);
    assert_eq!(app.current()["id"], "case1");
    assert_eq!(handle(app.selected()), "4");
    app.search("eligibility:can-apply").unwrap();
    assert_eq!(app.hits[0].index, 0);
    assert_eq!(handle(app.selected()), "3");
    app.sort = Sort::Risk;
    app.search("").unwrap();
    assert_eq!(app.hits[0].index, 1);
    assert_eq!(app.current()["id"], "case1");
}

#[test]
fn typing_commands_in_any_text_field_never_executes_them() {
    for prompt in [
        Prompt::Query,
        Prompt::Commands,
        Prompt::Jump,
        Prompt::Views,
        Prompt::Save,
        Prompt::Rename("local".into()),
        Prompt::Scope,
        Prompt::Fields,
        Prompt::Values("package".into()),
        Prompt::Export,
        Prompt::Copy,
        Prompt::Explore(explore::List {
            title: "Targets".into(),
            pages: vec![],
            tests: false,
        }),
    ] {
        let mut app = make(fixture(3));
        app.prompt(prompt);
        let keys: String = (' '..='~').collect();
        for c in keys.chars() {
            tap(&mut app, Key::Char(c));
        }
        assert!(matches!(app.dialog, Some(Dialog::Input(_))));
        assert_eq!(app.field, keys);
        assert!(app.reader.is_none());
        assert!(!app.quit && app.worker.is_none() && app.watch.is_none() && app.marks.is_empty());
    }
}

// Only run under the isolated PTY in tests/tui.py. The shipped binary has
// no environment or command-line switch capable of triggering this panic.
#[cfg(unix)]
#[test]
#[ignore = "requires the child terminal in tests/tui.py --panic-probe"]
fn panic_in_terminal_restores_screen() {
    let failure = with_terminal(true, |terminal| {
        terminal.draw(|_| {}).unwrap();
        panic!("panic while rendering");
    })
    .unwrap_err();
    assert!(failure.contains("stopped unexpectedly"));
    assert!(!tty::is_raw_mode_enabled().unwrap());
    println!("panic recovered");
}

/// Reproduce with cargo test --release --bin cargo-borrowmap review_latency -- --ignored --nocapture
/// The measurements include Ratatui layout and buffer diffing, excluding a
/// real terminal emulator, subprocesses, disk and transport latency.
#[test]
#[ignore = "manual latency and memory benchmark"]
fn review_latency() {
    fn timed(op: impl FnOnce()) -> u128 {
        let t = Instant::now();
        op();
        t.elapsed().as_micros()
    }
    fn percentile(mut samples: Vec<u128>) -> u128 {
        samples.sort_unstable();
        samples[(samples.len() * 95).div_ceil(100) - 1]
    }
    for n in [5_000, 10_000] {
        let mut fixture = fixture(n);
        let packages = (0..40).map(|i| format!("crate_{i:02}")).collect::<Vec<_>>();
        fixture["selection"]["selected"] = json!(packages);
        let targets = (0..1200)
            .map(|i| {
                json!({
                    "package":packages[i%40], "target":format!("target_{i}"),
                    "kind":(["integration","unit","doc"][i%3]), "file":format!("tests/group{i}.rs"),
                    "passed":7,"failed":0,"ignored":0
                })
            })
            .collect::<Vec<_>>();
        fixture["tests"] = json!({"targets":targets,"passed":8400,"failed":0,"ignored":0});
        for (i, case) in fixture["cases"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            case["package"] = json!(packages[i % 40]);
            case["rendered"] = json!(format!(
                "error[E0382] borrowed after move in entry {i}\n{}",
                "    let key = name.into();\n".repeat(90)
            ));
        }
        let bytes = serde_json::to_vec(&fixture).unwrap();
        assert!(bytes.len() < 64 * 1024 * 1024);
        drop(fixture);
        let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();
        let start = Instant::now();
        let mut app = App::idle(Path::new("demo"), Options::default());
        term.draw(|f| draw::draw(f, &mut app)).unwrap();
        let waiting = start.elapsed().as_micros();
        let start = Instant::now();
        let report = serde_json::from_slice(&bytes).unwrap();
        let parse = start.elapsed().as_micros();
        let index = timed(|| app.load(prepared(report)));
        let first = timed(|| {
            term.draw(|f| draw::draw(f, &mut app)).unwrap();
        });
        let mut moves = vec![];
        let mut filters = vec![];
        let mut compare = vec![];
        for _ in 0..1000 {
            moves.push(timed(|| {
                tap(&mut app, Key::Down);
                term.draw(|f| draw::draw(f, &mut app)).unwrap();
            }));
        }
        app.shortcut('/');
        for _ in 0..4 {
            // One real character at a time, including incomplete field names.
            for ch in "package:crate_00,crate_01 path:**/src/** eligibility:can-apply".chars() {
                filters.push(timed(|| {
                    tap(&mut app, Key::Char(ch));
                    term.draw(|f| draw::draw(f, &mut app)).unwrap();
                }));
            }
            assert_eq!(app.hits.len(), n / 20);
            app.input(KeyEvent::new(Key::Char('u'), Mods::CONTROL));
        }
        tap(&mut app, Key::Esc);
        let mut sorts = vec![];
        for sort in Sort::ALL.into_iter().cycle().take(42) {
            sorts.push(timed(|| {
                app.sort = sort;
                app.search("").unwrap();
                term.draw(|f| draw::draw(f, &mut app)).unwrap();
            }));
        }
        app.shortcut('d');
        for _ in 0..100 {
            compare.push(timed(|| {
                tap(&mut app, Key::Down);
                term.draw(|f| draw::draw(f, &mut app)).unwrap();
            }));
        }
        tap(&mut app, Key::Esc);
        let test_browser = timed(|| {
            app.shortcut('T');
            tap(&mut app, Key::Enter);
            term.draw(|f| draw::draw(f, &mut app)).unwrap();
        });
        assert!(matches!(
            app.dialog,
            Some(Dialog::Input(Prompt::Explore(_)))
        ));
        println!("{n} findings, 40 packages, 1200 targets, {} bytes · times in µs · waiting {waiting} · parse {parse} · index and first selection {index} · first review frame {first} · p95 move {} · p95 filter {} · p95 compare {} · p95 sort {} · open tests {test_browser}",
            bytes.len(),percentile(moves),percentile(filters),percentile(compare),percentile(sorts));
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            if let Some(line) = status.lines().find(|line| line.starts_with("VmHWM:")) {
                println!("{line}");
            }
        }
    }
}

#[test]
fn empty_results_keep_test_and_matrix_limitations_visible() {
    for (tests, unit_only, expected) in [
        (
            json!({"failures":["test_payment"],"unsuccessful":true}),
            false,
            "Some tests fail",
        ),
        (
            json!({"incomplete":true, "passed":0}),
            false,
            "Tests did not finish",
        ),
        // Nothing ran because of a choice, and the person can change it.
        (json!({"passed":0}), true, "No tests ran"),
    ] {
        let mut r = fixture(0);
        r["ok"] = json!(true);
        r["tests"] = tests;
        r["invocation"]["unit_only"] = json!(unit_only);
        let mut app = make(r);
        for size in [(44, 11), (120, 32)] {
            let frame = render(&mut app, size.0, size.1);
            assert!(frame.contains(expected) && !frame.contains('✓'), "{frame}");
        }
        assert_eq!(app.actions()[0].key, 't');
        assert!(app.exit_summary().unwrap().contains(expected));
    }
    // A project without tests is not a problem to report.
    let mut r = fixture(0);
    r["ok"] = json!(true);
    r["invocation"]["tests"] = json!(true);
    r["tests"] = json!({"passed":0,"summary":"No tests ran"});
    let mut app = tested(r);
    let frame = render(&mut app, 120, 32);
    assert!(
        frame.contains("✓  No borrow or ownership errors")
            && frame.contains("tests on · none found"),
        "{frame}"
    );
    assert_eq!(app.actions()[0].key, 'x');
    assert!(!app.exit_summary().unwrap().contains("ests"));
    // Neither is broken code that could not be tested before a fix.
    let mut r = fixture(1);
    r["tests"] = json!({"passed":0,"skipped":["storage"],"unsuccessful":true,
        "summary":"No test results · skipped storage"});
    assert!(detail::test_warning(&r).is_none());
    let mut app = tested(r);
    let frame = render(&mut app, 120, 32);
    assert!(frame.contains("tests on   t tests"), "{frame}");
    app.shortcut('i');
    assert!(squeeze(&render(&mut app, 120, 40))
        .contains("Tests Could not run, because the code does not compile yet"));
    let mut r = fixture(0);
    r["ok"] = json!(true);
    r["matrix"] = json!({"partial":true});
    r["audit"] = json!(true);
    let mut app = make(r);
    app.opt.audit = true;
    let frame = render(&mut app, 44, 11);
    assert!(
        frame.contains("Audit incomplete") && !frame.contains('✓'),
        "{frame}"
    );
    assert_eq!(app.actions()[0].key, 'M');
}

#[test]
fn a_running_check_shows_three_steps_and_where_it_is() {
    let mut opt = Options::default();
    opt.review_defaults();
    let mut app = running(opt.clone());
    let screen = render(&mut app, 100, 30);
    for text in [
        "Checking demo",
        "› 1  Check your code",
        "2  Try fixes in a private copy",
        "3  Run your tests on each fix that builds",
        "runs its tests, as cargo test does",
        "t turns tests off.",
        "tests on   t tests",
        "Ctrl+C cancel",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    assert!(!screen.contains("What next?"), "{screen}");
    // The engine's own names for its Cargo commands stay out of the way.
    let run = app.worker.as_ref().unwrap().run.clone();
    run.event(runner::Event::Phase("Baseline".into()));
    app.tick();
    assert_eq!((app.step, app.phase.as_str()), (1, "compiling your code"));
    let mut fixes = run.stage("patches", 4);
    fixes.finish(1);
    app.tick();
    let screen = squeeze(&render(&mut app, 100, 30));
    assert!(
        screen.contains("✓ 1 Check your code")
            && screen.contains("› 2 Try fixes in a private copy · 1 of 4"),
        "{screen}"
    );
    drop(fixes);
    let _tests = run.stage("test passes", 3);
    run.event(runner::Event::Phase("Tests before edits · storage".into()));
    app.tick();
    assert_eq!(app.step, 3);
    assert_eq!(app.phase, "your tests as they are · storage");
    let screen = squeeze(&render(&mut app, 100, 30));
    assert!(
        screen.contains("✓ 2 Try fixes in a private copy")
            && screen.contains("› 3 Run your tests on each fix that builds"),
        "{screen}"
    );
    // The first error is worth reading while its fixes are still tried.
    let first = fixture(1)["cases"][0].clone();
    run.event(runner::Event::First(first));
    app.tick();
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("E0382  borrow of moved value")
            && screen.contains("Step 3 of 3 · running your tests on each fix"),
        "{screen}"
    );
    // Turning tests off in the middle starts the same check over without them.
    app.shortcut('t');
    tap(&mut app, Key::Char('t'));
    assert!(!app.tests_on && run.cancelled());
    assert!(app
        .restart
        .as_ref()
        .is_some_and(|next| !next.tests && next.no_tests));
    assert_eq!(app.phase, "Starting again without tests…");

    // Without tests, the third step says so and how to get it back.
    let mut opt = Options {
        no_tests: true,
        audit: true,
        ..Options::default()
    };
    opt.review_defaults();
    let mut app = running(opt);
    let screen = render(&mut app, 100, 30);
    for text in [
        "Auditing demo",
        "› 1  Build your code as it is",
        "2  Try leaner versions in a private copy",
        "3  Tests are off · t turns them on",
        "This builds the project, as cargo check does.",
        "○ Check  ● Audit",
        "tests off   t tests",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    assert!(!screen.contains("cargo test"), "{screen}");
}

#[test]
fn leaving_after_an_edit_keeps_the_way_back_and_interrupts_nothing() {
    // The check that follows an apply replaced the result on screen. The
    // last line still says what happened to the files and how to go back.
    let mut r = fixture(0);
    r["ok"] = json!(true);
    let mut app = make(r);
    app.edited = Some(job::Change::Applied);
    app.undo = true;
    let line = app.exit_summary().unwrap();
    assert!(
        line.starts_with("Applied · Compiler check passed · ")
            && line.ends_with("cargo borrowmap undo --dry-run"),
        "{line}"
    );
    app.edited = Some(job::Change::Undone);
    assert_eq!(
        app.exit_summary().unwrap(),
        "Undone · Compiler check passed · cargo borrowmap show --report abc123"
    );
    // Nobody asked for that check. Leaving while it runs, or stopping it,
    // is no interruption, and the edit stays the result.
    let follow = |quit: bool| {
        let mut app = make(fixture(1));
        app.status = 1;
        app.consumed = Some(job::Change::Applied);
        let task = Task::Analyze(Box::new(app.opt.clone()));
        app.worker = Some(Worker::ends(task, Err("stopped".into())));
        app.follow = true;
        if quit {
            app.shortcut('q');
        } else {
            app.input(KeyEvent::new(Key::Char('c'), Mods::CONTROL));
        }
        while app.worker.is_some() {
            app.tick();
            std::thread::yield_now();
        }
        app
    };
    let app = follow(true);
    assert!(app.quit && !app.follow && app.status == 1);
    assert!(app
        .exit_summary()
        .unwrap()
        .starts_with("Applied · inspect git diff"));
    let mut app = follow(false);
    assert!(!app.quit && app.status == 1 && app.dialog.is_none());
    assert_eq!(app.note, "Check stopped · r checks again");
    assert!(render(&mut app, 100, 30).contains("applied · press r to check again"));
    // A check the person started is theirs to interrupt.
    let mut app = running(Options::default());
    app.shortcut('q');
    assert_eq!(app.status, 130);
    assert_eq!(app.exit_summary().as_deref(), Some("Interrupted"));
}

#[test]
fn diff_text_cannot_supply_a_layout_divider_or_terminal_escape() {
    let mut r = fixture(1);
    r["cases"][0]["fixes"][0]["patch"] =
        json!("@@ -10 +10 @@\n- a │ b \u{1d}\u{1f}\u{1b}[0m\n+ c │ d \u{202e}");
    let mut app = make(r);
    app.shortcut('p');
    app.shortcut('z');
    app.wrap = true;
    let frame = render(&mut app, 80, 24);
    for expected in ["a │ b", r"\u{1d}", r"\u{1f}", r"\u{1b}", r"\u{202e}"] {
        assert!(frame.contains(expected), "{frame}");
    }
    assert!(!frame.contains(['\u{1b}', '\u{1d}', '\u{202e}']));
}

#[test]
fn full_guide_is_contextual_and_preserves_every_review_coordinate() {
    let mut report = fixture(4);
    report["cases"][0]["fixes"][2]["patch"] = json!(format!(
        "@@ -8 +8 @@\n- old\n+ new\n{}",
        " a very long line of context from the original source goes here and keeps going and going and going\n".repeat(90)
    ));
    let mut app = make(report);
    app.shortcut(' ');
    app.search("package:storage").unwrap();
    app.choose_fix(2);
    app.shortcut('p');
    app.cursor.scroll[3] = Some(8);
    app.cursor.x[3] = 4;
    let before = render(&mut app, 80, 24);
    let at = app.cursor;
    assert_eq!(at.pane, Pane::Patch);
    assert!(at.scroll[3].unwrap() > 0 && at.x[3] > 0);
    assert_eq!(handle(app.selected()), "r1");
    app.input(KeyEvent::new(Key::Char('H'), Mods::SHIFT));
    for (w, h) in [(44, 11), (80, 24), (132, 40)] {
        let s = render(&mut app, w, h);
        assert!(
            s.contains("Why is this review only?") && s.contains("Esc") && s.contains("r1"),
            "{s}"
        );
        if w >= 80 {
            assert!(
                s.contains("cargo borrowmap show r1") && s.contains("browser"),
                "{s}"
            );
        }
    }
    tap(&mut app, Key::Tab);
    assert!(render(&mut app, 80, 24).contains("Contents"));
    tap(&mut app, Key::End);
    tap(&mut app, Key::Enter);
    assert_eq!(
        app.reader.as_ref().unwrap().topic,
        crate::guide::book().len() - 1
    );
    tap(&mut app, Key::Left);
    tap(&mut app, Key::Char('/'));
    app.input(KeyEvent::new(Key::Char('H'), Mods::SHIFT));
    app.paste("ELP");
    let r = app.reader.as_ref().unwrap();
    assert_eq!(r.query, "HELP");
    assert!(r.results.len() > 5);
    app.input(KeyEvent::new(Key::Char('u'), Mods::CONTROL));
    app.paste("--verify-tests");
    let r = app.reader.as_ref().unwrap();
    assert!(r.results[0]
        .text()
        .lines()
        .any(|s| s.trim_start().starts_with("--verify-tests ")));
    let list = render(&mut app, 80, 24);
    assert!(
        list.contains("--verify-tests / --no-tests Run your tests on every fix"),
        "{list}"
    );
    assert!(!list.contains("for other tools"), "{list}");
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 80, 24).contains("--verify-tests"));
    tap(&mut app, Key::Char('n'));
    assert_eq!(app.reader.as_ref().unwrap().current, Some(1));
    tap(&mut app, Key::Char('N'));
    assert_eq!(app.reader.as_ref().unwrap().current, Some(0));
    tap(&mut app, Key::Char('/'));
    app.paste(&"漢🚀".repeat(250));
    assert!(render(&mut app, 44, 11).contains("No matches"));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::PageDown);
    tap(&mut app, Key::Esc);
    assert!(app.reader.is_none());
    assert_eq!(app.cursor.scroll, at.scroll);
    assert_eq!(app.cursor.x, at.x);
    assert_eq!(app.cursor.pane, at.pane);
    assert_eq!(handle(app.selected()), "r1");
    assert_eq!(app.query, "package:storage");
    assert_eq!(app.marks[0].number, 1);
    assert_eq!(render(&mut app, 80, 24), before);
}

#[test]
fn guide_returns_to_scrolled_help_and_suspends_confirmation() {
    let mut app = make(fixture(1));
    app.shortcut('?');
    // The first page is all that a newcomer needs, in the smallest terminal.
    let first = render(&mut app, 44, 11);
    for key in [
        "The basics",
        "Move",
        "Go forward",
        "Go back",
        "Explain the selected fix",
        "Apply it (you see it first)",
        "H guide",
    ] {
        assert!(first.contains(key), "{key}\n{first}");
    }
    let whole = render(&mut app, 80, 50);
    for key in [
        "Tests: results, on or off",
        "Open full guide",
        "Find an action",
        "Storage and cleanup",
    ] {
        assert!(whole.contains(key), "{key}\n{whole}");
    }
    // Each reminder keeps to one row at the 44-column minimum.
    assert!(whole.lines().count() == 50 && first.lines().all(|l| !l.contains('…')));
    render(&mut app, 80, 24);
    tap(&mut app, Key::PageDown);
    let help = render(&mut app, 80, 24);
    assert_ne!(app.offset, 0);
    tap(&mut app, Key::Char('H'));
    tap(&mut app, Key::Esc);
    assert_eq!(render(&mut app, 80, 24), help);
    tap(&mut app, Key::Esc);
    app.input(KeyEvent::new(Key::Char('p'), Mods::CONTROL));
    app.paste("open full guide");
    tap(&mut app, Key::Enter);
    assert!(app.reader.is_some());
    tap(&mut app, Key::Esc);
    assert!(app.dialog.is_none());
    app.shortcut('t');
    let consent = render(&mut app, 86, 24);
    tap(&mut app, Key::Char('H'));
    assert!(render(&mut app, 80, 24).contains("Decide which tests can run"));
    tap(&mut app, Key::Char('y'));
    app.paste("yyKcb\n");
    assert!(app.worker.is_none());
    tap(&mut app, Key::Esc);
    assert_eq!(render(&mut app, 86, 24), consent);
    tap(&mut app, Key::Esc);
    app.shortcut('/');
    app.input(KeyEvent::new(Key::Char('H'), Mods::SHIFT));
    assert_eq!(app.field, "H");
    assert!(app.reader.is_none());
}

fn audit_pair() -> Value {
    let mut r = fixture(2);
    r["audit"] = json!(true);
    for (i, c) in r["cases"].as_array_mut().unwrap().iter_mut().enumerate() {
        c["kind"] = json!("audit");
        c["function"] = json!(format!("inspect_{i}"));
        c["title"] = json!(format!("inspect_{i} · Replace &mut self with &self"));
        let mut f = c["fixes"][if i == 0 { 2 } else { 0 }].take();
        f["patch"] = json!(format!(
            "--- a/src/file{i}.rs\n+++ b/src/file{i}.rs\n@@ -8 +8 @@\n- old{i}\n+ new{i}"
        ));
        c["fixes"] = json!([f]);
    }
    r
}

#[test]
fn audit_has_one_selectable_entry_and_no_dead_apply_path() {
    let mut app = make(audit_pair());
    let before = render(&mut app, 135, 28);
    assert!(before.contains("Findings · 1 of 2") && before.contains("Inspector · Patch"));
    assert!(before.contains("r1  By hand") && before.contains("new0"));
    // Each finding says what BorrowMap has for it before it is opened.
    assert!(before.contains("! to do by hand") && before.contains("✓ ready to apply"));
    assert!(!before.contains("2 Fixes") && !before.contains("apply this fix"));
    assert!(before.contains("↑↓ choose   Enter open"), "{before}");
    assert!(app.choices(&Prompt::Commands).iter().all(|(k, _)| k != "a"));
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none() && app.dialog.is_none());
    let refused = render(&mut app, 80, 24);
    assert!(
        refused.contains("new0") && refused.contains("This one is done by hand · e why"),
        "{refused}"
    );
    tap(&mut app, Key::Down);
    assert!(render(&mut app, 80, 24).contains("Enter what to do"));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Down);
    let next = render(&mut app, 135, 28);
    assert!(next.contains("Findings · 2 of 2") && next.contains("new1"));
    assert!(next.contains("Enter open"), "{next}");
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 135, 28).contains("Enter apply this change"));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Char(' '));
    tap(&mut app, Key::Up);
    assert!(app.reason().is_some() && app.apply_reason().is_none());
    assert!(render(&mut app, 135, 28).contains("a apply marked"));
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 135, 28).contains("Enter apply marked"));
    tap(&mut app, Key::Esc);
    assert!(app
        .choices(&Prompt::Commands)
        .iter()
        .any(|(k, s)| k == "a" && s.contains("marked")));
    app.consumed = Some(job::Change::Applied);
    assert!(app.apply_reason().is_some());
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none());
}

#[test]
fn two_columns_and_narrow_return_preserve_view_and_filter() {
    let mut app = make(audit_pair());
    app.search("kind:audit").unwrap();
    tap(&mut app, Key::Down);
    let mut term = Terminal::new(TestBackend::new(136, 30)).unwrap();
    term.draw(|f| draw::draw(f, &mut app)).unwrap();
    // Highlight the description, its locator and its outlook together,
    // including NO_COLOR.
    let rows = term
        .backend()
        .buffer()
        .content
        .chunks(136)
        .filter(|line| {
            line[3]
                .modifier
                .contains(ratatui::style::Modifier::REVERSED)
        })
        .count();
    assert_eq!(rows, 3);
    assert!(!render(&mut app, 60, 18).contains("Inspector"));
    tap(&mut app, Key::Enter);
    assert_eq!(app.cursor.pane, Pane::Patch);
    let evidence = render(&mut app, 60, 18);
    assert!(!evidence.contains("Findings") && evidence.contains("new1"));
    tap(&mut app, Key::Char('c'));
    assert!(app.context && render(&mut app, 135, 30).contains("Inspector · Patch"));
    tap(&mut app, Key::Char('s'));
    assert!(render(&mut app, 135, 30).contains("Inspector · Source"));
    tap(&mut app, Key::Esc);
    assert_eq!(app.cursor.pane, Pane::Patch);
    tap(&mut app, Key::Esc);
    assert_eq!(app.cursor.pane, Pane::Findings);
    assert_eq!(app.query, "kind:audit");
    assert_eq!(app.cursor.row, 1);
    tap(&mut app, Key::Tab);
    tap(&mut app, Key::Tab);
    assert_eq!(app.cursor.pane, Pane::Findings);
    assert_eq!(app.selected()["patch_id"], "first1");
}

#[test]
fn keyboard_filter_completion_picker_and_typing_reach_the_same_patch() {
    for data in [fixture(2), audit_pair()] {
        for method in ["choose", "complete", "type", "picker"] {
            let mut app = make(data.clone());
            let path = "server/src/entry1.rs";
            if method == "picker" {
                app.shortcut('f');
                tap(&mut app, Key::Down); // path
                tap(&mut app, Key::Enter);
                assert!(render(&mut app, 94, 22).contains("1 / 2 with this filter"));
            } else {
                app.shortcut('F');
                if method == "type" {
                    app.paste(&format!("path:{path}"));
                } else {
                    tap(&mut app, Key::Down);
                    tap(
                        &mut app,
                        if method == "complete" {
                            Key::Tab
                        } else {
                            Key::Enter
                        },
                    );
                    assert_eq!(app.field, "path:");
                    assert!(app.dialog.is_some());
                    if method == "complete" {
                        tap(&mut app, Key::Tab);
                    }
                }
            }
            tap(&mut app, Key::Enter);
            assert!(app.dialog.is_none(), "{method}");
            assert_eq!(app.hits.len(), 1, "{method}");
            assert_eq!(app.selected()["patch_id"], "first1", "{method}");
            app.shortcut('/');
            app.input(KeyEvent::new(Key::Char('u'), Mods::CONTROL));
            tap(&mut app, Key::Enter);
            assert_eq!(app.hits.len(), 2);
            assert_eq!(app.selected()["patch_id"], "first1");
        }
    }
}

#[test]
fn filtered_inspector_cannot_jump_or_compare_into_an_unrelated_patch() {
    let mut app = make(fixture(1));
    app.search("id:r1").unwrap();
    app.shortcut('g');
    app.paste("1");
    tap(&mut app, Key::Enter);
    for key in ['D', 'B', 'd', 'a', ' '] {
        app.shortcut(key);
    }
    assert!(app.dialog.is_none() && app.worker.is_none() && app.marks.is_empty());
    assert_eq!(app.selected()["patch_id"], "third0");
    app.shortcut('F');
    app.paste(" package:nothing");
    assert!(app.hits.is_empty());
    tap(&mut app, Key::Esc);
    assert_eq!(app.selected()["patch_id"], "third0");
    app.search("eligibility:can-apply package:storage").unwrap();
    assert_eq!(app.selected()["patch_id"], "first0");
    app.shortcut('D');
    assert_eq!(app.selected()["patch_id"], "first0");
}

#[test]
fn quoted_completion_and_layout_independent_keys_keep_text_inert() {
    let mut data = fixture(2);
    data["cases"][1]["pins"][0]["file"] = json!("source folder/wide,名.rs");
    let mut app = make(data);
    app.shortcut('F');
    app.paste("path:\"source fol");
    tap(&mut app, Key::Tab);
    assert_eq!(app.field, "path:\"source folder/wide,名.rs\" ");
    tap(&mut app, Key::Enter);
    assert_eq!(app.hits.len(), 1);
    assert_eq!(app.selected()["patch_id"], "first1");
    for q in ["split", "side by side"] {
        app.prompt(Prompt::Commands);
        app.paste(q);
        assert_eq!(app.choices(&Prompt::Commands)[0].0, "l");
        tap(&mut app, Key::Esc);
    }
    render(&mut app, 140, 30);
    app.shortcut('l');
    assert!(app.split && app.cursor.pane == Pane::Patch);
    app.shortcut('|');
    assert!(!app.split);
    app.shortcut('L');
    assert!(app.help);
    tap(&mut app, Key::Esc);
    app.shortcut('F');
    app.input(KeyEvent::new(Key::Char('|'), Mods::CONTROL | Mods::ALT));
    assert!(app.field.ends_with('|') && !app.split);
    tap(&mut app, Key::Esc);
    assert_eq!(app.selected()["patch_id"], "first1");
}

#[test]
fn long_edits_are_visible_by_default_and_jumps_follow_wrapped_rows() {
    let mut report = fixture(1);
    let prefix = "            Object(map) => map.very_long_lookup(key).entry";
    report["cases"][0]["fixes"][0]["patch"] = json!(format!(
        "@@ -8 +8 @@\n-{prefix}(self.to_owned())\n+{prefix}(self)\n{}@@ -80 +80 @@\n- old\n+ new\n{}",
        " context\n".repeat(22),
        " more context\n".repeat(22)
    ));
    let mut app = make(report);
    app.shortcut('p');
    let frame = render(&mut app, 97, 22);
    assert!(
        frame.contains(".to_owned()") && frame.contains("(self)"),
        "{frame}"
    );
    app.shortcut('n');
    let next = render(&mut app, 97, 22);
    assert!(next.contains("@@  −80  +80") && app.wrap, "{next}");
    assert!(app.viewport.0 > 25);
    app.shortcut('N');
    assert_eq!(render(&mut app, 97, 22), frame);
    tap(&mut app, Key::Right);
    assert!(!app.wrap);
    app.shortcut('w');
    assert_eq!(render(&mut app, 97, 22), frame);
}

#[test]
fn split_wraps_both_sides_and_restores_the_two_pane_layout() {
    let mut data = audit_pair();
    data["cases"][0]["fixes"][0]["patch"] = json!(format!(
        "--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-{} old_end\n+{} new_end",
        "長い".repeat(12),
        "x".repeat(60)
    ));
    let mut app = make(data);
    assert!(render(&mut app, 82, 24).contains("Findings"));
    app.shortcut('l');
    let split = render(&mut app, 82, 24);
    assert!(
        split.contains("old_end") && split.contains("new_end"),
        "{split}"
    );
    assert!(!split.contains("Findings") && !app.cursor.zoom);
    app.shortcut('l');
    assert!(render(&mut app, 82, 24).contains("Findings"));
    render(&mut app, 60, 24);
    app.shortcut('l');
    assert!(!app.split && app.note.contains("68 columns"));
}

#[test]
fn resize_preserves_independent_scroll_positions_and_choice() {
    let mut data = fixture(1);
    data["cases"][0]["fixes"][0]["patch"] =
        json!((0..35).map(|i| format!("+code {i}\n")).collect::<String>());
    let mut app = make(data);
    app.shortcut('p');
    app.cursor.scroll[3] = Some(12);
    let original = render(&mut app, 100, 20);
    render(&mut app, 140, 65);
    app.shortcut('s');
    render(&mut app, 60, 22);
    tap(&mut app, Key::Esc);
    assert_eq!(render(&mut app, 100, 20), original);
    assert_eq!(app.selected()["patch_id"], "first0");
    tap(&mut app, Key::End);
    render(&mut app, 100, 20);
    let last = app.viewport.0;
    tap(&mut app, Key::Up);
    assert_eq!(app.cursor.scroll[3], Some(last - 1));
}

#[test]
fn small_inspector_follows_the_error_and_first_edit_until_scrolled() {
    let mut data = fixture(1);
    let c = &mut data["cases"][0];
    c["pins"].as_array_mut().unwrap().extend((1..8).map(|line| {
        json!({
            "file":"storage/src/entry0.rs", "line":line, "text":"before",
            "label":"context before the primary expression"
        })
    }));
    c["fixes"][0]["patch"] = json!(format!(
        "--- a/file.rs\n+++ b/file.rs\n@@ -1 +1 @@\n{}-old\n+new",
        " before\n".repeat(12)
    ));
    let mut app = make(data);
    let initial = render(&mut app, 44, 11);
    assert!(
        initial.contains("E0382") && initial.contains("run(name)"),
        "{initial}"
    );
    app.shortcut('s');
    tap(&mut app, Key::Home);
    let top = render(&mut app, 44, 11);
    assert!(
        top.contains("before") && !top.contains("run(name)"),
        "{top}"
    );
    app.shortcut('p');
    let patch = render(&mut app, 44, 11);
    assert!(patch.contains("old") && patch.contains("new"), "{patch}");
    tap(&mut app, Key::Esc);
    assert_eq!(render(&mut app, 44, 11), top);
}

#[test]
fn manual_review_fits_the_shortest_supported_screen() {
    let mut data = audit_pair();
    let fix = &mut data["cases"][0]["fixes"][0];
    fix["summary_warning"] = json!("Private signature. A different method may be called, or unsafe code may require exclusive access. Review callers by hand.");
    let mut app = make(data);
    tap(&mut app, Key::Char('a'));
    let screen = render(&mut app, 44, 11);
    assert!(
        screen.contains("inspect_0") && screen.contains("May change which method runs."),
        "{screen}"
    );
    // The key did nothing to the files, and the footer says why in full.
    assert!(
        screen.contains("This one is done by hand · e why  ")
            && screen.contains("Esc back")
            && !screen.contains("apply this fix"),
        "{screen}"
    );
    assert_eq!(screen.matches("By hand").count(), 1);
    assert!(app.worker.is_none() && app.dialog.is_none());
    // The next key brings the way forward back.
    tap(&mut app, Key::Down);
    let screen = render(&mut app, 44, 11);
    assert!(
        screen.contains("Enter what to do") && screen.contains("Esc back"),
        "{screen}"
    );
    // The explanation fits the same screen and ends in what to do.
    tap(&mut app, Key::Enter);
    let about = (0..12)
        .map(|_| {
            let page = render(&mut app, 44, 11);
            tap(&mut app, Key::PageDown);
            page
        })
        .collect::<String>();
    for text in [
        "About this suggestion",
        "The suggestion",
        "Is it safe?",
        "! By hand",
        "What to do",
        "copies the patch.",
        "Then press r to check again.",
        "y copy",
        "Esc back",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
}

#[test]
fn the_explanation_answers_what_is_it_is_it_safe_and_what_now() {
    let mut r = fixture(1);
    let ran = "3 passed · 0 failed";
    let fixes = &mut r["cases"][0]["fixes"];
    fixes[0]["proof"] = json!("rustc ok");
    fixes[0]["scope"] = json!("storage");
    fixes[0]["modified_files"] = json!(["storage/src/entry0.rs"]);
    fixes[0]["dimensions"] = json!({"api":"signature change"});
    verdict(&mut fixes[0], json!({"passed":3,"before":ran,"after":ran}));
    fixes[1]["proof"] = json!("resolved · 2 other errors");
    fixes[1]["remaining"] = json!(2);
    fixes[1]["risks"] = json!(["Runs b() where a() ran before."]);
    verdict(
        &mut fixes[1],
        json!({"passed":2,"before":ran,"after":"2 passed · 1 failed","new_failures":1,
            "uncompared_failures":0,"after_failures":["storage::total"],
            "new_failure_details":[{"name":"storage::total","package":"storage",
                "kind":"unit","file":"storage/src/lib.rs"}]}),
    );
    fixes[2]["modified_files"] = json!(["storage/src/entry0.rs"]);
    actions::annotate(&mut fixes[2], true);
    let mut app = tested(r);
    app.shortcut('e');
    let about = squeeze(&render(&mut app, 100, 40));
    for text in [
        "About this fix",
        "› This fix",
        "Borrow the input",
        "Fix 1 of 3 for E0382 at storage/src/entry0.rs:8:12. ←→ shows the others.",
        "› Is it safe?",
        "BorrowMap tried this change in a private copy of your project.",
        "✓ Compiler storage builds with this change.",
        "✓ Tests 3 tests pass with this fix, the same as before it.",
        "› What to do",
        "Press a to apply this fix. You see every edit first, and u undoes it.",
        "a apply",
        "m more detail",
        "t tests",
        "Esc back",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    // The short answer leaves the records out, and the error that is on
    // the screen behind it. They are one key away.
    for text in [
        "The problem",
        "Trade-offs",
        "Compiler check",
        "Evidence",
        "Permission",
        "baseline",
    ] {
        assert!(!about.contains(text), "{text}\n{about}");
    }
    // The whole answer fits a terminal of the usual size without scrolling.
    let usual = squeeze(&render(&mut app, 80, 24));
    assert!(
        usual.contains("› This fix") && usual.contains("u undoes it."),
        "{usual}"
    );
    tap(&mut app, Key::Char('m'));
    let more = squeeze(&render(&mut app, 100, 60));
    for text in [
        "› The problem",
        "E0382 borrow of moved value",
        "This value has moved.",
        "› Compiler check",
        "Result rustc ok",
        "› Trade-offs",
        "API signature change",
        "m less",
    ] {
        assert!(more.contains(text), "{text}\n{more}");
    }
    tap(&mut app, Key::Tab);
    assert!(matches!(app.dialog, Some(Dialog::Why { more: false })));
    // The answer follows the arrows to the other fixes of the same problem.
    tap(&mut app, Key::Right);
    assert_eq!(handle(app.selected()), "2");
    let about = squeeze(&render(&mut app, 100, 40));
    for text in [
        "Fix 2 of 3 for E0382 at storage/src/entry0.rs:8:12.",
        "✓ Compiler This error is gone with this change. 2 other errors are left.",
        "✗ Tests 1 test fails with this fix, and passed before it.",
        "! Note Runs b() where a() ran before.",
        "#2 Cannot apply · ✓ fixes this error · ✗ 1 test fails",
        "A test fails with this fix, so BorrowMap will not apply it.",
        "or press t to see which test fails.",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    assert!(
        !about.contains("a apply") && !about.contains("new test failure"),
        "{about}"
    );
    tap(&mut app, Key::Right);
    tap(&mut app, Key::Right);
    assert_eq!(handle(app.selected()), "r1");
    let about = squeeze(&render(&mut app, 100, 40));
    for text in [
        "Tests Not tested, because BorrowMap does not apply this fix for you.",
        "! By hand Keep this signature under manual review.",
        "BorrowMap will not write this one for you, because of the note above.",
        "make it yourself in storage/src/entry0.rs.",
        "y copies the patch.",
        "Then press r to check again.",
        "y copy",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    // The keys that the answer names work from inside it.
    tap(&mut app, Key::Char('t'));
    assert!(matches!(
        app.dialog,
        Some(Dialog::Tests { options: false, .. })
    ));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Left);
    app.shortcut('e');
    tap(&mut app, Key::Char('t'));
    let tests = squeeze(&render(&mut app, 100, 40));
    assert!(
        tests.contains("✗ 1 test fails with this fix, and passed before it.")
            && tests.contains("✗ Fails with this fix storage::total"),
        "{tests}"
    );
    // A problem without a fix still gets an answer and a next step.
    let mut r = fixture(1);
    r["cases"][0]["fixes"] = json!([]);
    let mut app = tested(r);
    app.shortcut('e');
    let about = squeeze(&render(&mut app, 100, 40));
    for text in [
        "About this problem",
        "No fix passed the compiler check, so there is nothing to apply.",
        "Fix this one by hand. o shows the full compiler message.",
    ] {
        assert!(about.contains(text), "{text}\n{about}");
    }
    // Several packages read as a list, and the verb agrees with it.
    let mut r = fixture(1);
    r["cases"][0]["fixes"][0]["proof"] = json!("rustc ok");
    r["cases"][0]["fixes"][0]["scope"] = json!("checkout, stock, worker");
    let mut app = tested(r);
    app.shortcut('e');
    let about = squeeze(&render(&mut app, 100, 40));
    assert!(
        about.contains("✓ Compiler checkout, stock and worker build with this change."),
        "{about}"
    );
}

#[test]
fn every_keyboard_reminder_fits_the_narrowest_terminal() {
    let mut app = make(fixture(1));
    app.shortcut('?');
    let mut seen = String::new();
    for _ in 0..12 {
        seen.push_str(&render(&mut app, 44, 11));
        tap(&mut app, Key::PageDown);
    }
    assert!(!seen.contains('…'), "{seen}");
    assert!(seen.contains("Storage and cleanup"), "{seen}");
    // The menu of every action names the same keys, everyday ones first.
    app.close();
    let keys: Vec<String> = app
        .choices(&Prompt::Commands)
        .into_iter()
        .map(|(key, _)| key)
        .take(6)
        .collect();
    assert_eq!(keys, ["e", "a", "u", "r", "x", "t"]);
}
