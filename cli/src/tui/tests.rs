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
    tap(&mut app, Key::Down);
    assert_eq!(handle(app.selected()), "2");
    tap(&mut app, Key::Enter);
    for (w, h) in [(140, 40), (80, 24), (60, 18), (44, 11)] {
        let screen = render(&mut app, w, h);
        assert!(screen.contains("4 Patch · 2"), "{screen}");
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
    assert!(render(&mut app, 80, 24).contains("audit"));
    assert!(app.reason().is_some());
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
        for (i, case) in fixture["cases"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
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
            for ch in "package:server path:**/src/** eligibility:can-apply".chars() {
                filters.push(timed(|| {
                    tap(&mut app, Key::Char(ch));
                    term.draw(|f| draw::draw(f, &mut app)).unwrap();
                }));
            }
            assert_eq!(app.hits.len(), n / 2);
            app.input(KeyEvent::new(Key::Char('u'), Mods::CONTROL));
        }
        tap(&mut app, Key::Esc);
        app.shortcut('d');
        for _ in 0..100 {
            compare.push(timed(|| {
                tap(&mut app, Key::Down);
                term.draw(|f| draw::draw(f, &mut app)).unwrap();
            }));
        }
        println!("{n} findings, {} bytes · times in µs · waiting {waiting} · parse {parse} · index and first selection {index} · first review frame {first} · p95 move {} · p95 filter {} · p95 compare {}",
            bytes.len(),percentile(moves),percentile(filters),percentile(compare));
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            if let Some(line) = status.lines().find(|line| line.starts_with("VmHWM:")) {
                println!("{line}");
            }
        }
    }
}
