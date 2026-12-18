//! Review has exactly two tab stops. The list owns the finding and the
//! Inspector owns the view of its selected alternative. The selector, risk,
//! diff and action hint all read the same cursor, including while filtering.
use super::*;

pub(super) fn draw(f: &mut Frame, body: Rect, app: &mut App, t: Theme) {
    // Give two code columns the whole terminal when they cannot fit next
    // to the list. Leaving the patch restores the previous layout.
    let left_width = percent(body.width, 34).clamp(34, 50);
    let expand = app.split
        && app.cursor.pane != Pane::Findings
        && app.cursor.show_patch
        && body.width.saturating_sub(left_width) < 68;
    if body.width < 78 || app.cursor.zoom || expand {
        if app.cursor.pane == Pane::Findings {
            findings(f, body, app, t);
        } else {
            inspector(f, body, app, t, true);
        }
        return;
    }
    let (left, right) = split_x(body, left_width);
    findings(f, left, app, t);
    inspector(f, right, app, t, false);
}

fn headline(c: &Value) -> String {
    let title = string(&c["title"]);
    if c["kind"] == "audit" {
        return title
            .split_once(" · ")
            .map_or(title, |(_, action)| action)
            .to_owned();
    }
    format!("{}  {title}", string(&c["code"])).trim().to_owned()
}

// Keep the end of long paths (including line and column) visible. Use
// character widths so truncation also works on double-width file names.
fn locator(c: &Value, room: usize) -> String {
    let function = clean(string(&c["function"]));
    let path = clean(&location(primary(c)));
    if !function.is_empty() && path.width() + function.width() + 3 <= room {
        return format!("{function} · {path}");
    }
    if path.width() <= room {
        return path;
    }
    let mut start = path.len();
    let mut used = 1;
    for (i, ch) in path.char_indices().rev() {
        used += ch.width().unwrap_or_default();
        if used > room {
            break;
        }
        start = i;
    }
    format!("…{}", &path[start..])
}

fn findings(f: &mut Frame, r: Rect, app: &mut App, t: Theme) {
    let active = app.cursor.pane == Pane::Findings;
    let count = app.hits.len();
    let row = app.cursor.row;
    let mut title = format!("Findings · {} of {count}", row + 1);
    if title.width() + 6 > r.width as usize {
        title = format!("Findings · {}/{count}", row + 1);
    }
    if app.sort != Sort::Report && title.width() + app.sort.name().width() + 9 <= r.width as usize {
        title.push_str(&format!(" · {}", app.sort.name()));
    }
    let b = inside(f, r, &title, active, t);
    let roomy = count.saturating_mul(5) <= b.height as usize;
    // With room to spare, each finding also says what BorrowMap has for it.
    let outlook = count.saturating_mul(6) <= b.height as usize && app.locked().is_none();
    let stride = if outlook {
        6
    } else if roomy {
        5
    } else if count.saturating_mul(3) <= b.height as usize {
        3
    } else {
        2
    };
    let n = (b.height as usize / stride).max(1);
    if active {
        app.page = n.saturating_sub(1).max(1);
    }
    let room = b.width.saturating_sub(2) as usize;
    for (i, index) in window(count, row, n).enumerate() {
        let c = item(app.report(), app.hits[index].index);
        let selected = index == row;
        let marked = !app.marks.is_empty()
            && list(&c["fixes"])
                .iter()
                .filter_map(Target::from)
                .any(|p| app.marks.contains(&p));
        let lead = match (marked, selected) {
            (true, true) => "◆",
            (true, false) => "✓",
            (false, true) => "›",
            _ => " ",
        };
        let y = (i * stride) as u16;
        let (first, second) = if selected && active {
            (t.active, t.active.remove_modifier(Modifier::BOLD))
        } else if selected {
            (t.accent, t.base.add_modifier(Modifier::BOLD))
        } else {
            (t.title, t.base)
        };
        let mut y = y;
        let heading = clean(&headline(c));
        let function = clean(string(&c["function"]));
        if roomy && heading.width() > room {
            let (top, rest) = take_row(&heading, room);
            line(f, b, y, &format!("{lead} {top}"), first);
            y += 1;
            line(f, b, y, &format!("  {}", rest.trim_start()), first);
        } else {
            line(f, b, y, &format!("{lead} {heading}"), first);
        }
        let path = locator(c, room);
        if roomy && !function.is_empty() && !path.starts_with(&format!("{function} · ")) {
            y += 1;
            line(f, b, y, &format!("  {function}"), second);
        }
        line(f, b, y + 1, &format!("  {path}"), second);
        if outlook {
            let fixes = app.hits[index]
                .fixes
                .iter()
                .map(|i| &c["fixes"][*i])
                .collect::<Vec<_>>();
            let ready = fixes.iter().filter(|v| Target::from(v).is_some()).count();
            let hand = fixes.iter().any(|v| detail::by_hand(v));
            let stopped = fixes.iter().any(|v| actions::tests_block(&v["tests"]));
            let (style, text) = match ready {
                0 if hand => (t.warn, "  ! to do by hand".to_owned()),
                0 if stopped => (t.warn, "  ! no fix passes the tests".to_owned()),
                0 => (t.muted, "  no fix found".to_owned()),
                _ if c["kind"] == "audit" => (t.plus, "  ✓ ready to apply".to_owned()),
                1 => (t.plus, "  ✓ 1 fix ready".to_owned()),
                n => (t.plus, format!("  ✓ {n} fixes ready")),
            };
            // The selected row keeps one highlight. Its outlook stays calm.
            let style = if selected && active { second } else { style };
            line(f, b, y + 2, &text, style);
        }
    }
}

// Compress only known, generic advisories. A specific project or validation
// warning must never be replaced by a less relevant canned explanation.
fn risk(v: &Value) -> &str {
    let text = v["summary_warning"]
        .as_str()
        .or_else(|| v["advisory"].as_str())
        // The verdict line already says what the tests found.
        .filter(|text| {
            !actions::tests_block(&v["tests"]) || Some(*text) != v["tests_label"].as_str()
        })
        .unwrap_or_default();
    match text {
        "Private signature. A different method may be called, or unsafe code may require exclusive access. Review callers by hand." =>
            "May change which method runs.",
        "An implicit conversion, including From at a ? operator, may still allocate. Check the concrete types." =>
            "The conversion may still allocate.",
        "" if v["permission"] != "not-offered" => string(&v["cost"]),
        _ => text,
    }
}

fn selector(f: &mut Frame, b: Rect, app: &App, t: Theme) -> u16 {
    let choice = app.selected();
    if choice.is_null() {
        return 0;
    }
    let choices = app.matches();
    let many = choices.len() > 1;
    let focus = app.cursor.pane == Pane::Fixes;
    let mut used = 0;
    let id = handle(choice);
    let matrix = string(&choice["configuration"]);
    let audit = app.current()["kind"] == "audit";
    if many || !audit || !matrix.is_empty() {
        let mut spans = Vec::new();
        if many {
            let at = choices
                .iter()
                .position(|&i| i == app.cursor.fix)
                .unwrap_or_default();
            let name = if !matrix.is_empty() {
                "Build"
            } else if audit {
                "Option"
            } else {
                "Fix"
            };
            let counter = format!("{name} {} of {}", at + 1, choices.len());
            spans.push((
                if focus { t.active } else { t.accent },
                format!(" ‹ {counter} › "),
            ));
        }
        let title = if !matrix.is_empty() {
            matrix
        } else {
            string(&choice["title"])
        };
        spans.push((t.title, format!(" {title}")));
        paint(f, b, used, &spans, 0, None);
        used += 1;
    }
    let mut evidence = vec![];
    if !id.is_empty() {
        let id = if choice["number"].is_u64() {
            format!("#{id}")
        } else {
            id
        };
        let mark = if Target::from(choice).is_some_and(|p| app.marks.contains(&p)) {
            "✓ "
        } else {
            ""
        };
        evidence.push((t.title, format!("{mark}{id}  ")));
    }
    let label = detail::label(app, choice);
    let locked = app.locked().is_some();
    let style = if locked { t.warn } else { t.permission(choice) };
    evidence.push((style, label.into()));
    // The verdict in a glance: does it compile, and do the tests pass.
    let mut chips = vec![
        detail::compile_chip(choice),
        detail::test_chip(app.report(), choice),
    ];
    let needed = span_width(&evidence)
        + chips
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(_, text)| 3 + text.width())
            .sum::<usize>();
    if needed > b.width as usize && chips[0].0 == detail::Tone::Good && !chips[1].1.is_empty() {
        // In a narrow pane the tests outrank a tick that the label implies.
        chips.remove(0);
    }
    for (tone, text) in chips {
        if text.is_empty() {
            continue;
        }
        let style = match tone {
            detail::Tone::Good => t.plus,
            detail::Tone::Quiet => t.muted,
            detail::Tone::Warn => t.warn,
            detail::Tone::Bad => t.alert,
        };
        evidence.push((t.muted, " · ".to_owned()));
        evidence.push((style, text));
    }
    let warning = clean(risk(choice));
    let inline = !warning.is_empty()
        && !choice["summary_warning"].is_string()
        && !choice["advisory"].is_string()
        && span_width(&evidence) + 3 + warning.width() <= b.width as usize;
    if inline {
        evidence.push((t.muted, format!(" · {warning}")));
    }
    paint(f, b, used, &evidence, 0, None);
    used += 1;
    if !inline && !warning.is_empty() {
        let max = if b.height >= 8 { 2 } else { 1 };
        let style = if choice["summary_warning"].is_string() || choice["advisory"].is_string() {
            t.warn
        } else {
            t.muted
        };
        let lines = wrap_row(&warning, b.width as usize);
        for (i, row) in lines.iter().take(max).enumerate() {
            if i + 1 == max && lines.len() > max {
                line(f, b, used, &format!("{row}…"), style);
            } else {
                line(f, b, used, row, style);
            }
            used += 1;
        }
    }
    used
}

// In a short terminal a list of source spans can fill the whole view
// before the user sees the actual error. Anchor to rendered rows so
// wrapping, split changes and expanded context all keep the target visible.
fn initial_row(rows: &[Vec<Seg>], height: usize, patch: bool) -> usize {
    if rows.len() <= height {
        return 0;
    }
    let anchor = rows
        .iter()
        .position(|row| {
            if patch {
                row.iter().any(|(_, text)| text.starts_with(['-', '+']))
            } else {
                row.first().is_some_and(|(_, text)| text.starts_with('▶'))
            }
        })
        .unwrap_or_default();
    // Leave room for the new line or the compiler’s explanation.
    anchor.saturating_sub(height.saturating_sub(2))
}

fn inspector(f: &mut Frame, r: Rect, app: &mut App, t: Theme, alone: bool) {
    let patch = app.cursor.show_patch && !app.selected().is_null();
    let active = app.cursor.pane != Pane::Findings;
    let title = if patch {
        "Inspector · Patch"
    } else {
        "Inspector · Source"
    };
    let c = app.current();
    let mut title = title.to_owned();
    if alone {
        let detail = if c["kind"] == "audit" || string(&c["code"]).is_empty() {
            string(&c["function"])
        } else {
            string(&c["code"])
        };
        if !detail.is_empty() {
            title.push_str(&format!(" · {}", clean(detail)));
        }
    }
    let b = inside(f, r, &title, active, t);
    app.inspector_width = b.width;
    let mut y = selector(f, b, app, t);
    let c = app.current();
    if app.selected().is_null() {
        let guidance = c["guidance"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("No fix passed the compiler check. Press o for the full compiler message.");
        for l in wrap_row(&clean(guidance), b.width as usize).iter().take(2) {
            line(f, b, y, l, t.warn);
            y += 1;
        }
    }
    if !patch {
        let cause = string(&c["cause"]);
        if !cause.is_empty() && b.height > y + 4 {
            y += u16::from(b.height >= 14);
            for row in wrap_row(&clean(cause), b.width as usize).iter().take(3) {
                line(f, b, y, row, t.base);
                y += 1;
            }
        }
    }
    y += u16::from(b.height >= y + 8);
    let (_, area) = split_y(b, y);
    let (lines, flow, index) = if patch {
        let v = app.selected();
        let mut lines = detail::displayed_patch(app, b.width as usize);
        if !string(&v["error"]).is_empty() {
            lines.push(format!("! {}", string(&v["error"])));
        }
        if lines.is_empty() {
            lines.push("No patch recorded. Press e to see why.".into());
        }
        (lines, Flow::Diff, 3)
    } else {
        (detail::source(c, app.context), Flow::Source, 2)
    };
    if active {
        app.page = area.height.saturating_sub(1).max(1) as usize;
    }
    // Clamp only the viewport. A temporary resize or full-screen view
    // must not erase the user's position in either document.
    if area.is_empty() {
        return;
    }
    let display = layout(
        &lines,
        area.width as usize,
        Mode {
            wrap: app.wrap,
            flow,
        },
        t,
    );
    let mut pos = app.cursor.scroll[index]
        .unwrap_or_else(|| initial_row(&display.0, area.height as usize, patch));
    let mut x = app.cursor.x[index];
    draw_rows(f, area, t, display, (&mut pos, &mut x));
    app.viewport = (pos, x);
}

/// The Enter action leads, because Enter is the way forward. Then the two
/// keys that answer "what is this" and "is it tested". The rest fit if they can.
pub(super) fn hints(app: &App) -> Vec<(&'static str, &'static str)> {
    let fix = !app.selected().is_null();
    let can = app.apply_reason().is_none();
    let marked = !app.marks.is_empty();
    let matrix = app.report()["matrix"].is_object();
    let forward = if !fix {
        "compiler message"
    } else if can && marked {
        "apply marked"
    } else if can && app.current()["kind"] == "audit" {
        "apply this change"
    } else if can {
        "apply this fix"
    } else {
        "what to do"
    };
    let mut pairs = match app.cursor.pane {
        Pane::Findings => vec![("↑↓", "choose"), ("Enter", "open")],
        Pane::Fixes => vec![
            (
                "Enter",
                if app.cursor.show_patch {
                    forward
                } else {
                    "see the fix"
                },
            ),
            ("↑↓", if matrix { "build" } else { "other fixes" }),
        ],
        Pane::Source if !fix => vec![("Enter", forward), ("↑↓", "scroll")],
        Pane::Source => vec![("Enter", "see the fix"), ("↑↓", "scroll")],
        Pane::Patch => vec![("Enter", forward), ("↑↓", "scroll")],
    };
    if fix {
        pairs.push(("e", "explain"));
    }
    if marked && can && app.cursor.pane == Pane::Findings {
        // Enter opens a finding here, so the marked set needs its own key.
        pairs.push(("a", "apply marked"));
    }
    pairs.push(("t", "tests"));
    if marked {
        pairs.push(("m", "marked"));
    }
    if fix && !can && app.locked().is_none() {
        pairs.push(("y", "copy"));
    }
    if app.matches().len() > 1 {
        pairs.push(("d", "compare"));
    }
    if matrix {
        pairs.push(("M", "builds"));
    }
    if app.cursor.pane == Pane::Patch {
        pairs.push(("l", if app.split { "unified" } else { "side by side" }));
        pairs.push(("n", "next change"));
    }
    if app.cursor.pane != Pane::Findings {
        pairs.push(("c", "context"));
        pairs.push((
            if app.cursor.show_patch { "s" } else { "p" },
            if app.cursor.show_patch {
                "source"
            } else {
                "patch"
            },
        ));
    }
    // A short list needs no filter. The key still works.
    if app.hits.len() > 8 || !app.query.is_empty() {
        pairs.push(("f", "filter"));
    }
    pairs
}
