use super::*;
use ratatui::backend::TestBackend;
use serde_json::json;
mod clicks;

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
            live_flags: Some(vec![]),
        },
        views: views::Views::default(),
    }
}

fn make(report: Value) -> App {
    let mut app = App::idle(Path::new("demo"), Options::default());
    app.load(prepared(report));
    app
}

fn inspect(report: Value) -> App {
    let mut app = make(report);
    tap(&mut app, Key::Tab);
    assert_eq!(app.review, Review::Inspector);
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
    let mut app = inspect(fixture(1));
    assert_eq!(app.cursor.pane, Pane::Fixes);
    tap(&mut app, Key::Down);
    assert_eq!(handle(app.selected()), "2");
    tap(&mut app, Key::Enter);
    for (w, h) in [(140, 40), (80, 24), (60, 18), (44, 11)] {
        let screen = render(&mut app, w, h);
        assert!(screen.contains("Inspector · Patch"), "{screen}");
        assert!(screen.contains("Read first"));
        assert_eq!(app.cursor.fix, 1);
    }
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 80, 24).contains("Evidence"));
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
    app.paste("y");
    assert!(matches!(app.dialog, Some(Dialog::Consent(_))));
    assert!(app.worker.is_none());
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
    r["selection"]["selected"] = json!(["storage"]);
    r["selection"]["available_features"] = r["selection"]["inactive_features"].clone();
    r["selection"]["exact"] = json!(true);
    r["selection"]["hints"] = json!(["cargo borrowmap -F alloc"]);
    let mut app = inspect(r);
    for (w, h) in [(132, 34), (80, 24), (60, 18), (44, 11)] {
        let screen = render(&mut app, w, h);
        assert!(screen.contains("No borrow or ownership errors"), "{screen}");
        assert!(screen.contains("Audit working code"), "{screen}");
    }
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("● Check  ○ Audit"), "{screen}");
    assert!(screen.contains("alloc and 5 more"), "{screen}");
    assert!(screen.contains("Check with alloc"));
    assert!(!screen.contains("cargo borrowmap -F alloc"));
    // Every action keeps its key, and the list moves with the arrows.
    let keys: Vec<char> = app.actions().iter().map(|a| a.key).collect();
    assert_eq!(keys, ['x', 'r', 'J', 'A', 'W', 'i']);
    tap(&mut app, Key::Down);
    tap(&mut app, Key::Down);
    tap(&mut app, Key::Up);
    assert_eq!(app.menu, 1);
    tap(&mut app, Key::Home);
    tap(&mut app, Key::Enter);
    let Some(Dialog::Consent(next)) = &app.dialog else {
        panic!("expected the audit prompt")
    };
    assert!(next.audit && !next.tests);
    assert!(app.worker.is_none());
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("Switch to Audit?"), "{screen}");
    assert!(screen.contains("y start audit"));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Char('i'));
    assert!(matches!(app.dialog, Some(Dialog::Info { .. })));
    assert!(render(&mut app, 100, 30).contains("alloc, b, c, d, e, f"));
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

#[test]
fn the_test_prompt_states_purpose_risk_and_the_chosen_scope() {
    let mut app = make(fixture(1));
    app.shortcut('t');
    let screen = render(&mut app, 100, 30);
    for text in [
        "Run the project's tests?",
        "Tests can change data and contact services",
        "● selected   ○ affected   ○ workspace",
        "y start with tests",
        "Tab scope",
        "Esc cancel",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    tap(&mut app, Key::Tab);
    tap(&mut app, Key::Tab);
    let screen = render(&mut app, 100, 30);
    assert!(screen.contains("○ selected   ○ affected   ● workspace"));
    assert!(screen.contains("! Includes other workspace members"));
    // The smallest supported terminal still shows how to start and cancel.
    let screen = render(&mut app, 44, 11);
    assert!(
        screen.contains("y run") && screen.contains("i unit"),
        "{screen}"
    );
    assert!(app.worker.is_none());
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
            term.draw(|f| draw::draw(f, &mut app)).unwrap();
        });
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
    for (tests, expected) in [
        (
            json!({"failures":["test_payment"],"unsuccessful":true}),
            "Tests failed",
        ),
        (json!({"incomplete":true, "passed":0}), "Tests incomplete"),
        (json!({"passed":0}), "No tests ran"),
    ] {
        let mut r = fixture(0);
        r["ok"] = json!(true);
        r["tests"] = tests;
        let mut app = make(r);
        for size in [(44, 11), (120, 32)] {
            let frame = render(&mut app, size.0, size.1);
            assert!(frame.contains(expected) && !frame.contains('✓'), "{frame}");
        }
        assert_eq!(app.actions()[0].key, 'T');
        assert!(app.exit_summary().unwrap().contains(expected));
    }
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
fn scope_changes_show_the_risk_and_choice_in_short_terminals() {
    let mut app = make(fixture(1));
    app.shortcut('t');
    app.offset = 200;
    tap(&mut app, Key::Tab);
    assert_eq!(app.offset, 0);
    let frame = render(&mut app, 44, 11);
    for expected in [
        "affected",
        "Tests can change data",
        "Esc cancel",
        "Tab scope",
    ] {
        assert!(frame.contains(expected), "{expected}\n{frame}");
    }
    app.offset = 200;
    tap(&mut app, Key::Char('i'));
    let frame = render(&mut app, 44, 11);
    assert!(
        frame.contains("unit only") && frame.contains("Cargo can"),
        "{frame}"
    );
    app.paste("y");
    assert!(app.worker.is_none());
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
        list.contains("--verify-tests Execute tests before and after"),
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
    for w in [44, 80] {
        let quick = render(&mut app, w, if w == 44 { 11 } else { 24 });
        for key in [
            "Open full guide",
            "Storage and cleanup",
            "Go back one step",
            "Find an action",
        ] {
            assert!(quick.contains(key), "{quick}");
        }
    }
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
    let mut app = inspect(audit_pair());
    let before = render(&mut app, 135, 28);
    assert!(before.contains("Findings · 1 of 2") && before.contains("Inspector · Patch"));
    assert!(before.contains("Manual review") && before.contains("new0"));
    assert!(!before.contains("2 Fixes") && !before.contains("a preview"));
    assert!(app.choices(&Prompt::Commands).iter().all(|(k, _)| k != "a"));
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none() && app.dialog.is_none());
    assert!(render(&mut app, 80, 24).contains("new0"));
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Down);
    let next = render(&mut app, 135, 28);
    assert!(next.contains("Findings · 2 of 2") && next.contains("new1"));
    assert!(next.contains("a preview"));
    tap(&mut app, Key::Char(' '));
    tap(&mut app, Key::Up);
    assert!(app.reason().is_some() && app.apply_reason().is_none());
    assert!(render(&mut app, 135, 28).contains("a preview marked"));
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
    let mut app = inspect(audit_pair());
    app.search("kind:audit").unwrap();
    tap(&mut app, Key::Down);
    let mut term = Terminal::new(TestBackend::new(136, 30)).unwrap();
    term.draw(|f| draw::draw(f, &mut app)).unwrap();
    // Highlight the description and its locator together, including NO_COLOR.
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
    assert_eq!(rows, 2);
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
    let mut app = inspect(data);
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
    let mut app = inspect(data);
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
    let mut app = inspect(data);
    tap(&mut app, Key::Char('a'));
    let screen = render(&mut app, 44, 11);
    assert!(
        screen.contains("inspect_0") && screen.contains("May change which method runs."),
        "{screen}"
    );
    assert!(
        screen.contains("y copy  ") && screen.contains("Esc back") && !screen.contains("a preview"),
        "{screen}"
    );
    assert_eq!(screen.matches("Manual review").count(), 1);
    assert!(app.worker.is_none() && app.dialog.is_none());
}

#[test]
fn guided_choice_survives_resize_diff_inspection_and_return() {
    let mut app = make(fixture(2));
    tap(&mut app, Key::Right);
    tap(&mut app, Key::Down);
    for (w, h) in [(140, 38), (80, 24), (60, 17), (44, 11)] {
        let list = render(&mut app, w, h);
        for text in ["E0382", "Move later", "View change", "Tab", "Quit"] {
            assert!(list.contains(text), "{text} missing\n{list}");
        }
        tap(&mut app, Key::Enter);
        let diff = render(&mut app, w, h);
        assert!(
            diff.contains("Review risk") && diff.contains("Preview apply"),
            "{diff}"
        );
        assert!(diff.contains("b();") && diff.contains("Esc"), "{diff}");
        tap(&mut app, Key::Esc);
        assert_eq!(render(&mut app, w, h), list);
        assert_eq!(app.selected()["patch_id"], "second1");
    }
    tap(&mut app, Key::Enter);
    tap(&mut app, Key::Tab);
    assert_eq!(app.review, Review::Inspector);
    assert_eq!(app.cursor.pane, Pane::Patch);
    tap(&mut app, Key::Char('I'));
    assert_eq!(app.review, Review::Choices);
    assert_eq!(app.selected()["patch_id"], "second1");
    assert!(app.worker.is_none() && app.dialog.is_none());
}

#[test]
fn clean_build_offers_a_confirmed_audit_without_starting_it() {
    let mut data = fixture(0);
    data["ok"] = json!(true);
    let mut app = make(data.clone());
    for (w, h) in [(44, 11), (80, 24)] {
        let list = render(&mut app, w, h);
        assert!(
            list.contains("Review working code") && list.contains("Build passed"),
            "{list}"
        );
    }
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 90, 25).contains("Switch to Audit?"));
    tap(&mut app, Key::Esc);
    assert!(app.worker.is_none());
    data["tests"] = json!({"passed":0,"incomplete":true});
    app.load(prepared(data));
    assert!(!app.guided());
    assert!(!render(&mut app, 80, 24).contains("✓  Build passed"));
}

#[test]
fn guided_audit_keeps_manual_edits_separate_from_marked_changes() {
    let mut app = make(audit_pair());
    let list = render(&mut app, 80, 24);
    assert!(
        list.contains("Manual only") && list.contains("Borrow the input"),
        "{list}"
    );
    tap(&mut app, Key::Enter);
    let manual = render(&mut app, 80, 24);
    assert!(
        manual.contains("new0") && !manual.contains("Preview apply"),
        "{manual}"
    );
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none() && app.apply_reason().is_some());
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Down);
    assert_eq!(app.selected()["patch_id"], "first1");
    tap(&mut app, Key::Char(' '));
    tap(&mut app, Key::Char('I'));
    assert_eq!(app.marks.len(), 1);
    assert!(!app.guided());
    tap(&mut app, Key::Char('C'));
    tap(&mut app, Key::Char('I'));
    assert!(app.guided());
    assert_eq!(app.selected()["patch_id"], "first1");
}

#[test]
fn a_refresh_keeps_the_exact_edit_even_when_a_test_blocks_it() {
    let mut data = fixture(1);
    let mut app = make(data.clone());
    tap(&mut app, Key::Down);
    tap(&mut app, Key::Enter);
    let fixes = data["cases"][0]["fixes"].as_array_mut().unwrap();
    fixes.swap(0, 1);
    let v = &mut fixes[0];
    v["number"] = Value::Null;
    v["review_id"] = json!("r2");
    v["tests"] = json!({"passed":8,"new_failures":1,"incomplete":false,
       "new_failure_details":[{"name":"first_delivery"}]});
    actions::annotate(v, true);
    app.load(prepared(data.clone()));
    assert!(app.showing_change());
    assert_eq!(app.selected()["patch_id"], "second0");
    let screen = render(&mut app, 80, 24);
    assert!(
        screen.contains("Blocked") && screen.contains("first_delivery"),
        "{screen}"
    );
    assert!(!screen.contains("Preview apply"));
    tap(&mut app, Key::Char('a'));
    assert!(app.worker.is_none());
    data["cases"][0]["fixes"][0]["patch_id"] = json!("different");
    app.load(prepared(data));
    assert_eq!(app.review, Review::Choices);
}

#[test]
fn filtering_a_diff_to_diagnostics_preserves_navigation_and_cancellation() {
    let mut data = fixture(4);
    for i in [1, 3] {
        data["cases"][i]["fixes"] = json!([]);
    }
    data["application"] = json!({"state":"stale"});
    let mut app = make(data);
    tap(&mut app, Key::Enter);
    app.shortcut('F');
    app.paste("package:server");
    assert!(!app.showing_change());
    tap(&mut app, Key::Esc);
    assert!(app.showing_change());
    assert_eq!(app.selected()["patch_id"], "first0");
    app.search("package:server").unwrap();
    let screen = render(&mut app, 80, 24);
    for text in ["Filtered", "Read only", "No verified change", "Diagnostic"] {
        assert!(screen.contains(text), "{screen}");
    }
    tap(&mut app, Key::Right);
    assert_eq!(app.current()["id"], "case3");
    tap(&mut app, Key::Enter);
    assert!(render(&mut app, 80, 24).contains("Original compiler diagnostic"));
    assert!(app.worker.is_none());
}
