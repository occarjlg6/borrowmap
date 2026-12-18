use super::*;
use event::{MouseButton::Left, MouseEvent, MouseEventKind::*};
use unicode_width::UnicodeWidthStr;

fn live(flags: &[&str]) -> App {
    let mut report = fixture(0);
    report["ok"] = json!(true);
    report["selection"] = json!({
        "selected":["demo"],"exact":true,"available_features":["alloc","json","std"],
        "inactive_features":["alloc","json"],
        "hints":["cargo borrowmap --config unsafe", "anything; echo hidden"]
    });
    let mut app = make(report);
    app.opt.max = 8;
    app.opt.flags = flags.iter().map(|s| s.to_string()).collect();
    app.data.as_mut().unwrap().view.live_flags = Some(app.opt.flags.clone());
    app
}

fn locate(screen: &str, text: &str) -> (u16, u16) {
    for (row, line) in screen.lines().enumerate() {
        if let Some((before, _)) = line.split_once(text) {
            return (before.width() as u16, row as u16);
        }
    }
    panic!("missing {text:?} in {screen}")
}
fn event_at((column, row): (u16, u16), kind: event::MouseEventKind) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: Mods::NONE,
    }
}
fn click(app: &mut App, screen: &str, label: &str) {
    let point = locate(screen, label);
    assert!(!app.mouse(event_at(point, Down(Left))));
    assert!(
        app.mouse(event_at(point, Up(Left))),
        "{label} at {point:?} in {screen}"
    );
}

#[test]
fn direct_feature_click_and_enter_request_the_same_build() {
    for width in [44, 80, 112] {
        for mouse in [false, true] {
            let mut app = live(&["--offline", "--locked", "-p", "demo", "--lib", "-Fstd"]);
            // Previous tests force the existing opt-in dialog, so we can
            // inspect the exact job without invoking Cargo in a unit test.
            app.opt.tests = true;
            app.opt.unit_only = true;
            app.opt.test_timeout = Some(20);
            let screen = render(&mut app, width, if width == 44 { 11 } else { 22 });
            assert!(!screen.contains("unsafe"));
            if mouse {
                click(&mut app, &screen, "with alloc");
            } else {
                tap(&mut app, Key::Down);
                let cmd = app.next_command().unwrap();
                assert_eq!(cmd,"cargo borrowmap --plain -- --offline --locked -p demo --lib -Fstd --features=alloc");
                tap(&mut app, Key::Char('i'));
                assert!(matches!(&app.dialog,Some(Dialog::Info {command:Some(s),..}) if *s==cmd));
                tap(&mut app, Key::Esc);
                tap(&mut app, Key::Enter);
            }
            let Some(Dialog::Consent(o)) = &app.dialog else {
                panic!("missing prompt")
            };
            assert_eq!(
                o.flags,
                [
                    "--offline",
                    "--locked",
                    "-p",
                    "demo",
                    "--lib",
                    "-Fstd",
                    "--features=alloc"
                ]
            );
            assert!(!o.audit && !o.tests && !o.unit_only && o.test_timeout.is_none());
            assert!(app.worker.is_none() && app.pending_consent.is_none());
            tap(&mut app, Key::Esc);
            assert_eq!(app.menu, 1);
        }
    }
}

#[test]
fn choose_features_with_mouse_or_keyboard_and_restore() {
    let mut app = live(&[
        "--offline",
        "--no-default-features",
        "--features",
        "json std",
    ]);
    let original = app.opt.flags.clone();
    let screen = render(&mut app, 44, 11);
    click(&mut app, &screen, "Choose features");
    let screen = render(&mut app, 44, 11);
    assert!(screen.contains("[ ] Default features") && screen.contains("[x] json"));
    click(&mut app, &screen, "[ ] alloc");
    let screen = render(&mut app, 44, 11);
    click(&mut app, &screen, "A All");
    assert!(app.next_command().unwrap().contains("--all-features"));
    tap(&mut app, Key::Char('A'));
    tap(&mut app, Key::Home);
    tap(&mut app, Key::Char(' '));
    assert_eq!(
        app.next_command().unwrap(),
        "cargo borrowmap --plain -- --offline --features=alloc,json,std"
    );
    let screen = render(&mut app, 44, 11);
    click(&mut app, &screen, "Esc Back");
    assert!(app.dialog.is_none() && app.worker.is_none());
    assert_eq!(app.opt.flags, original);
    tap(&mut app, Key::Char('A'));
    tap(&mut app, Key::End);
    tap(&mut app, Key::Char(' '));
    assert_eq!(
        app.next_command().unwrap(),
        "cargo borrowmap --plain -- --offline --no-default-features --features=json"
    );
}

#[test]
fn stale_or_saved_commands_cannot_supply_a_live_selection() {
    for kind in ["saved", "stale", "offline", "matrix"] {
        let mut app = live(&["--offline"]);
        let view = &mut app.data.as_mut().unwrap().view;
        view.report["invocation"]["flags"] = json!(["--config", "untrusted"]);
        match kind {
            "saved" => app.saved = true,
            "stale" => view.report["application"] = json!({"state":"stale"}),
            "offline" => view.live_flags = None,
            _ => view.report["matrix"] = json!({}),
        }
        let screen = render(&mut app, 96, 26);
        assert!(!screen.contains("Check with alloc"));
        for key in ['A', 'J', 'P'] {
            tap(&mut app, Key::Char(key));
            assert!(app.dialog.is_none() && app.worker.is_none());
        }
    }
}

#[test]
fn match_only_declared_features_and_preserve_profile_selectors() {
    let mut app = live(&["--offline"]);
    app.opt.profile = Some("ci".into());
    app.opt.tests = true;
    let view = &mut app.data.as_mut().unwrap().view;
    view.live_flags = Some(
        [
            "--workspace",
            "--locked",
            "--lib",
            "--features=storage/db",
            "-F",
            "client/web",
            "--offline",
        ]
        .map(String::from)
        .to_vec(),
    );
    view.report["selection"] = json!({
        "selected":["storage","client"],"exact":true,"omitted":["extra"],
        "available_features":["--config","x;y","x y","a,b","../escape","a/b/c","storage/db","client/web","client/ssl"],
        "inactive_features":["rogue","--config","x;y","x y","a,b","../escape","a/b/c","client/ssl"]
    });
    let screen = render(&mut app, 96, 26);
    assert!(!screen.contains("Check workspace"));
    click(&mut app, &screen, "Check with client/ssl");
    let Some(Dialog::Consent(o)) = &app.dialog else {
        panic!()
    };
    assert_eq!(
        o.flags,
        [
            "--workspace",
            "--locked",
            "--lib",
            "--features=storage/db",
            "-F",
            "client/web",
            "--offline",
            "--features=client/ssl"
        ]
    );
    assert!(o.profile.is_none());
    tap(&mut app, Key::Esc);
    tap(&mut app, Key::Char('A'));
    let screen = render(&mut app, 80, 24);
    click(&mut app, &screen, "[x] client/web");
    let screen = render(&mut app, 80, 24);
    click(&mut app, &screen, "Enter Check");
    let Some(Dialog::Consent(o)) = &app.dialog else {
        panic!()
    };
    assert_eq!(
        o.flags,
        [
            "--workspace",
            "--locked",
            "--lib",
            "--offline",
            "--features=storage/db"
        ]
    );
}

#[test]
fn workspace_expansion_needs_confirmation_and_honors_exclusions() {
    for opts in [
        vec!["-pdemo"],
        vec!["-p", "demo"],
        vec!["--package=demo"],
        vec!["--package", "demo"],
    ] {
        let mut app = live(&[&opts[..], &["--offline", "--locked", "-Fdemo/std"]].concat());
        app.data.as_mut().unwrap().view.report["selection"]["omitted"] = json!(["other"]);
        let screen = render(&mut app, 98, 25);
        click(&mut app, &screen, "Check workspace");
        let Some(Dialog::Consent(o)) = &app.dialog else {
            panic!()
        };
        assert_eq!(
            o.flags,
            ["--offline", "--locked", "-Fdemo/std", "--workspace"]
        );
        assert!(app.pending_consent.is_none() && app.worker.is_none());
    }
    let mut app = live(&["--workspace", "--exclude", "other"]);
    app.data.as_mut().unwrap().view.report["selection"]["omitted"] = json!(["other"]);
    assert!(!render(&mut app, 98, 25).contains("Check workspace"));
}

#[test]
fn clicks_require_a_matched_gesture_on_the_current_frame() {
    let mut app = live(&[]);
    let screen = render(&mut app, 90, 25);
    let at = locate(&screen, "Review working code");
    for invalid in [Drag(Left), Down(event::MouseButton::Right), Moved] {
        app.mouse(event_at(at, Down(Left)));
        app.mouse(event_at(at, invalid));
        assert!(!app.mouse(event_at(at, Up(Left))));
    }
    app.mouse(event_at(at, Down(Left)));
    assert!(!app.mouse(event_at((at.0 + 1, at.1), Up(Left))));
    app.mouse(event_at(at, Down(Left)));
    render(&mut app, 80, 22);
    assert!(!app.mouse(event_at(at, Up(Left))));
    assert!(app.dialog.is_none() && app.worker.is_none());
    let screen = render(&mut app, 90, 25);
    click(&mut app, &screen, "Review working code");
    assert!(matches!(&app.dialog,Some(Dialog::Consent(o)) if o.audit && !o.tests));
    let modal = render(&mut app, 90, 25);
    let behind = locate(&screen, "Tests…");
    app.mouse(event_at(behind, Down(Left)));
    assert!(!app.mouse(event_at(behind, Up(Left))));
    click(&mut app, &modal, "Esc cancel");
    let screen = render(&mut app, 90, 25);
    click(&mut app, &screen, "Tests…");
    assert!(matches!(&app.dialog,Some(Dialog::Consent(o)) if o.tests));
    assert!(app.worker.is_none());
}

#[test]
fn a_click_opens_a_diff_without_approving_an_edit() {
    let mut app = make(fixture(1));
    let screen = render(&mut app, 100, 30);
    click(&mut app, &screen, "Move later");
    assert_eq!(handle(app.selected()), "2");
    assert!(app.showing_change());
    let diff = render(&mut app, 100, 30);
    click(&mut app, &diff, "Esc Back");
    assert!(!app.showing_change());
    assert_eq!(handle(app.selected()), "2");
    assert!(app.worker.is_none() && app.dialog.is_none());
}
