//! One decision per screen. All data comes from the same snapshot as the
//! inspector. Reuse its diffs, dialogs, job progress and write permissions.
use super::*;

pub(super) fn draw(f: &mut Frame, area: Rect, app: &mut App, t: Theme) {
    let width = area.width.saturating_sub(4).min(100);
    let frame = Rect::new((area.width - width) / 2, 0, width, area.height);
    let roomy = frame.height >= 17;
    let (top, rest) = split_y(frame, if roomy { 3 } else { 1 });
    let (body, bottom) = split_y(rest, rest.height - if roomy { 3 } else { 2 });
    header(f, top, app, t);
    if roomy {
        let bar = "─".repeat(width as usize);
        line(f, top, 1, &bar, t.muted);
        line(f, bottom, 1, &bar, t.muted);
    }
    let footer = split_y(bottom, bottom.height - 1).1;
    let mut count = 0;
    app.page = 1;
    if let Some(change) = app.consumed {
        finished(f, body, change, t);
    } else if app.clean_build() {
        clean_result(f, body, app, t);
    } else if app.showing_change() {
        patch(f, body, app, t);
    } else {
        let rows = app.suggestions();
        count = rows.len();
        choices(f, body, app, t, &rows);
    }
    if app.worker.is_some() {
        footer_rows(f, footer, app, t);
    } else {
        if !app.note.is_empty() {
            line(f, bottom, 0, &app.note, t.warn);
        } else if width < 72 {
            let mut nav = vec![];
            if count > 1 {
                nav.push(("↑↓", "Pick"));
            }
            nav.extend([("Tab", "Details"), ("L", "Keys"), ("q", "Quit")]);
            paint(
                f,
                bottom,
                0,
                &keys(fit(&nav, width as usize, t), t, true),
                0,
                None,
            );
        }
        actions_row(f, footer, app, t, count);
    }
}

fn header(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let mut left = vec![
        (t.accent, "BorrowMap".into()),
        (t.title, format!("  {}", cut(&app.project, 24))),
    ];
    let selection = &app.report()["selection"];
    let scope = match selection["profile"].as_str() {
        Some(profile) => format!("Profile {profile} · {}", string(&selection["features"])),
        None if list(&selection["selected"]).len() == 1
            && list(&selection["targets"]).is_empty() =>
        {
            string(&selection["features"]).to_string()
        }
        _ => app.scope.clone(),
    };
    let (style, right) = if app.worker.is_some() {
        (status_style(app, t), status(app))
    } else if app.report()["application"].is_object() {
        (
            t.warn,
            if app.report()["application"]["state"] == "stale" {
                "Read only · out of date".to_owned()
            } else {
                "Read only".to_owned()
            },
        )
    } else if app.watch.is_some() {
        (status_style(app, t), status(app))
    } else if let Some(issue) = detail::test_warning(app.report()) {
        let issue = format!("Baseline · {issue}");
        if app.query.is_empty()
            && scope.width() + issue.width() + span_width(&left) + 6 <= r.width as usize
        {
            left.push((t.muted, format!("   {scope}")));
        }
        (t.warn, issue)
    } else if app.saved {
        (
            t.muted,
            if r.width < 65 {
                "Saved report".into()
            } else {
                status(app)
            },
        )
    } else if !app.query.is_empty() {
        (t.warn, app.query.clone())
    } else {
        (t.muted, scope)
    };
    // Keep filters visible even on saved, watched and read-only reports.
    let (style, right) = if app.query.is_empty() {
        (style, right)
    } else {
        (t.warn, format!("Filtered · {right}"))
    };
    let w = clean(&right)
        .width()
        .min((r.width as usize).saturating_sub(18)) as u16;
    let (lhs, rhs) = split_x(r, r.width - w);
    paint(f, split_x(lhs, lhs.width - 2).0, 0, &left, 0, None);
    line(f, rhs, 0, &right, style);
}

fn clean_result(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let mut y = r.height.saturating_sub(9) / 3;
    line(f, r, y, "✓  Build passed", t.ok);
    line(f, r, y + 1, "No borrow errors in this build", t.title);
    y += if r.height >= 10 { 3 } else { 2 };
    let report = app.report();
    let mut lines = detail::gaps(report, true);
    if let Some(hint) = list(&report["selection"]["hints"]).first() {
        lines.push(detail::kv("Try", string(hint)));
    }
    if let Some(summary) = report["tests"]["summary"].as_str() {
        lines.push(detail::kv("Tests", summary));
    }
    if !lines.is_empty() {
        let display = layout(&lines, r.width as usize, PROSE, t).0;
        for row in display.iter().take(r.height.saturating_sub(y + 2) as usize) {
            paint(f, r, y, row, 0, None);
            y += 1;
        }
        y += u16::from(y + 3 < r.height);
    }
    for row in wrap_row(
        "Review working code for unnecessary copies and overly strict signatures.",
        r.width as usize,
    ) {
        line(f, r, y, &row, t.base);
        y += 1;
    }
    if y + 1 < r.height {
        line(
            f,
            r,
            y + 1,
            "Trials use a private copy. Cargo can run build scripts.",
            t.muted,
        );
    }
}

fn finished(f: &mut Frame, r: Rect, change: job::Change, t: Theme) {
    let y = r.height.saturating_sub(4) / 3;
    let (title, next) = match change {
        job::Change::Applied => (
            "✓  Applied",
            "Review the edit with git diff or preview undo with u.",
        ),
        job::Change::Undone => ("✓  Undone", "Restored the files from the last apply."),
    };
    line(f, r, y, title, t.ok);
    for (i, row) in wrap_row(next, r.width as usize).iter().enumerate() {
        line(f, r, y + 2 + i as u16, row, t.base);
    }
}

fn choices(f: &mut Frame, r: Rect, app: &mut App, t: Theme, rows: &[(usize, usize)]) {
    let c = app.current();
    let audit = c["kind"] == "audit";
    let count = rows.len();
    let at = app.position(rows);
    let roomy = r.height >= 14;
    let mut y = r.height.saturating_sub(19) / 3;
    let mut caption = vec![];
    if audit {
        caption.push((t.accent, "Audit  ".into()));
    } else if !string(&c["code"]).is_empty() {
        caption.push((t.alert, format!("{}  ", string(&c["code"]))));
    }
    if !audit && app.hits.len() > 1 {
        caption.push((
            t.accent,
            format!("← {} of {} →   ", app.cursor.row + 1, app.hits.len()),
        ));
    }
    caption.push((t.muted, location(primary(c))));
    paint(f, r, y, &caption, 0, None);
    if audit && span_width(&caption) + 12 <= r.width as usize && app.worker.is_none() {
        paint(
            f,
            split_x(r, r.width - 8).1,
            y,
            &keys(&[("x", "Check…")], t, true),
            0,
            None,
        );
    }
    y += 1;
    let heading = summary::headline(c);
    for row in wrap_row(&heading, r.width as usize)
        .iter()
        .take(if roomy { 2 } else { 1 })
    {
        line(f, r, y, row, t.title);
        y += 1;
    }
    if roomy {
        let why = summary::why(c);
        if !why.is_empty() && why != heading {
            for row in wrap_row(&why, r.width as usize).iter().take(2) {
                line(f, r, y, row, t.base);
                y += 1;
            }
        }
        y += 1;
    }
    let space = split_y(r, y).1;
    let keep = if count >= 3 && space.height >= 8 {
        7
    } else if roomy {
        6
    } else {
        4
    };
    let pins = space.height.saturating_sub(keep);
    y += snippet::draw(f, split_y(space, pins).0, c, t);
    y += u16::from(roomy);
    if rows.is_empty() {
        line(f, r, y, "No verified change", t.warn);
        let hint = c["guidance"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Read the compiler diagnostic for details.");
        for (i, row) in wrap_row(&clean(hint), r.width as usize).iter().enumerate() {
            line(f, r, y + 1 + i as u16, row, t.base);
        }
        return;
    }
    let stride = if r.height.saturating_sub(y + 1) as usize >= count.min(3) * 3 && roomy {
        3
    } else {
        2
    };
    let visible = (r.height.saturating_sub(y + 1) as usize / stride).max(1);
    let label = if visible < count {
        format!("Change {} of {count}", at + 1)
    } else if count == 1 && app.selected()["check"] != "ok" {
        "No verified change".to_owned()
    } else if app.selected()["check"] != "ok" {
        format!("Attempt {} of {count}", at + 1)
    } else {
        let verified = rows.iter().all(|&(row, fix)| {
            let v = &item(app.report(), app.hits[row].index)["fixes"][fix];
            compiler(v) == "rustc ok" && v["remaining"] == 0 && v["batch"] == 1
        });
        match (count, verified) {
            (1, true) => "1 change compiles".to_owned(),
            (1, false) => "1 change".to_owned(),
            (_, true) => format!("{count} changes compile"),
            (_, false) => format!("{count} changes"),
        }
    };
    let tested = app.report()["tests"].is_object();
    let proof = if tested {
        "Test results"
    } else {
        "Tests not run"
    };
    let width = r.width as usize;
    line(f, r, y, &label, t.muted);
    if width >= proof.len() + label.width() + 2 {
        line(
            f,
            split_x(r, r.width - proof.len() as u16).1,
            y,
            proof,
            t.muted,
        );
    }
    y += 1;
    for pos in window(count, at, visible) {
        let (row, fix) = rows[pos];
        let case = item(app.report(), app.hits[row].index);
        let v = &case["fixes"][fix];
        choice(f, split_y(r, y).1, t, case, v, pos == at);
        y += stride as u16;
    }
    app.page = visible.saturating_sub(1).max(1);
}

// A trial that compiled can still be manual-only or blocked by tests.
fn verdict(v: &Value, t: Theme) -> (Style, String) {
    let proof = summary::outcome(v);
    if actions::tests_block(&v["tests"]) || v["check"] != "ok" {
        return (
            t.alert,
            if proof.is_empty() {
                "Blocked".into()
            } else {
                proof
            },
        );
    }
    if Target::from(v).is_none() {
        let label = if proof.is_empty() {
            "Manual only".into()
        } else {
            format!("Manual only · {proof}")
        };
        return (t.warn, label);
    }
    if !proof.is_empty() {
        let style = if v["tests_verdict"] == "passed" {
            t.ok
        } else {
            t.warn
        };
        return (style, proof);
    }
    if actions::permission(v) == "read-first" {
        (t.warn, "Review risk".into())
    } else {
        (t.muted, "View diff".into())
    }
}

fn choice(f: &mut Frame, r: Rect, t: Theme, c: &Value, v: &Value, on: bool) {
    let (tone, badge) = verdict(v, t);
    let title = summary::title(c, v);
    let cost = summary::tradeoff(v);
    let mark = if on { "› " } else { "  " };
    let (highlight, sub) = if t.accent.fg.is_some() {
        let bg = t.base.bg(Color::Indexed(23));
        (
            bg.fg(Color::White).add_modifier(Modifier::BOLD),
            bg.fg(Color::Gray),
        )
    } else {
        (t.active, t.active.remove_modifier(Modifier::BOLD))
    };
    let style = if on { highlight } else { t.title };
    let below = if on { sub } else { t.muted };
    let badge_style = if on { highlight } else { tone };
    let room = r.width as usize;
    let side = room.saturating_sub(badge.width() + 4);
    if side >= title.width().min(30) {
        let row = [
            (style, format!("{mark}{}  ", detail::pad(&title, side))),
            (badge_style, badge),
        ];
        paint(f, r, 0, &row, 0, Some(style));
        paint(f, r, 1, &[(below, format!("  {cost}"))], 0, Some(below));
    } else {
        paint(
            f,
            r,
            0,
            &[(style, format!("{mark}{title}"))],
            0,
            Some(style),
        );
        paint(
            f,
            r,
            1,
            &[
                (badge_style, format!("  {badge}")),
                (below, format!(" · {cost}")),
            ],
            0,
            Some(below),
        );
    }
}

fn compiler(v: &Value) -> &str {
    v["compiler_proof"].as_str().unwrap_or(string(&v["proof"]))
}

fn patch(f: &mut Frame, r: Rect, app: &mut App, t: Theme) {
    let v = app.selected();
    let mut y = 0;
    line(f, r, y, &summary::title(app.current(), v), t.title);
    y += 1;
    let (tone, label) = if app.locked().is_some() {
        (t.warn, "Read only")
    } else if actions::tests_block(&v["tests"]) {
        (t.alert, "Blocked")
    } else if v["check"] != "ok" {
        (t.alert, "Not offered")
    } else if Target::from(v).is_none() {
        (t.warn, "Manual only")
    } else if actions::permission(v) == "read-first" {
        (t.warn, "Review risk")
    } else {
        (t.plus, "Can apply")
    };
    let proof = summary::outcome(v);
    let status = if proof.is_empty() {
        "Tests not run"
    } else {
        &proof
    };
    let compiler = compiler(v);
    let status = if compiler.is_empty() || compiler == "rustc ok" {
        status.to_owned()
    } else {
        format!("{compiler} · {status}")
    };
    paint(
        f,
        r,
        y,
        &[(tone, label.into()), (t.base, format!(" · {status}"))],
        0,
        None,
    );
    y += 1;
    if let Some(name) = v["tests"]["new_failure_details"][0]["name"].as_str() {
        line(f, r, y, &format!("Failed · {name}"), t.alert);
        y += 1;
    }
    let risk = if actions::tests_block(&v["tests"]) {
        String::new()
    } else if v["advisory"] == summary::PRIVATE_SIGNATURE {
        "Check callers by hand. Method selection or unsafe code can depend on exclusive access."
            .to_owned()
    } else {
        clean(review::risk(v))
    };
    if !risk.is_empty() {
        let style = if v["summary_warning"].is_string() || v["advisory"].is_string() {
            t.warn
        } else {
            t.muted
        };
        let lines = wrap_row(&risk, r.width as usize);
        let budget = if r.height >= 14 { 3 } else { 1 };
        for (i, row) in lines.iter().take(budget).enumerate() {
            if i + 1 == budget && lines.len() > budget {
                line(f, r, y, &format!("{row}…"), style);
            } else {
                line(f, r, y, row, style);
            }
            y += 1;
        }
    }
    let area = split_y(r, y + u16::from(r.height >= 14)).1;
    let mut lines = detail::displayed_patch(app, area.width as usize);
    if lines.is_empty() {
        lines.push("No diff recorded. Press e for evidence.".into());
    }
    let mode = Mode {
        wrap: app.wrap,
        flow: Flow::Diff,
    };
    let display = layout(&lines, area.width as usize, mode, t);
    let mut pos = app.cursor.scroll[3]
        .unwrap_or_else(|| review::initial_row(&display.0, area.height as usize, true));
    let mut x = app.cursor.x[3];
    draw_rows(f, area, t, display, (&mut pos, &mut x));
    app.page = area.height.saturating_sub(1).max(1) as usize;
    app.viewport = (pos, x);
    app.inspector_width = area.width;
}

fn actions_row(f: &mut Frame, r: Rect, app: &App, t: Theme, count: usize) {
    let small = r.width < 72;
    let mut rest = vec![];
    let main = if let Some(change) = app.consumed {
        if change == job::Change::Applied {
            rest.push(("u", "Undo…"));
        }
        ("Enter", "Check again")
    } else if app.clean_build() {
        ("Enter", "Review working code")
    } else if app.showing_change() {
        rest.push(("Esc", "Back"));
        if app.apply_reason().is_none() {
            ("a", "Preview apply")
        } else {
            rest.push(("y", "Copy"));
            ("e", "Evidence")
        }
    } else if app.selected().is_null() {
        ("Enter", "Diagnostic")
    } else {
        ("Enter", "View change")
    };
    let test = if app.report()["tests"].is_object() {
        ("T", "Results")
    } else if app.saved {
        ("t", "Test…")
    } else if count > 1 && r.width >= 82 {
        ("t", "Test changes…")
    } else {
        ("t", "Test…")
    };
    if !app.hits.is_empty() && app.consumed.is_none() {
        rest.push(test);
        if count > 1 && !small {
            rest.push(("↑↓", "Choose"));
        }
    }
    if !small {
        rest.extend([("Tab", "Details"), ("L", "Keys"), ("q", "Quit")]);
    }
    let caption = format!(" {}  {} ", main.0, main.1);
    let (button, more) = split_x(r, caption.width() as u16);
    line(f, button, 0, &caption, t.active);
    let more = split_x(more, 2).1;
    paint(
        f,
        more,
        0,
        &keys(fit(&rest, more.width as usize, t), t, false),
        0,
        None,
    );
}
