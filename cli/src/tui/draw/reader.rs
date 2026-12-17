use super::*;
use crate::{
    guide::{book, VERSION},
    tui::guide::{Mode as View, Reader},
};

pub(super) fn draw(f: &mut Frame, r: &mut Reader, t: Theme) {
    let area = f.area();
    let w = area.width.min(100);
    let frame = Rect::new(area.x + (area.width - w) / 2, area.y, w, area.height);
    let topics = book();
    let selected = &topics[r.topic];
    let compact = w < 74;
    let title = format!("BorrowMap {VERSION} · Guide");
    let b = inside(f, frame, &title, true, t);
    let (main, foot) = split_y(b, b.height.saturating_sub(2));
    let (heading, main) = split_y(main, 2);
    let width = main.width as usize;
    let height = main.height as usize;
    r.page = height.saturating_sub(1).max(1);
    let mut controls = vec![];
    let mut more = String::new();
    match r.mode {
        View::Contents => {
            line(f, heading, 0, "Contents", t.title);
            for (row, i) in window(topics.len(), r.cursor, height).enumerate() {
                let item = &topics[i];
                let lead = if item.sub { "  " } else { "" };
                let selected = if i == r.cursor { "›" } else { " " };
                let style = if i == r.cursor {
                    t.active
                } else if item.sub {
                    t.base
                } else {
                    t.title
                };
                line(
                    f,
                    main,
                    row as u16,
                    &format!("{selected} {lead}{}", item.title),
                    style,
                );
            }
            controls.extend([
                ("↑↓", "choose"),
                ("Enter", "open"),
                ("Esc", "back"),
                ("F", "search"),
            ]);
        }
        View::Search => {
            let query = clean(&r.query);
            let start = query
                .char_indices()
                .rev()
                .nth(width.saturating_sub(5) / 2)
                .map_or(0, |(at, _)| at);
            let query = if query.width() + 4 > width {
                &query[start..]
            } else {
                &query
            };
            line(f, heading, 0, &format!("/ {query}▏"), t.accent);
            if r.results.is_empty() {
                line(
                    f,
                    main,
                    0,
                    if r.query.trim().is_empty() {
                        "Search all chapters and Cargo help."
                    } else {
                        "No matches. Try a command or error code."
                    },
                    t.muted,
                );
            } else {
                let per = (height / 2).max(1);
                r.page = per;
                let needle = r.query.trim().to_lowercase();
                for (n, i) in window(r.results.len(), r.cursor, per).enumerate() {
                    let result = r.results[i];
                    let label = &topics[result.topic].title;
                    let active = i == r.cursor;
                    let marker = if active { "›" } else { " " };
                    line(
                        f,
                        main,
                        (n * 2) as u16,
                        &format!("{marker} {label}"),
                        if active { t.active } else { t.title },
                    );
                    let snippet = if result.block.is_none() {
                        "Chapter title".to_owned()
                    } else {
                        // A help block can contain many unrelated flags.
                        // Preview only the matching line, without the wide
                        // column padding from the plain Cargo help page.
                        let block = result.text();
                        let source = block
                            .lines()
                            .find(|s| s.to_lowercase().contains(&needle))
                            .unwrap_or(block);
                        let text = clean(&source.split_whitespace().collect::<Vec<_>>().join(" "));
                        // A Unicode case fold can change the number of bytes.
                        // Never slice the source at a byte offset in the fold.
                        let lower = text.to_lowercase();
                        let start = lower
                            .find(&needle)
                            .map_or(0, |p| lower[..p].chars().count().saturating_sub(width / 4));
                        format!(
                            "{}{}",
                            if start > 0 { "…" } else { "" },
                            text.chars().skip(start).collect::<String>()
                        )
                    };
                    line(
                        f,
                        main,
                        (n * 2 + 1) as u16,
                        &format!("  {snippet}"),
                        t.muted,
                    );
                }
                more = format!("{} of {} matches", r.cursor + 1, r.results.len());
            }
            controls.extend([
                ("Enter", "open"),
                ("Esc", "back"),
                ("↑↓", "choose"),
                ("Ctrl+U", "clear"),
            ]);
        }
        View::Read => {
            line(f, heading, 0, &selected.title, t.title);
            let mut rows = Vec::new();
            for (i, b) in selected.blocks.iter().enumerate() {
                let marked = r.current.is_some_and(|j| r.results[j].block == Some(i));
                let needle = marked.then(|| r.query.trim().to_lowercase());
                let start = rows.len();
                let mut first = None;
                for s in b.text.lines() {
                    let safe = clean(s);
                    let at = needle.as_ref().and_then(|n| {
                        let lower = safe.to_lowercase();
                        lower.find(n).map(|p| lower[..p].chars().count())
                    });
                    let mut rest = safe.as_str();
                    loop {
                        let (part, tail) = take_row(rest, width.max(4));
                        // Use the original row, including wrap whitespace.
                        // A match can span more than one visual line.
                        let hit = at.is_some_and(|pos| {
                            let skipped = safe[..safe.len() - rest.len()].chars().count();
                            (skipped..skipped + part.chars().count()).contains(&pos)
                        });
                        let style = if hit {
                            first.get_or_insert(rows.len());
                            t.accent
                        } else if b.code && !selected.reference {
                            t.plus
                        } else {
                            t.base
                        };
                        rows.push((part.to_owned(), style));
                        if tail.is_empty() {
                            break;
                        }
                        rest = tail;
                    }
                }
                if r.jump == Some(i) {
                    r.offset = first.unwrap_or(start);
                    r.jump = None;
                }
                rows.push((String::new(), t.base));
            }
            let total = rows.len().saturating_sub(1);
            r.offset = r.offset.min(total.saturating_sub(height));
            for (y, (text, style)) in rows.iter().skip(r.offset).take(height).enumerate() {
                line(f, main, y as u16, text, *style);
            }
            if !r.notice.is_empty() {
                more = r.notice.clone();
            } else if let Some(i) = r.current {
                more = format!("Match {}/{} · n next · N previous", i + 1, r.results.len());
            } else {
                let position = if total > height {
                    format!(
                        " · {}–{} of {total}",
                        r.offset + 1,
                        (r.offset + height).min(total)
                    )
                } else {
                    String::new()
                };
                more = if compact {
                    format!("↑↓ scroll · ←→ topics{position}")
                } else {
                    format!(
                        "↑↓ scroll   ←→ topic {} of {}{position}",
                        r.topic + 1,
                        topics.len()
                    )
                };
            }
            if compact {
                controls.extend([
                    ("Tab", "list"),
                    ("F", "find"),
                    ("b", "HTML"),
                    ("Esc", "back"),
                ]);
            } else {
                controls.extend([
                    ("Tab", "contents"),
                    ("F", "search"),
                    ("b", "browser"),
                    ("Esc", "back"),
                ]);
            }
        }
    }
    line(
        f,
        foot,
        0,
        &more,
        if r.notice.is_empty() { t.muted } else { t.warn },
    );
    paint(
        f,
        foot,
        1,
        &keys(fit(&controls, width, t), t, false),
        0,
        None,
    );
}
