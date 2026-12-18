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
    let stride = if roomy {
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
        let top = (i * stride) as u16;
        app.pointer.add(
            Rect::new(b.x, b.y + top, b.width, y + 2 - top),
            Click::Finding(index),
        );
    }
}

// Compress only known, generic advisories. A specific project or validation
// warning must never be replaced by a less relevant canned explanation.
pub(super) fn risk(v: &Value) -> &str {
    let text = v["summary_warning"]
        .as_str()
        .or_else(|| v["advisory"].as_str())
        .unwrap_or_default();
    match text {
        summary::PRIVATE_SIGNATURE =>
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
            let name = if matrix.is_empty() { "Choice" } else { "Build" };
            let counter = format!("{name} {}/{}", at + 1, choices.len());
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
    let label = if label == "Review only" {
        "Manual review"
    } else {
        label
    };
    let locked = app.locked().is_some();
    let style = if locked { t.warn } else { t.permission(choice) };
    evidence.push((style, label.into()));
    let proof = detail::remark(choice);
    let status = if proof.is_empty() {
        choice["compiler_proof"]
            .as_str()
            .unwrap_or(string(&choice["proof"]))
    } else {
        &proof
    };
    if !status.is_empty() {
        evidence.push((t.base, format!(" · {status}")));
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
pub(super) fn initial_row(rows: &[Vec<Seg>], height: usize, patch: bool) -> usize {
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
            .unwrap_or("No verified fix. Press o for the original diagnostic.");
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
            lines.push("No patch recorded. Press e for evidence.".into());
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

pub(super) fn hints(app: &App) -> Vec<(&'static str, &'static str)> {
    let mut pairs = match app.cursor.pane {
        Pane::Findings => vec![("↑↓", "choose"), ("Enter", "inspect"), ("f", "filter")],
        Pane::Fixes => vec![
            (
                "↑↓",
                if app.report()["matrix"].is_object() {
                    "build"
                } else {
                    "choice"
                },
            ),
            (
                "Enter",
                if app.cursor.show_patch {
                    "scroll"
                } else {
                    "patch"
                },
            ),
        ],
        Pane::Source if app.selected().is_null() => vec![("o", "diagnostic"), ("c", "context")],
        Pane::Source => vec![("p", "patch"), ("c", "context")],
        Pane::Patch => vec![("s", "source"), ("c", "context")],
    };
    if !app.marks.is_empty() {
        pairs.push(("m", "marked"));
    }
    if app.apply_reason().is_none() {
        pairs.push((
            "a",
            if app.marks.is_empty() {
                "preview"
            } else {
                "preview marked"
            },
        ));
    } else if !app.selected().is_null() {
        pairs.extend([("e", "why"), ("y", "copy")]);
    }
    if app.matches().len() > 1 {
        pairs.push(("d", "compare"));
    }
    if app.report()["matrix"].is_object() {
        pairs.insert(0, ("M", "builds"));
    }
    if app.cursor.pane == Pane::Patch {
        pairs.push(("l", if app.split { "unified" } else { "side by side" }));
        pairs.push(("n", "next change"));
    }
    if app.cursor.pane == Pane::Fixes && app.cursor.show_patch {
        pairs.push(("s", "source"));
    }
    if app.apply_reason().is_none() {
        pairs.push(("e", "evidence"));
    }
    if app.cursor.pane != Pane::Findings {
        pairs.push(("f", "filter"));
    }
    pairs.push(if app.report()["tests"].is_object() {
        ("T", "tests")
    } else {
        ("t", "run tests")
    });
    pairs
}
