//! A short trace in the file named above it. Other files and the full
//! compiler labels remain available in the source inspector.
use super::*;

// Lower ranks win when two spans share a line or the terminal is short.
fn annotation(c: &Value, p: &Value, head: &Value) -> Option<(u8, &'static str)> {
    let label = string(&p["label"]);
    if std::ptr::eq(p, head) {
        return Some((
            0,
            match string(&c["code"]) {
                _ if c["kind"] == "audit" => "",
                _ if p["macro_call"] == true => "Macro call",
                "E0382" => "Used after move",
                _ if label.starts_with("mutable borrow occurs") => "Needs exclusive access",
                _ if label.starts_with("immutable borrow occurs") => "Needs shared access",
                _ => "Error here",
            },
        ));
    }
    Some(match string(&p["role"]) {
        "origin" if label.contains("borrow occurs") => (1, "Borrow starts"),
        "origin" => (1, "Origin"),
        "move" if label.starts_with("move occurs because") => (3, "Owned value"),
        "move" => (1, "Moved here"),
        "last_use" => (2, "Later use"),
        "scope_end" => (2, "Dropped here"),
        "capture" => (1, "Captured here"),
        "await" => (2, "Await"),
        "bound" => (3, "Required here"),
        _ => return None,
    })
}

fn code(f: &mut Frame, mut area: Rect, y: u16, pin: &Value, highlight: Style, t: Theme) {
    // rustc columns count Unicode scalars, before expanding tabs and controls.
    let raw = string(&pin["text"]);
    let at = |col: &Value| {
        let index = col.as_u64().unwrap_or(1).saturating_sub(1) as usize;
        raw.char_indices().nth(index).map_or(raw.len(), |(i, _)| i)
    };
    let start = at(&pin["col"]);
    let end = if pin["end_line"].is_number() && pin["end_line"] != pin["line"] {
        raw.len()
    } else {
        at(&pin["end_col"]).max(start)
    };
    let spans = [
        (t.base, clean(&raw[..start])),
        (
            highlight.add_modifier(Modifier::UNDERLINED),
            clean(&raw[start..end]),
        ),
        (t.base, clean(&raw[end..])),
    ];
    let width = area.width as usize;
    let mut skip = span_width(&spans)
        .saturating_sub(width)
        .min(spans[0].1.width().saturating_sub(width / 3));
    if skip > 0 {
        line(f, area, y, "…", t.muted);
        area = split_x(area, 1).1;
        skip += 1;
    }
    paint(f, area, y, &spans, skip, None);
}

pub(super) fn draw(f: &mut Frame, r: Rect, c: &Value, t: Theme) -> u16 {
    let head = primary(c);
    let mut pins: Vec<_> = list(&c["pins"])
        .iter()
        .filter(|p| {
            p["file"] == head["file"] && p["file_only"] != true && !string(&p["text"]).is_empty()
        })
        .filter_map(|p| {
            let (rank, label) = annotation(c, p, head)?;
            Some((rank, p["line"].as_u64()?, label, p))
        })
        .collect();
    pins.sort_by_key(|row| row.0);
    let mut seen = std::collections::BTreeSet::new();
    pins.retain(|row| seen.insert(row.1));
    // An audit usually points to a single token. The adjacent lines can
    // show who owns the value, or how the function uses its argument.
    if c["kind"] == "audit" && pins.len() == 1 && r.height >= 3 {
        let line = pins[0].1;
        for p in list(&head["context"]) {
            if let Some(n) = p["line"].as_u64() {
                if n.abs_diff(line) == 1 && !string(&p["text"]).trim().is_empty() && seen.insert(n)
                {
                    pins.push((4, n, "", p));
                }
            }
        }
    }
    pins.truncate(usize::from(r.height.min(4)));
    pins.sort_by_key(|row| row.1);
    let digits = pins.last().map_or(0, |row| row.1.to_string().len());
    let (gutter, body) = split_x(r, digits as u16 + 2);
    for (i, &(rank, n, label, p)) in pins.iter().enumerate() {
        let y = i as u16;
        let error = rank == 0 && c["kind"] != "audit";
        let style = if error { t.alert } else { t.muted };
        line(f, gutter, y, &format!("{n:>digits$}"), style);
        let mut area = body;
        if !label.is_empty() && body.width >= label.width() as u16 + 26 {
            let (left, right) = split_x(body, body.width - label.width() as u16);
            line(f, right, y, label, style);
            area.width = left.width - 2;
        }
        if rank != 0 && c["kind"] == "audit" {
            line(f, area, y, string(&p["text"]), t.muted);
        } else {
            code(f, area, y, p, if error { t.alert } else { t.accent }, t);
        }
    }
    pins.len() as u16
}

#[test]
fn trace_prioritizes_the_conflict_and_its_file_in_tight_spaces() {
    use ratatui::backend::TestBackend;
    let prefix = format!("\t{}\u{1b}", "緑".repeat(32));
    let c = serde_json::json!({"pins":[
        {"file":"a","line":3,"role":"origin","text":"borrow();","label":"immutable borrow occurs here"},
        {"file":"a","line":4,"role":"move","text":"duplicate"},
        {"file":"a","line":4,"primary":true,"text":format!("{prefix}push();"),"col":35,"end_col":39,"label":"mutable borrow occurs here"},
        {"file":"b","line":5,"role":"last_use","text":"other file"}
    ]});
    for (w, h) in [(30, 1), (64, 3)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| {
            assert_eq!(draw(f, f.area(), &c, Theme::new()), h.min(2));
        })
        .unwrap();
        let cells = &term.backend().buffer().content;
        let marked: String = cells
            .iter()
            .filter(|cell| cell.modifier.contains(Modifier::UNDERLINED))
            .map(|cell| cell.symbol())
            .collect();
        assert_eq!(marked, "push");
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        assert!(!text.contains('\u{1b}'));
        if h > 1 {
            assert!(text.contains("Borrow starts"));
            assert!(text.contains("Needs exclusive access"));
        }
    }
}
