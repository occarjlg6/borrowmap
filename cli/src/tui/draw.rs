//! One idea per screen. A result says what happened and offers the next step
//! as a menu. A list shows a title and one quiet line per row. Details stay
//! one key away, and every dialog is sized to what it has to say.
mod reader;
use super::*;
use detail::{COLUMN, DIM, SEP};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Padding, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

type Seg = (Style, String);

/// How a block of rows is read. Source rows carry a gutter and diff rows a
/// sign. Everything else is prose.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Text,
    Source,
    Diff,
}
#[derive(Clone, Copy)]
struct Mode {
    wrap: bool,
    flow: Flow,
}
const PROSE: Mode = Mode {
    wrap: true,
    flow: Flow::Text,
};

#[derive(Clone, Copy)]
struct Theme {
    accent: Style,
    muted: Style,
    title: Style,
    plus: Style,
    minus: Style,
    alert: Style,
    warn: Style,
    ok: Style,
    active: Style,
    base: Style,
}
impl Theme {
    fn new() -> Self {
        let color = std::env::var_os("NO_COLOR").is_none();
        let base = Style::default();
        let bold = base.add_modifier(Modifier::BOLD);
        let fg = |c| if color { base.fg(c) } else { base };
        let accent = fg(Color::Cyan).add_modifier(Modifier::BOLD);
        Self {
            accent,
            muted: base.add_modifier(Modifier::DIM),
            title: bold,
            plus: fg(Color::Green),
            // Without color a removed line still has to differ from an added one.
            minus: if color { fg(Color::Red) } else { bold },
            alert: fg(Color::Red).add_modifier(Modifier::BOLD),
            warn: fg(Color::Yellow),
            ok: fg(Color::Green).add_modifier(Modifier::BOLD),
            base,
            active: accent.add_modifier(Modifier::REVERSED),
        }
    }
    fn permission(self, f: &Value) -> Style {
        match string(&f["permission"]) {
            "can-apply" => self.plus,
            "read-first" => self.warn,
            "review-only" => self.minus,
            _ => self.muted,
        }
    }
    fn style(self, s: &str, flow: Flow) -> Style {
        let diff = flow == Flow::Diff;
        if s.starts_with('!') {
            self.warn
        } else if s.starts_with('✓') {
            self.ok
        } else if s.starts_with("@@") {
            self.muted
        } else if diff && (s.starts_with("--- ") || s.starts_with("+++ ")) {
            self.title
        } else if s.starts_with('-') && !s.starts_with("---") {
            self.minus
        } else if s.starts_with('+') && !s.starts_with("+++") {
            self.plus
        } else if s.starts_with('›') {
            self.accent
        } else {
            self.base
        }
    }
}

fn line(f: &mut Frame, r: Rect, y: u16, text: &str, style: Style) {
    if y >= r.height || r.width == 0 {
        return;
    }
    let safe = clean(text);
    let shown = cut(&safe, r.width as usize);
    f.render_widget(
        Paragraph::new(shown).style(style),
        Rect::new(r.x, r.y + y, r.width, 1),
    );
}
fn span_width(row: &[Seg]) -> usize {
    row.iter().map(|(_, s)| s.width()).sum()
}
/// Draw styled pieces on one row. `x` scrolls sideways and a clipped row ends
/// in an ellipsis. `fill` also styles the empty cells of the row.
fn paint(f: &mut Frame, r: Rect, y: u16, row: &[Seg], x: usize, fill: Option<Style>) {
    if y >= r.height || r.width == 0 {
        return;
    }
    let width = r.width as usize;
    let safe: Vec<Seg> = row.iter().map(|(s, text)| (*s, clean(text))).collect();
    let clipped = span_width(&safe).saturating_sub(x) > width;
    let limit = width - usize::from(clipped);
    let mut spans = vec![];
    let (mut pos, mut used) = (0, 0);
    let mut last = fill.unwrap_or_default();
    for (style, text) in &safe {
        let mut shown = String::new();
        let mut full = false;
        for c in text.chars() {
            let w = c.width().unwrap_or_default();
            if pos < x {
                pos += w;
            } else if used + w > limit {
                full = true;
                break;
            } else {
                shown.push(c);
                used += w;
            }
        }
        if !shown.is_empty() {
            last = *style;
            spans.push(Span::styled(shown, *style));
        }
        if full {
            break;
        }
    }
    if clipped {
        spans.push(Span::styled("…", last));
    }
    let mut row = Paragraph::new(Line::from(spans));
    if let Some(style) = fill {
        row = row.style(style);
    }
    f.render_widget(row, Rect::new(r.x, r.y + y, r.width, 1));
}
/// A rounded box with one empty column on each side of its content.
fn inside(f: &mut Frame, r: Rect, title: &str, focus: bool, t: Theme) -> Rect {
    let mut b = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if focus { t.accent } else { t.muted })
        .padding(Padding::horizontal(1));
    if !title.is_empty() {
        b = b.title(Line::from(Span::styled(
            format!(" {}{} ", if focus { "▸ " } else { "" }, clean(title)),
            if focus { t.accent } else { t.title },
        )));
    }
    let inner = b.inner(r);
    f.render_widget(b, r);
    inner
}
fn percent(value: u16, share: u16) -> u16 {
    (u32::from(value) * u32::from(share) / 100) as u16
}
fn split_x(r: Rect, w: u16) -> (Rect, Rect) {
    let w = w.min(r.width);
    (
        Rect::new(r.x, r.y, w, r.height),
        Rect::new(r.x + w, r.y, r.width - w, r.height),
    )
}
fn split_y(r: Rect, h: u16) -> (Rect, Rect) {
    let h = h.min(r.height);
    (
        Rect::new(r.x, r.y, r.width, h),
        Rect::new(r.x, r.y + h, r.width, r.height - h),
    )
}
fn window(len: usize, at: usize, n: usize) -> std::ops::Range<usize> {
    let start = at.saturating_sub(n / 2).min(len.saturating_sub(n));
    start..(start + n).min(len)
}
/// The part of `s` that fits in `width`, broken at a space when one is near,
/// and what is left for the next row.
fn take_row(s: &str, width: usize) -> (&str, &str) {
    let (mut used, mut end, mut word) = (0, 0, 0);
    for (i, c) in s.char_indices() {
        used += c.width().unwrap_or_default();
        if used > width {
            end = i;
            break;
        }
        if c == ' ' && used > width / 2 {
            word = i;
        }
    }
    if end == 0 {
        return (s, "");
    }
    let point = if word > 0 { word } else { end };
    (&s[..point], s[point..].trim_start())
}
/// The width of the sign and both line numbers in a numbered diff row.
const HANG: &str = "           ";
/// Like `wrap_row` for a numbered diff row. Later rows start under the code.
fn wrap_diff(s: &str, width: usize) -> Vec<String> {
    let gutter = HANG.len();
    let numbered = s.len() > gutter
        && matches!(s.as_bytes()[0], b' ' | b'+' | b'-')
        && s.as_bytes()[1..gutter]
            .iter()
            .all(|b| *b == b' ' || b.is_ascii_digit())
        && s.as_bytes()[1..gutter].iter().any(u8::is_ascii_digit);
    if !numbered || width < gutter + 12 {
        return wrap_row(s, width);
    }
    let (head, mut rest) = take_row(s, width);
    let mut rows = vec![head.to_owned()];
    while !rest.is_empty() {
        let (next, tail) = take_row(rest, width - gutter);
        rows.push(format!("{HANG}{next}"));
        rest = tail;
    }
    rows
}
/// Like `wrap_row`, with the later rows of a `! ` warning under its text.
fn wrap_hang(s: &str, width: usize) -> Vec<String> {
    match s.strip_prefix("! ") {
        Some(text) if width >= 12 => wrap_row(text, width - 2)
            .into_iter()
            .enumerate()
            .map(|(n, row)| format!("{}{row}", if n == 0 { "! " } else { "  " }))
            .collect(),
        _ => wrap_row(s, width),
    }
}
fn wrap_row(s: &str, width: usize) -> Vec<String> {
    if width < 4 {
        return vec![s.to_owned()];
    }
    let mut parts = vec![];
    let mut rem = s;
    loop {
        let (head, tail) = take_row(rem, width);
        parts.push(head.to_owned());
        if tail.is_empty() {
            return parts;
        }
        rem = tail;
    }
}

/// Where the code starts in a source row such as `▶   8 │ let a = b;`.
fn gutter(s: &str) -> Option<usize> {
    let marker = s.chars().next().filter(|c| matches!(c, '▶' | '•' | ' '))?;
    let bar = s.find(" │ ")?;
    let number = s.get(marker.len_utf8()..bar)?.trim_start();
    (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then_some(bar + " │ ".len())
}

/// A labelled row. The value wraps under itself, never under the label.
fn field_rows(out: &mut Vec<Vec<Seg>>, row: &str, column: usize, width: usize, t: Theme) {
    let (label, value) = row.split_once(SEP).unwrap_or(("", row));
    let (value, quiet) = match value.strip_prefix(DIM) {
        Some(rest) => (rest, true),
        None => (value, false),
    };
    let (label, value) = (clean(label), clean(value));
    let warn = label.starts_with('!') || value.starts_with("! ");
    let name = if warn { t.warn } else { t.muted };
    let body = if warn {
        t.warn
    } else if quiet {
        t.muted
    } else {
        t.base
    };
    let indent = if label.width() <= column {
        column + 2
    } else {
        label.width() + 2
    };
    if width < indent + 16 {
        let joined = format!("{label}  {value}");
        out.extend(
            wrap_row(joined.trim_start(), width)
                .into_iter()
                .map(|s| vec![(body, s)]),
        );
        return;
    }
    let pieces = wrap_row(&value, width - indent);
    if pieces.len() == 1 && value.starts_with(['●', '○']) {
        // One choice out of a few. The chosen one stands out.
        let mut row = vec![(name, detail::pad(&label, indent))];
        for (n, choice) in value.split("   ").enumerate() {
            let on = choice.starts_with('●');
            row.push((
                if on { t.accent } else { t.muted },
                format!("{}{choice}", if n == 0 { "" } else { "   " }),
            ));
        }
        out.push(row);
        return;
    }
    for (n, piece) in pieces.into_iter().enumerate() {
        let lead = if n == 0 {
            detail::pad(&label, indent)
        } else {
            " ".repeat(indent)
        };
        out.push(vec![(name, lead), (body, piece)]);
    }
}

/// Turn rows of text into styled pieces that fit `width`. Returns the rows
/// and the widest row that was left unwrapped, for sideways scrolling.
fn layout(lines: &[String], width: usize, mode: Mode, t: Theme) -> (Vec<Vec<Seg>>, usize) {
    let mut out = vec![];
    let mut widest = 0;
    let mut primary = false;
    let mut carried: [Option<Style>; 2] = [None; 2];
    let mut i = 0;
    while i < lines.len() {
        // Source rows are code. Nothing in them is a layout mark.
        if mode.flow != Flow::Source && lines[i].contains(SEP) {
            // A run of labelled rows shares one label column.
            let run = lines[i..].iter().take_while(|s| s.contains(SEP)).count();
            let column = lines[i..i + run]
                .iter()
                .filter_map(|s| s.split_once(SEP))
                .map(|(label, _)| clean(label).width())
                .filter(|w| *w <= 20)
                .max()
                .unwrap_or(0);
            for row in &lines[i..i + run] {
                field_rows(&mut out, row, column, width, t);
            }
            i += run;
            continue;
        }
        let raw = &lines[i];
        i += 1;
        let (text, quiet) = match raw.strip_prefix(DIM) {
            Some(rest) if mode.flow != Flow::Source => (rest, true),
            _ => (raw.as_str(), false),
        };
        let safe = clean(text);
        let mut style = if quiet {
            t.muted
        } else {
            t.style(&safe, mode.flow)
        };
        let mut lead: Vec<Seg> = vec![];
        let mut body = safe.as_str();
        let mut hang = 0;
        if mode.flow == Flow::Source && !quiet {
            if let Some(at) = gutter(&safe) {
                primary = safe.starts_with('▶');
                let mark = if primary {
                    t.alert
                } else if safe.starts_with('•') {
                    t.warn
                } else {
                    t.muted
                };
                lead.push((mark, safe[..at].to_owned()));
                body = &safe[at..];
                hang = safe[..at].width();
                style = if primary { t.title } else { t.base };
            } else if safe.trim_start().starts_with('↳') {
                style = if primary { t.minus } else { t.warn };
            } else if safe.trim_start().starts_with('⋮') {
                style = t.muted;
            }
        } else if safe.starts_with("! ") {
            hang = 2;
        }
        if mode.flow == Flow::Diff && !quiet {
            if let Some((left, right)) = text.split_once(COLUMN) {
                // Two columns. Each side keeps the color of its own sign, and
                // a wrapped warning stays a warning on its next rows.
                widest = widest.max(left.width() + 3 + right.width());
                let mut side = |n: usize, part: &str| {
                    // A wrapped warning continues two columns in. A wrapped
                    // diff row continues under its code, past the numbers.
                    let more = match carried[n] {
                        Some(style) if style == t.warn => part.starts_with("  "),
                        Some(_) => part.starts_with(HANG),
                        None => false,
                    };
                    if !more || part.trim().is_empty() {
                        let style = t.style(part, mode.flow);
                        let keeps = style == t.warn || style == t.plus || style == t.minus;
                        carried[n] = keeps.then_some(style);
                        return style;
                    }
                    carried[n].unwrap_or(t.base)
                };
                let (a, b) = (side(0, left), side(1, right));
                out.push(vec![
                    (a, left.to_owned()),
                    (t.muted, " │ ".to_owned()),
                    (b, right.to_owned()),
                ]);
                continue;
            }
        }
        carried = [None; 2];
        let first = span_width(&lead);
        if !mode.wrap || width < first.max(hang) + 8 {
            widest = widest.max(safe.width());
            lead.push((style, body.to_owned()));
            out.push(lead);
            continue;
        }
        // Wrapped code stays right of its gutter and a warning under its text.
        let mut room = width - first;
        loop {
            let (head, tail) = take_row(body, room);
            lead.push((style, head.to_owned()));
            out.push(std::mem::take(&mut lead));
            if tail.is_empty() {
                break;
            }
            body = tail;
            room = width - hang;
            lead.push((t.base, " ".repeat(hang)));
        }
    }
    (out, widest)
}

fn rows(
    f: &mut Frame,
    area: Rect,
    t: Theme,
    lines: &[String],
    scroll: (&mut usize, &mut usize),
    mode: Mode,
) {
    if area.is_empty() {
        return;
    }
    let (pos, x) = scroll;
    let width = area.width as usize;
    let height = area.height as usize;
    let (content, widest) = layout(lines, width, mode, t);
    *pos = (*pos).min(content.len().saturating_sub(height));
    *x = (*x).min(widest.saturating_sub(width));
    for (i, row) in content.iter().skip(*pos).take(height).enumerate() {
        paint(f, area, i as u16, row, *x, None);
    }
    if content.len() > height {
        let y = (*pos * (height - 1)) / content.len().saturating_sub(height).max(1);
        // The rail sits on the border, one column past the padding.
        let rail = Rect::new(area.right() + 1, area.y, 1, area.height);
        if rail.x < f.area().right() {
            line(f, rail, y as u16, "┃", t.accent);
        }
    }
}

/// Key and caption pairs for a footer. Keys stand out and captions stay calm.
fn keys(pairs: &[(&str, &str)], t: Theme, quiet: bool) -> Vec<Seg> {
    let mut out = vec![];
    for (i, (key, caption)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push((t.base, "   ".to_owned()));
        }
        out.push((t.accent, (*key).to_owned()));
        if !caption.is_empty() {
            out.push((if quiet { t.muted } else { t.base }, format!(" {caption}")));
        }
    }
    out
}
/// The leading pairs that fit. Callers list the most useful keys first.
fn fit<'a>(pairs: &'a [(&'a str, &'a str)], room: usize, t: Theme) -> &'a [(&'a str, &'a str)] {
    let mut n = pairs.len();
    while n > 0 && span_width(&keys(&pairs[..n], t, false)) > room {
        n -= 1;
    }
    &pairs[..n]
}

pub(super) fn draw(f: &mut Frame, app: &mut App) {
    let t = Theme::new();
    let area = f.area();
    app.too_small = area.width < 44 || area.height < 11;
    if app.too_small {
        line(f, area, 0, "Enlarge terminal · q quit · --plain", t.warn);
        if area.height > 1 {
            line(f, area, 1, "Esc closes an open dialog.", t.base);
        }
        return;
    }
    if let Some(reader) = &mut app.reader {
        reader::draw(f, reader, t);
        return;
    }
    let narrow = area.width < 78 || area.height < 21;
    let wide = area.width >= 114 && area.height >= 29;
    let (header, rest) = split_y(area, 2);
    let (body, footer) = split_y(rest, rest.height - 2);
    header_rows(f, header, app, t);
    app.page = body.height.saturating_sub(4).max(1) as usize;
    if app.data.is_none() {
        progress(f, body, app, t);
    } else if app.hits.is_empty() {
        outcome(f, body, app, t);
    } else if app.cursor.zoom || narrow {
        let compact = app.cursor.pane != Pane::Findings && body.height >= 9;
        let (locator, rest) = split_y(body, u16::from(compact));
        if compact {
            let c = app.current();
            let tag = if c["kind"] == "audit" {
                string(&c["category"])
            } else {
                string(&c["code"])
            };
            line(
                f,
                locator,
                0,
                &format!(
                    " {tag}  {}  ·  {}",
                    location(primary(c)),
                    string(&c["title"])
                ),
                t.title,
            );
        }
        pane(f, rest, app, app.cursor.pane, t);
    } else if wide {
        let (left, right) = split_x(body, percent(body.width, 40).clamp(44, 72));
        // A short list of findings leaves the rest of the column to the fixes.
        let most = (left.height / 2).max(9);
        let height = if app.hits.len() == 1 {
            findings_need(app, left.width.saturating_sub(6) as usize).min(most)
        } else {
            ((app.hits.len().min(40) * 3 + 1) as u16).clamp(7, most)
        };
        let (a, b) = split_y(left, height);
        // The source takes the rows it needs so that the patch gets the rest.
        let need = source_need(app, right.width.saturating_sub(4) as usize, t);
        let (c, d) = split_y(right, need.clamp(9, percent(right.height, 60).max(9)));
        pane(f, a, app, Pane::Findings, t);
        pane(f, b, app, Pane::Fixes, t);
        pane(f, c, app, Pane::Source, t);
        pane(f, d, app, Pane::Patch, t);
    } else {
        let h = if app.hits.len() == 1 && app.fixes().len() <= 5 {
            7
        } else {
            percent(body.height, 40).clamp(7, 11)
        };
        let (top, bottom) = split_y(body, h);
        let (a, b) = split_x(top, percent(top.width, 38));
        pane(f, a, app, Pane::Findings, t);
        pane(f, b, app, Pane::Fixes, t);
        let selected = if app.cursor.pane == Pane::Source || app.selected().is_null() {
            Pane::Source
        } else {
            Pane::Patch
        };
        pane(f, bottom, app, selected, t);
    }
    footer_rows(f, footer, app, t);
    if app.dialog.is_some() || app.help {
        recede(f, area);
        sheet(f, area, app, t);
    }
}

/// Quiet the screen behind a dialog so that the dialog is the one thing to
/// read. Only attributes change, so this also works without color.
fn recede(f: &mut Frame, area: Rect) {
    let buffer = f.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buffer.cell_mut((x, y)) {
                let style = cell
                    .style()
                    .add_modifier(Modifier::DIM)
                    .remove_modifier(Modifier::BOLD | Modifier::REVERSED);
                cell.set_style(style);
            }
        }
    }
}

/// The state of the result in a few plain words. The report ID is in the
/// details, where it can be read and copied in full.
fn status(app: &App) -> String {
    let r = app.report();
    let aged = |what: &str| {
        let age = detail::age(r);
        if age.is_empty() {
            what.to_owned()
        } else {
            format!("{what} {age}")
        }
    };
    let state = if app.worker.is_some() && app.data.is_some() {
        "updating · last result shown".to_owned()
    } else if app.worker.is_some() {
        "working".into()
    } else if let Some(change) = app.consumed {
        match change {
            job::Change::Applied => "fix applied · read only",
            job::Change::Undone => "fix undone · read only",
        }
        .into()
    } else if r["application"]["state"] == "stale" {
        "out of date · read only".into()
    } else if r["application"].is_object() {
        "read only".into()
    } else if app.data.is_none() {
        "no result".into()
    } else if app.saved {
        aged("saved report ·")
    } else if app.opt.audit {
        aged("audited")
    } else {
        aged("checked")
    };
    if app.watch.is_some() {
        format!("watching · {state}")
    } else {
        state
    }
}
fn status_style(app: &App, t: Theme) -> Style {
    if app.worker.is_some() {
        t.accent
    } else if app.locked().is_some() {
        t.warn
    } else {
        t.muted
    }
}

fn header_rows(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let row = Rect::new(r.x + 1, r.y, r.width.saturating_sub(2), r.height);
    let width = row.width as usize;
    let audit = app.opt.audit;
    let mode = |on: bool, name: &str| {
        (
            if on { t.accent } else { t.muted },
            format!("{} {name}", if on { "●" } else { "○" }),
        )
    };
    let mut left = vec![
        (t.accent, "BorrowMap".to_owned()),
        (t.title, format!("  {}", cut(&app.project, 28))),
    ];
    let count = app.marks.len();
    let marks = if count > 0 {
        vec![(t.warn, format!("   {count} marked"))]
    } else {
        vec![]
    };
    let state = status(app);
    // Both modes stay in view so the second one is never a surprise.
    let gap = (t.base, "    ".to_owned());
    let active = if audit { "Audit" } else { "Check" };
    let choices = [
        vec![
            gap.clone(),
            mode(!audit, "Check"),
            (t.base, "  ".to_owned()),
            mode(audit, "Audit"),
            (t.muted, "   x switch".to_owned()),
        ],
        vec![
            gap.clone(),
            mode(!audit, "Check"),
            (t.base, "  ".to_owned()),
            mode(audit, "Audit"),
        ],
        vec![gap, mode(true, active)],
    ];
    let lead = span_width(&left) + span_width(&marks);
    let modes = choices
        .iter()
        .find(|m| lead + span_width(m) + state.width() + 2 <= width)
        .unwrap_or(&choices[2]);
    left.extend(modes.iter().cloned());
    left.extend(marks);
    let room = width.saturating_sub(span_width(&left) + 2);
    let state = if state.width() <= room {
        state
    } else if app.worker.is_some() && app.data.is_some() {
        "updating".into()
    } else if app.locked().is_some() {
        "read only".into()
    } else if app.saved {
        "saved".into()
    } else if app.watch.is_some() {
        "watching".into()
    } else {
        detail::age(app.report())
    };
    paint(f, row, 0, &left, 0, None);
    if !state.is_empty() && room >= state.width() {
        let w = state.width() as u16;
        let right = Rect::new(row.right().saturating_sub(w), row.y, w, 1);
        line(f, right, 0, &state, status_style(app, t));
    }
    if app.query.is_empty() {
        let warning = detail::test_warning(app.report());
        let tests = if let Some(message) = warning {
            message.to_owned()
        } else if app.report()["tests"].is_object() {
            format!("tests {}", string(&app.report()["tests"]["scope"]))
        } else if app.report()["matrix"]["verify_tests"] == true || app.opt.tests {
            "tests requested".into()
        } else {
            "tests not requested".into()
        };
        let tests =
            if tests == "tests not requested" && app.scope.width() + tests.width() + 3 > width {
                "tests off".into()
            } else {
                tests
            };
        let size = list(&app.report()["selection"]["omitted"]).len();
        let omitted = if size > 0 {
            format!(" · {size} omitted")
        } else {
            String::new()
        };
        line(
            f,
            row,
            1,
            &if warning.is_some() {
                format!("{tests} · {}{omitted}", app.scope)
            } else {
                format!("{}{omitted} · {tests}", app.scope)
            },
            if warning.is_some() { t.warn } else { t.muted },
        );
    } else {
        let total = app.data.as_ref().map_or(0, |p| p.index.len());
        line(
            f,
            row,
            1,
            &format!(
                "/ {} of {total}  ·  {}  ·  Esc clears",
                app.hits.len(),
                app.query
            ),
            t.warn,
        );
    }
}

/// Two rows. The first says what the highlighted pane can do next. The
/// second holds the few keys that work everywhere.
fn footer_rows(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let r = Rect::new(r.x + 1, r.y, r.width.saturating_sub(2), r.height);
    let width = r.width as usize;
    if let Some(w) = &app.worker {
        let time = w.run.elapsed();
        let mut now = vec![(
            t.accent,
            format!(
                "{}  {}.{:01}s",
                w.name,
                time.as_secs(),
                time.subsec_millis() / 100
            ),
        )];
        if !app.phase.is_empty() {
            now.push((t.base, format!("  ·  {}", app.phase)));
        }
        if let Some(text) = &app.disk_warning {
            // Keep the timer and the active job visible during long builds.
            let brief = text
                .split_once(". ")
                .map_or(text.as_str(), |(free, _)| free);
            let budget = width.saturating_sub(now[0].1.width() + 3);
            let warning = if text.width() <= budget { text } else { brief };
            now.insert(0, (t.warn, format!("{warning}   ")));
        }
        paint(f, r, 0, &now, 0, None);
        let stop = [("Ctrl+C", "cancel"), ("q", "stop & quit"), ("?", "keys")];
        paint(f, r, 1, &keys(&stop, t, true), 0, None);
        return;
    }
    let menu = !app.actions().is_empty();
    let notice = if !app.note.is_empty() {
        Some(app.note.clone())
    } else {
        app.locked().map(str::to_owned)
    };
    let tests = if app.report()["tests"].is_object() {
        ("T", "test results")
    } else {
        ("t", "run tests")
    };
    let context: Vec<Seg> = if let Some(text) = notice {
        vec![(t.warn, text)]
    } else if app.data.is_some() && app.report()["matrix"].is_object() {
        let m = &app.report()["matrix"];
        let builds = format!(
            "builds {}/{}{}",
            m["completed"],
            list(&m["rows"]).len(),
            if m["partial"] == true { " partial" } else { "" }
        );
        let pairs = [
            ("M", builds.as_str()),
            ("e", "evidence"),
            ("G", "gaps"),
            ("/", "config:m1"),
        ];
        let mut row = keys(fit(&pairs, width.saturating_sub(16), t), t, false);
        row.push((t.muted, "   ·   review only".to_owned()));
        row
    } else if menu {
        vec![]
    } else if !app.marks.is_empty() {
        let mut row = vec![(t.warn, format!("{} marked   ", app.marks.len()))];
        let pairs = [
            ("a", "preview entire set"),
            ("m", "inspect"),
            ("C", "clear"),
        ];
        row.extend(keys(&pairs, t, false));
        row
    } else if app.cursor.pane == Pane::Findings && app.hits.len() > 1 {
        let open = if app.fixes().is_empty() {
            "see the source"
        } else {
            "see its fixes"
        };
        let pairs = [("↑↓", "choose a finding"), ("Enter", open), tests];
        keys(fit(&pairs, width, t), t, false)
    } else if app.cursor.pane == Pane::Source {
        let pairs = [
            ("↑↓", "scroll"),
            ("[ ]", "next mark"),
            ("c", "more context"),
            ("o", "compiler message"),
            ("z", "full size"),
            ("w", "wrap"),
        ];
        keys(fit(&pairs, width, t), t, false)
    } else if app.cursor.pane == Pane::Patch {
        let pairs = [
            ("↑↓", "scroll"),
            ("[ ]", "next change"),
            ("a", "apply…"),
            ("e", "evidence"),
            ("|", "side by side"),
            ("z", "full size"),
        ];
        keys(fit(&pairs, width, t), t, false)
    } else if let Some(why) = app.reason() {
        if app.selected().is_null() {
            let pairs = [
                ("s", "source"),
                ("o", "compiler message"),
                ("e", "evidence"),
            ];
            let mut row = keys(&pairs, t, false);
            row.push((t.warn, "   ·   No verified fix".to_owned()));
            row
        } else {
            let mut row = keys(&[("e", "details")], t, false);
            row.push((t.warn, format!("   ·   {why}")));
            row
        }
    } else {
        let mut pairs = vec![
            ("↑↓", "choose a fix"),
            ("Enter", "read the patch"),
            ("a", "apply…"),
        ];
        if app.fixes().len() > 1 {
            pairs.push(("d", "compare"));
        }
        pairs.extend([("e", "evidence"), tests]);
        keys(fit(&pairs, width, t), t, false)
    };
    paint(f, r, 0, &context, 0, None);
    // Keep the way out in view even at the smallest supported size.
    let back = app.cursor.zoom || !app.query.is_empty() || !app.keys.is_empty();
    let mut end = vec![("?", "keys"), ("q", "quit")];
    if back && !menu {
        end.insert(0, ("Esc", "back"));
    }
    let end = keys(&end, t, true);
    let again = if app.opt.audit {
        "audit again"
    } else {
        "check again"
    };
    let nav: Vec<(&str, &str)> = if menu {
        vec![("↑↓", "choose"), ("Enter", "select")]
    } else if app.data.is_none() {
        vec![]
    } else {
        vec![
            ("Tab", "next pane"),
            ("/", "filter"),
            ("r", again),
            ("Ctrl+P", "all actions"),
        ]
    };
    let room = width.saturating_sub(span_width(&end) + 3);
    paint(f, r, 1, &keys(fit(&nav, room, t), t, true), 0, None);
    let w = span_width(&end) as u16;
    let right = Rect::new(r.right().saturating_sub(w), r.y, w.min(r.width), r.height);
    paint(f, right, 1, &end, 0, None);
}

/// A headline, a few sentences and, when there is a choice to make, a menu.
struct Card {
    mark: String,
    tone: Style,
    headline: String,
    blocks: Vec<(Vec<String>, Mode)>,
}

fn card(f: &mut Frame, r: Rect, app: &App, t: Theme, c: Card) {
    if r.width < 8 || r.height < 3 {
        return;
    }
    // Text is easier to read in a column than across a wide terminal.
    let outer = r.width.min(104);
    let width = outer.saturating_sub(6) as usize;
    let indent = c.mark.width() + 2;
    let pad = || (t.base, " ".repeat(indent));
    // Rank 0 always stays. Blank rows go first when the terminal is short,
    // then the sentences, then the menu heading.
    let mut content: Vec<(u8, Vec<Seg>, Option<usize>)> = vec![(3, vec![], None)];
    content.push((
        0,
        vec![(c.tone, format!("{}  ", c.mark)), (t.title, c.headline)],
        None,
    ));
    for (lines, mode) in &c.blocks {
        content.push((3, vec![], None));
        for row in layout(lines, width.saturating_sub(indent), *mode, t).0 {
            let rank = if row.is_empty() { 3 } else { 2 };
            let mut segs = vec![pad()];
            segs.extend(row);
            content.push((rank, segs, None));
        }
    }
    let actions = app.actions();
    let chosen = app.menu.min(actions.len().saturating_sub(1));
    if !actions.is_empty() {
        content.push((3, vec![], None));
        content.push((1, vec![pad(), (t.muted, "What next?".to_owned())], None));
        content.push((3, vec![], None));
        let names = actions.iter().map(|a| a.name.width()).max().unwrap_or(0) + 3;
        let about = width >= indent + names + 40;
        for (i, a) in actions.iter().enumerate() {
            let on = i == chosen;
            let key = match a.key {
                state::ESC => "Esc".to_owned(),
                key => key.to_string(),
            };
            let style = |normal: Style| if on { t.active } else { normal };
            let mut segs = vec![
                (style(t.base), if on { " › " } else { "   " }.to_owned()),
                (style(t.accent), format!("{key:<5}")),
                (style(t.title), detail::pad(a.name, names)),
            ];
            if about {
                segs.push((style(t.muted), a.about.to_owned()));
            }
            content.push((0, segs, Some(i)));
        }
    }
    content.push((3, vec![], None));
    let height = r.height.saturating_sub(2) as usize;
    for rank in [3, 2, 1] {
        while content.len() > height {
            let Some(i) = content.iter().rposition(|row| row.0 == rank) else {
                break;
            };
            content.remove(i);
        }
    }
    let tall = (content.len().min(height) + 2) as u16;
    let frame = Rect::new(
        r.x + (r.width - outer) / 2,
        r.y + (r.height - tall) / 3,
        outer,
        tall,
    );
    let b = inside(f, frame, "", false, t);
    let area = Rect::new(b.x + 1, b.y, b.width.saturating_sub(2), b.height);
    let at = content
        .iter()
        .position(|row| row.2 == Some(chosen))
        .unwrap_or(0);
    for (y, i) in window(content.len(), at, area.height as usize).enumerate() {
        let (_, segs, item) = &content[i];
        if item.is_some() {
            // The highlight starts under the headline text, not at the border.
            let shift = (indent as u16).saturating_sub(1).min(area.width);
            let bar = Rect::new(area.x + shift, area.y, area.width - shift, area.height);
            let fill = (*item == Some(chosen)).then_some(t.active);
            paint(f, bar, y as u16, segs, 0, fill);
        } else {
            paint(f, area, y as u16, segs, 0, None);
        }
    }
}

/// Shown while the first result is on its way, and when no run finished.
fn progress(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let Some(worker) = &app.worker else {
        let c = Card {
            mark: "!".into(),
            tone: t.warn,
            headline: "No result to review yet".into(),
            blocks: vec![(
                vec!["No completed analysis. Press r to try again.".into()],
                PROSE,
            )],
        };
        card(f, r, app, t, c);
        return;
    };
    const SPIN: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let mark = SPIN[(worker.run.elapsed().as_millis() / 120) as usize % SPIN.len()];
    let mut blocks = vec![];
    let headline = if let Some(c) = &app.first {
        // The first error is useful before its fixes have been tried.
        let mut lines = vec![detail::dim(&location(primary(c)))];
        let cause = string(&c["cause"]);
        if !cause.is_empty() {
            lines.push(detail::kv("Why", cause));
        }
        blocks.push((lines, PROSE));
        blocks.push((
            detail::source(c, false),
            Mode {
                wrap: false,
                flow: Flow::Source,
            },
        ));
        blocks.push((vec![detail::dim("Trying fixes in a private copy.")], PROSE));
        format!("{}  {}", string(&c["code"]), string(&c["title"]))
    } else {
        let (verb, about) = match worker.name {
            "Check" => (
                "Checking",
                "BorrowMap runs cargo check. For each borrow or ownership error it tries fixes in a private copy and shows the ones that compile.",
            ),
            "Audit" => (
                "Auditing",
                "BorrowMap builds the code as it is. Then it tries dropping copies and loosening signatures in a private copy and shows what still compiles.",
            ),
            "Read saved evidence" => ("Opening", "Opening saved evidence. No Cargo commands."),
            _ => ("Working on", ""),
        };
        let mut lines = vec![];
        if worker.checking && worker.analysis.is_some() {
            lines.push(about.to_owned());
            lines.push(String::new());
            lines.push(detail::dim(
                "Cargo may run build scripts and procedural macros. Use trusted workspaces.",
            ));
            if app.opt.tests || worker.analysis.as_ref().is_some_and(|o| o.tests) {
                lines.push("! Tests can contact services and change data.".into());
            }
        } else if !about.is_empty() {
            lines.push(about.to_owned());
        }
        if !app.note.is_empty() {
            lines.push(detail::dim(&app.note));
        }
        blocks.push((lines, PROSE));
        format!("{verb} {}", app.project)
    };
    let c = Card {
        mark: mark.into(),
        tone: t.accent,
        headline,
        blocks,
    };
    card(f, r, app, t, c);
}

/// A finished run with nothing to list. Say what that means, then offer the
/// next step. A clean check leads with the audit.
fn outcome(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let report = app.report();
    let total = app.data.as_ref().map_or(0, |p| p.index.len());
    let mut lines = vec![];
    let (mark, tone, headline) = if !app.query.is_empty() && total > 0 {
        lines.push(if total == 1 {
            "The filter hides the only finding.".to_owned()
        } else {
            format!("The filter hides all {total} findings.")
        });
        lines.push(String::new());
        lines.push(detail::kv("Filter", &app.query));
        ("!", t.warn, "No matching findings")
    } else if report["matrix"]["partial"] == true {
        lines.push("Some builds failed or did not finish. Press M for details.".into());
        ("!", t.warn, "Audit incomplete")
    } else if report["ok"] == true && detail::test_warning(report).is_some() {
        let matrix = report["matrix"].is_object();
        lines.push(if matrix {
            "Press M to inspect tests in each build.".into()
        } else {
            detail::kv("Tests", string(&report["tests"]["summary"]))
        });
        lines.push(detail::kv(
            if app.opt.audit { "Audited" } else { "Checked" },
            &app.scope,
        ));
        (
            "!",
            t.warn,
            detail::test_warning(report).unwrap_or_default(),
        )
    } else if app.opt.audit && report["ok"] == true {
        let counts = &report["audit_counts"];
        if let Some(sites) = counts["sites"].as_u64() {
            lines.push(format!(
                "{sites} site{} examined.",
                if sites == 1 { "" } else { "s" }
            ));
        } else {
            lines.push("The audit confirmed no avoidable copy or stricter signature.".into());
        }
        lines.push(String::new());
        lines.push(detail::kv("Audited", &app.scope));
        if let Some(n) = counts["unconfirmed"].as_u64().filter(|n| *n > 0) {
            lines.push(detail::kv(
                "! Unconfirmed",
                &format!("{n} · G lists unconfirmed and unsuccessful sites."),
            ));
        }
        lines.extend(detail::gaps(report, true));
        if counts["unconfirmed"].as_u64().unwrap_or_default() > 0 {
            ("!", t.warn, "No confirmed audit findings")
        } else {
            ("✓", t.ok, "No confirmed audit findings")
        }
    } else if report["ok"] == true {
        if let Some(summary) = report["tests"]["summary"].as_str() {
            lines.push(detail::kv("Tests", summary));
        }
        lines.push(detail::kv("Checked", &app.scope));
        lines.extend(detail::gaps(report, true));
        if let Some(hint) = list(&report["selection"]["hints"]).first() {
            lines.push(detail::kv("Try", string(hint)));
        }
        ("✓", t.ok, "No borrow or ownership errors")
    } else {
        lines.push(
            "cargo check did not pass, and it reported no error that BorrowMap can read. Run cargo check here to see what stopped it."
                .into(),
        );
        lines.push(String::new());
        lines.push(detail::kv("Checked", &app.scope));
        ("!", t.warn, "Compiler check incomplete")
    };
    let c = Card {
        mark: mark.into(),
        tone,
        headline: headline.into(),
        blocks: vec![(lines, PROSE)],
    };
    card(f, r, app, t, c);
}

fn pane(f: &mut Frame, r: Rect, app: &mut App, pane: Pane, t: Theme) {
    let c = app.current();
    let sel = app.selected();
    let suffix = match pane {
        Pane::Findings => {
            let sort = if app.sort == Sort::Report {
                String::new()
            } else {
                format!(" · by {}", app.sort.name())
            };
            format!("{} of {}{sort}", app.cursor.row + 1, app.hits.len())
        }
        Pane::Fixes => {
            if app.fixes().is_empty() {
                "no verified fix".to_string()
            } else if !app.query.is_empty() {
                format!(
                    "{} match / {} total",
                    app.matches().len(),
                    app.fixes().len()
                )
            } else {
                let total = app.fixes().len();
                let ready = app.fixes().iter().filter(|f| f["number"].is_u64()).count();
                let previews = app
                    .fixes()
                    .iter()
                    .filter(|f| f["review_id"].is_string())
                    .count();
                if app.report()["matrix"].is_object() {
                    format!("{total} build{}", if total == 1 { "" } else { "s" })
                } else if ready + previews == 0 {
                    "no verified fix".into()
                } else if ready == total {
                    format!("{ready} choice{}", if ready == 1 { "" } else { "s" })
                } else if ready == 0 {
                    format!("{previews} review only")
                } else {
                    format!("{ready} of {total} can be applied")
                }
            }
        }
        Pane::Source => location(primary(c)),
        Pane::Patch if sel.is_null() => "unavailable".into(),
        Pane::Patch if handle(sel).is_empty() => string(&sel["title"]).into(),
        Pane::Patch => format!("{} · {}", handle(sel), string(&sel["title"])),
    };
    let title = format!("{} {} · {suffix}", pane as usize + 1, pane.title());
    let active = pane == app.cursor.pane;
    let b = inside(f, r, &title, active, t);
    if active {
        app.page = b.height.saturating_sub(1).max(1) as usize;
    }
    if b.is_empty() {
        return;
    }
    match pane {
        Pane::Findings => findings(f, b, app, t),
        Pane::Fixes => fixes(f, b, app, t),
        Pane::Source => source(f, b, app, t),
        Pane::Patch => patch(f, b, app, t),
    }
}

fn findings(f: &mut Frame, b: Rect, app: &App, t: Theme) {
    let height = b.height as usize;
    let count = app.hits.len();
    // A blank row between findings when there is room for it.
    let stride = if count == 1 || count * 2 > height {
        if count * 2 > height {
            1
        } else {
            2
        }
    } else if count * 3 <= height {
        3
    } else {
        2
    };
    for (row, i) in window(count, app.cursor.row, (height / stride).max(1)).enumerate() {
        let hit = &app.hits[i];
        let c = item(app.report(), hit.index);
        let selected = i == app.cursor.row;
        let pin = primary(c);
        let place = location(pin);
        let place = if count > 1 && place.width() + 10 > b.width as usize {
            let file = string(&pin["file"]).rsplit('/').next().unwrap_or("");
            format!("{} · {file}:{}", string(&c["package"]), pin["line"])
        } else {
            place
        };
        let code = if c["kind"] == "audit" {
            string(&c["category"])
        } else {
            string(&c["code"])
        };
        let marker = if selected { "›" } else { " " };
        let style = if selected {
            if app.cursor.pane == Pane::Findings {
                t.active
            } else {
                t.title
            }
        } else {
            t.base
        };
        let pos = (row * stride) as u16;
        line(f, b, pos, &format!("{marker} {code}  {place}"), style);
        if count == 1 {
            // One finding has the pane to itself, so its title is never cut.
            let room = b.width.saturating_sub(2) as usize;
            let (title, why) = single(c, room);
            let mut y = 1;
            for s in title.iter().take(2) {
                line(f, b, y, &format!("  {s}"), t.title);
                y += 1;
            }
            let fit = height.saturating_sub(y as usize);
            for (n, s) in why.iter().take(fit).enumerate() {
                // Say so when the reason continues in the source pane.
                let more = if n + 1 == fit && why.len() > fit {
                    " …"
                } else {
                    ""
                };
                line(f, b, y, &format!("  {s}{more}"), t.muted);
                y += 1;
            }
            return;
        }
        if stride > 1 {
            line(
                f,
                b,
                pos + 1,
                &format!("  {}", string(&c["title"])),
                if selected { t.title } else { t.muted },
            );
        }
    }
}

/// The wrapped title and reason of a finding that is alone in its list.
fn single(c: &Value, room: usize) -> (Vec<String>, Vec<String>) {
    let why = string(&c["cause"]);
    let text = if why.is_empty() {
        string(&c["guidance"])
    } else {
        why
    };
    let wrap = |s: &str| {
        if s.is_empty() {
            vec![]
        } else {
            wrap_row(&clean(s), room)
        }
    };
    (wrap(string(&c["title"])), wrap(text))
}
/// Rows a lone finding needs, borders included.
fn findings_need(app: &App, room: usize) -> u16 {
    let (title, why) = single(app.current(), room);
    (1 + title.len().min(2) + why.len().min(3) + 3) as u16
}

/// Each choice is a title, then what it costs and whether it can be applied.
/// A third row appears only when the compiler or the tests have more to say.
fn fixes(f: &mut Frame, b: Rect, app: &App, t: Theme) {
    let choices = app.alternatives();
    if choices.is_empty() {
        line(
            f,
            b,
            0,
            "No verified fix. Inspect the source with s.",
            t.warn,
        );
        for (i, s) in wrap_row(&clean(string(&app.current()["guidance"])), b.width as usize)
            .iter()
            .enumerate()
        {
            line(f, b, (i + 2) as u16, s, t.base);
        }
        return;
    }
    let at = choices
        .iter()
        .position(|k| *k == app.cursor.fix)
        .unwrap_or_default();
    let height = b.height as usize;
    let stride = if height >= choices.len() * 3 {
        3
    } else if height >= choices.len() * 2 {
        2
    } else {
        1
    };
    for (i, ix) in window(choices.len(), at, (height / stride).max(1)).enumerate() {
        let index = choices[ix];
        let v = &app.fixes()[index];
        let selected = ix == at;
        let hidden = !app.matches().contains(&index);
        let marked = Target::from(v).is_some_and(|v| app.marks.contains(&v));
        let mark = if marked {
            "✓"
        } else if hidden {
            "·"
        } else if selected {
            "›"
        } else {
            " "
        };
        let id = handle(v);
        let name = format!(
            "{mark} {:>2}  {}",
            if id.is_empty() { "–" } else { &id },
            string(&v["title"])
        );
        let tag = detail::label(app, v);
        let y = (i * stride) as u16;
        let style = if selected {
            if app.cursor.pane == Pane::Fixes {
                t.active
            } else {
                t.title
            }
        } else if hidden {
            t.muted
        } else {
            t.base
        };
        let permission = if app.locked().is_some() {
            t.muted
        } else {
            t.permission(v)
        };
        if stride == 1 {
            let (left, right) = split_x(b, b.width.saturating_sub(tag.width() as u16 + 1));
            let (left, _) = split_x(left, left.width.saturating_sub(1));
            line(f, left, y, &name, style);
            line(f, right, y, tag, permission);
            continue;
        }
        line(f, b, y, &name, style);
        let cost = string(&v["cost"]);
        let mut about = vec![(t.base, "      ".to_owned()), (permission, tag.to_owned())];
        if !cost.is_empty() {
            about.push((t.muted, format!(" · {cost}")));
        }
        paint(f, b, y + 1, &about, 0, None);
        let remark = detail::remark(v);
        if stride > 2 && !remark.is_empty() {
            line(f, b, y + 2, &format!("      {remark}"), t.muted);
        }
    }
}

/// Rows the source pane needs to show its reason and code without scrolling.
fn source_need(app: &App, width: usize, t: Theme) -> u16 {
    let cause = string(&app.current()["cause"]);
    let why = if cause.is_empty() {
        0
    } else {
        let rows = layout(&[detail::kv("Why", cause)], width, PROSE, t).0;
        rows.len().min(3) + 1
    };
    let mode = Mode {
        wrap: app.wrap,
        flow: Flow::Source,
    };
    let code = layout(&detail::source(app.current(), app.context), width, mode, t).0;
    (why + code.len() + 2).min(usize::from(u16::MAX)) as u16
}

fn source(f: &mut Frame, b: Rect, app: &mut App, t: Theme) {
    // The reason stays put while the code below it scrolls.
    let cause = string(&app.current()["cause"]);
    let roomy = b.height >= 9;
    let mut used = 0;
    if !cause.is_empty() {
        let why = layout(&[detail::kv("Why", cause)], b.width as usize, PROSE, t).0;
        for row in why.iter().take(if roomy { 3 } else { 1 }) {
            paint(f, b, used, row, 0, None);
            used += 1;
        }
        used += u16::from(roomy);
    }
    let (_, area) = split_y(b, used);
    let lines = detail::source(app.current(), app.context);
    rows(
        f,
        area,
        t,
        &lines,
        (&mut app.cursor.scroll[2], &mut app.cursor.x[2]),
        Mode {
            wrap: app.wrap,
            flow: Flow::Source,
        },
    );
}

fn patch(f: &mut Frame, b: Rect, app: &mut App, t: Theme) {
    let v = app.selected();
    if v.is_null() {
        line(f, b, 0, "No patch recorded for this finding.", t.warn);
        return;
    }
    let label = detail::label(app, v);
    let permission = if app.locked().is_some() {
        t.warn
    } else {
        t.permission(v)
    };
    paint(
        f,
        b,
        0,
        &[
            (permission, label.to_owned()),
            (t.muted, format!(" · {}", detail::proof(v))),
        ],
        0,
        None,
    );
    let warn = if v["summary_warning"].is_string() {
        string(&v["summary_warning"])
    } else {
        string(&v["cost"])
    };
    let mut n = 1;
    for row in wrap_row(&clean(warn), b.width as usize).iter().take(2) {
        line(
            f,
            b,
            n,
            row,
            if v["summary_warning"].is_string() {
                t.warn
            } else {
                t.muted
            },
        );
        n += 1;
    }
    n += u16::from(b.height >= 9);
    let (_, area) = split_y(b, n);
    let mut lines = detail::patch(v, app.split && b.width >= 64, b.width as usize);
    if !string(&v["error"]).is_empty() {
        lines.push(format!("! {}", string(&v["error"])));
    }
    if lines.is_empty() {
        lines.push("This attempt has no available patch. Press e for evidence.".into());
    }
    rows(
        f,
        area,
        t,
        &lines,
        (&mut app.cursor.scroll[3], &mut app.cursor.x[3]),
        Mode {
            wrap: app.wrap,
            flow: Flow::Diff,
        },
    );
}

// Keep each reminder to one row even at the 44-column minimum.
// The manual carries the full explanations and decision criteria.
const HELP: &str = "› Start here
  H        Open full guide
  K        Storage and cleanup
  ↑↓       Move or scroll
  Enter    Open selection
  Esc      Go back one step
  Ctrl+P   Find an action
  x        Switch Check / Audit
  q        Quit
  Ctrl+C   Cancel running work

› Inspect
  Tab      Next pane · Shift+Tab back
  1–4      Focus a pane
  z        Maximize or restore
  s c o    Source, context, rustc
  p w |    Patch, wrap, split diff
  [ ]      Jump to pin or hunk
  < >      Previous or next fix
  d        Compare two fixes
  e        Evidence and risks
  i        Scope, command, report ID

› Find
  /        Search · Tab completes
  f b      Filters, package
  g        Jump to ID, line or path
  S v V    Sort, views, save view
  G M      Audit gaps, feature builds
  y h      Copy, export HTML

› Verify and edit
  r        Run again
  t T      Choose tests, browse results
  W        Watch saves without tests
  Space    Mark or unmark a fix
  m C      Review or clear marks
  a        Preview before applying
  u        Preview one-step undo";

/// What a text dialog needs besides its rows.
struct Sheet {
    title: String,
    mode: Mode,
    notice: Option<(String, Style)>,
    foot: Vec<Seg>,
    max: u16,
}

/// A dialog as large as its text, and no larger. Returns the page size.
fn text_sheet(
    f: &mut Frame,
    area: Rect,
    t: Theme,
    sheet: Sheet,
    lines: &[String],
    scroll: (&mut usize, &mut usize),
) -> usize {
    let roomy = area.width >= 64 && area.height >= 16;
    let limit = if roomy {
        area.width.saturating_sub(4).min(sheet.max)
    } else {
        area.width
    };
    let content = layout(lines, limit.saturating_sub(4) as usize, sheet.mode, t).0;
    let longest = content.iter().map(|row| span_width(row)).max().unwrap_or(0);
    let needed = longest
        .max(span_width(&sheet.foot))
        .max(sheet.title.width() + 4)
        .max(sheet.notice.as_ref().map_or(0, |n| n.0.width()));
    let width = if roomy {
        (needed.saturating_add(4).min(usize::from(limit)) as u16).max(limit.min(60))
    } else {
        limit
    };
    let foot = 1 + u16::from(sheet.notice.is_some());
    let height = if roomy {
        (content.len() + usize::from(foot) + 4).clamp(8, usize::from(area.height - 2)) as u16
    } else {
        area.height
    };
    let r = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    f.render_widget(Clear, r);
    let b = inside(f, r, &sheet.title, true, t);
    let gap = u16::from(b.height >= foot + 6);
    let (body, base) = split_y(b, b.height.saturating_sub(foot + gap));
    let top = u16::from(body.height as usize > content.len());
    let (_, main) = split_y(body, top);
    rows(f, main, t, lines, scroll, sheet.mode);
    if let Some((text, style)) = &sheet.notice {
        line(f, base, gap, text, *style);
    }
    paint(f, base, base.height.saturating_sub(1), &sheet.foot, 0, None);
    main.height.saturating_sub(1) as usize
}

fn sheet(f: &mut Frame, area: Rect, app: &mut App, t: Theme) {
    let scroll = [("↑↓", "scroll"), ("Esc", "back")];
    if app.help {
        let lines = HELP.lines().map(str::to_owned).collect::<Vec<_>>();
        let sheet = Sheet {
            title: "Keys · BorrowMap".into(),
            mode: PROSE,
            notice: None,
            foot: keys(
                &[("H", "guide"), ("Esc", "back"), ("↑↓", "scroll")],
                t,
                false,
            ),
            max: 84,
        };
        app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        return;
    }
    match app.dialog.as_ref().unwrap() {
        Dialog::Input(_) => picker(f, area, app, t),
        Dialog::Compare { .. } => comparison(f, area, app, t),
        Dialog::Info { title, lines } => {
            let sheet = Sheet {
                title: title.clone(),
                mode: PROSE,
                notice: None,
                foot: keys(&scroll, t, false),
                max: 100,
            };
            app.page = text_sheet(f, area, t, sheet, lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Confirm(p) => {
            let undo = matches!(p.commit, Task::Undo { .. });
            let typed = !p.required.is_empty();
            let (notice, foot) = if typed {
                (
                    format!("Type {} then Enter to apply · Esc cancels", p.required),
                    vec![
                        (t.accent, format!("› {}▏", app.field)),
                        (t.alert, format!("  {}", app.invalid)),
                    ],
                )
            } else {
                let yes = if undo {
                    "y confirm undo"
                } else {
                    "y confirm apply"
                };
                let (key, caption) = yes.split_at(1);
                (
                    "Review the full diff before confirming.".to_owned(),
                    keys(
                        &[(key, caption.trim()), ("Esc", "cancel"), ("↑↓", "scroll")],
                        t,
                        false,
                    ),
                )
            };
            let sheet = Sheet {
                title: p.title.clone(),
                mode: Mode {
                    wrap: true,
                    flow: Flow::Diff,
                },
                notice: Some((notice, t.warn)),
                foot,
                max: 110,
            };
            app.page = text_sheet(f, area, t, sheet, &p.lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Storage { usage, confirm } => {
            let mut lines = vec![];
            let (title, controls) = if *confirm {
                lines.push(format!("Free {} of scratch space?", usage.size()));
                lines.push(String::new());
                lines.push(storage::COST.to_owned());
                lines.push(detail::kv("Workspace", &app.root().to_string_lossy()));
                (
                    "Clean this cache?",
                    vec![("y", "free space"), ("Esc", "cancel")],
                )
            } else {
                let cache = if usage.permit.is_some() {
                    format!("{} · all reclaimable", storage::units(usage.bytes))
                } else {
                    "Empty".to_owned()
                };
                lines.push(detail::kv("Trial cache", &cache));
                lines.push(detail::kv("Budget", &usage.budget()));
                if let Some(free) = usage.free {
                    lines.push(detail::kv("Disk free", &storage::units(free)));
                }
                lines.push(detail::kv("Workspace", &app.root().to_string_lossy()));
                lines.push(String::new());
                let mut controls = vec![];
                if usage.permit.is_some() {
                    lines.push(detail::dim(
                        "Cleanup keeps your normal build, reports and undo.",
                    ));
                    controls.push(("c", "preview cleanup"));
                } else {
                    lines.push(detail::dim("No cleanup needed."));
                }
                controls.push(("Esc", "back"));
                ("Workspace storage", controls)
            };
            let sheet = Sheet {
                title: title.into(),
                mode: PROSE,
                notice: None,
                foot: keys(&controls, t, false),
                max: 76,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Watch => {
            let lines = vec![
                "! Cargo can run build scripts and procedural macros. Trust this project first.".into(),
                "Recheck now and after saving Rust files, manifests, lockfiles or Cargo configuration.".into(),
                String::new(),
                detail::kv("Selection", &app.scope),
                detail::kv("Tests", "No tests on save. Use t to request tests for one run."),
                detail::kv("Stop", "Press W again. Editing through BorrowMap also stops watch."),
                String::new(),
                detail::dim("Each successful refresh replaces the snapshot and clears marks. The watcher skips target, Git data, caches, links and external inputs."),
            ];
            let sheet = Sheet {
                title: "Watch saved files".into(),
                mode: PROSE,
                notice: None,
                foot: keys(&[("y", "start watch"), ("Esc", "cancel")], t, false),
                max: 84,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Consent(o) => {
            let lines = detail::consent(o, app);
            // The title asks the question that `y` answers.
            let switch = o.audit != app.opt.audit;
            let (title, yes) = match (o.tests, o.audit) {
                (true, _) => ("Run the project's tests?", "start with tests"),
                (false, true) if switch => ("Switch to Audit?", "start audit"),
                (false, true) => ("Audit again?", "start audit"),
                (false, false) if switch => ("Switch to Check?", "start check"),
                (false, false) => ("Check again?", "start check"),
            };
            let compact = area.width < 64;
            let mut pairs = vec![("y", if o.tests && compact { "run" } else { yes })];
            if o.tests {
                pairs.extend([
                    ("Tab", "scope"),
                    ("i", if compact { "unit" } else { "unit only" }),
                ]);
            }
            pairs.push(("Esc", "cancel"));
            let title = if o.tests {
                let action = if compact { "Tests?" } else { title };
                let kind = if o.unit_only {
                    "unit only"
                } else {
                    "targets + docs"
                };
                format!("{action} · {} · {kind}", o.test_scope.as_str())
            } else {
                title.to_owned()
            };
            let sheet = Sheet {
                title,
                mode: PROSE,
                notice: None,
                foot: keys(&pairs, t, false),
                max: 84,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
    }
}

/// A search field over a short list. Typing narrows the list.
fn picker(f: &mut Frame, area: Rect, app: &mut App, t: Theme) {
    let Some(Dialog::Input(p)) = app.dialog.as_ref() else {
        return;
    };
    let width = area.width.min(94);
    let height = area.height.min(17);
    let r = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    f.render_widget(Clear, r);
    let b = inside(f, r, &app.prompt_title(p), true, t);
    let gap = u16::from(b.height >= 12);
    let (main, foot) = split_y(b, b.height.saturating_sub(2 + gap));
    let (_, foot) = split_y(foot, gap);
    app.page = main.height.saturating_sub(1) as usize;
    let query = matches!(p, Prompt::Query);
    let max = main.width.saturating_sub(4) as usize;
    let text = clean(&app.field);
    let shown = {
        let skip = text.width().saturating_sub(max);
        let mut at = 0;
        text.chars()
            .skip_while(|c| {
                let before = at < skip;
                at += c.width().unwrap_or_default();
                before
            })
            .collect::<String>()
    };
    let mut field = vec![(t.accent, "› ".to_owned()), (t.title, format!("{shown}▏"))];
    if app.field.is_empty() {
        field.push((t.muted, format!(" {}", app.prompt_hint(p))));
    }
    paint(f, main, 0, &field, 0, None);
    let choices = if query {
        app.suggest()
            .into_iter()
            .map(|s| (String::new(), s))
            .collect()
    } else {
        app.choices(p)
    };
    let n = main.height.saturating_sub(2) as usize;
    app.offset = app.offset.min(choices.len().saturating_sub(1));
    for (row, i) in window(choices.len(), app.offset, n).enumerate() {
        line(
            f,
            main,
            2 + row as u16,
            &choices[i].1,
            if i == app.offset { t.active } else { t.base },
        );
    }
    if !app.invalid.is_empty() {
        line(f, foot, 0, &app.invalid, t.alert);
    } else if query {
        let total = app.data.as_ref().map_or(0, |p| p.index.len());
        line(
            f,
            foot,
            0,
            &format!(
                "{} / {total} findings  ·  {}",
                app.hits.len(),
                string(&app.current()["title"])
            ),
            t.plus,
        );
    } else if choices.is_empty() && !matches!(p, Prompt::Save | Prompt::Rename(_) | Prompt::Jump) {
        line(f, foot, 0, "No matching values.", t.warn);
    } else if !choices.is_empty() {
        line(
            f,
            foot,
            0,
            &format!("{} of {}", app.offset + 1, choices.len()),
            t.muted,
        );
    }
    let pairs: Vec<(&str, &str)> = match p {
        Prompt::Query => vec![
            ("Tab", "complete"),
            ("Enter", "keep"),
            ("Esc", "restore"),
            ("Ctrl+U", "clear"),
        ],
        Prompt::Values(_) => vec![
            ("↑↓", "select"),
            ("Enter", "include"),
            ("Ctrl+E", "exclude"),
            ("Esc", "back"),
        ],
        Prompt::Views => vec![
            ("↑↓", "select"),
            ("Enter", "open"),
            ("Ctrl+R", "rename"),
            ("Ctrl+D", "delete"),
            ("Esc", "back"),
        ],
        Prompt::Save | Prompt::Rename(_) => vec![("Enter", "save"), ("Esc", "back")],
        Prompt::Jump => vec![("Enter", "jump"), ("Esc", "back")],
        _ => vec![("↑↓", "select"), ("Enter", "choose"), ("Esc", "back")],
    };
    paint(
        f,
        foot,
        1,
        &keys(fit(&pairs, foot.width as usize, t), t, false),
        0,
        None,
    );
}

/// Two choices side by side. It needs the width, so it takes the screen.
fn comparison(f: &mut Frame, area: Rect, app: &mut App, t: Theme) {
    let Some(Dialog::Compare {
        left,
        right,
        second,
        all,
    }) = app.dialog.as_ref()
    else {
        return;
    };
    let width = area.width.min(156);
    let r = Rect::new(
        area.x + (area.width - width) / 2,
        area.y,
        width,
        area.height,
    );
    f.render_widget(Clear, r);
    let b = inside(f, r, "Compare · read only", true, t);
    let gap = u16::from(b.height >= 12);
    let (main, foot) = split_y(b, b.height.saturating_sub(2 + gap));
    let (_, foot) = split_y(foot, gap);
    app.page = main.height.saturating_sub(1) as usize;
    let selected = if *second { *right } else { *left };
    let text = format!(
        "Selected {} · Enter chooses this fix",
        handle(&app.fixes()[selected])
    );
    let content = compare(
        &app.fixes()[*left],
        &app.fixes()[*right],
        *all,
        main.width as usize,
        app,
    );
    rows(
        f,
        main,
        t,
        &content,
        (&mut app.offset, &mut app.dx),
        Mode {
            wrap: false,
            flow: Flow::Diff,
        },
    );
    line(f, foot, 0, &text, t.title);
    let pairs = [
        ("←→", "side"),
        ("↑↓", "alternative"),
        ("=", "equal rows"),
        ("PgUp/PgDn", "scroll"),
        ("Esc", "back"),
    ];
    let shown = keys(fit(&pairs, foot.width as usize, t), t, false);
    paint(f, foot, 1, &shown, 0, None);
}

fn compare(a: &Value, b: &Value, all: bool, width: usize, app: &App) -> Vec<String> {
    let mut out = vec![];
    let columns = width >= 76;
    let cell = width.saturating_sub(3) / 2;
    let mut hidden = 0;
    let mut both = |label: &str, x: String, y: String| {
        if !label.is_empty()
            && x == y
            && !all
            && !matches!(label, "Permission" | "Tests" | "Compiler")
        {
            hidden += 1;
            return;
        }
        let p = if label.is_empty() {
            String::new()
        } else {
            format!("{label:<10}  ")
        };
        if columns {
            let l = wrap_hang(&clean(&format!("{p}{x}")), cell);
            let r = wrap_hang(&clean(&format!("{p}{y}")), cell);
            for i in 0..l.len().max(r.len()) {
                let lx = l.get(i).map_or("", String::as_str);
                let ry = r.get(i).map_or("", String::as_str);
                out.push(format!("{}{COLUMN}{}", detail::pad(lx, cell), ry));
            }
        } else {
            out.extend(wrap_row(&format!("{} {p}{x}", handle(a)), width));
            out.extend(wrap_row(&format!("{} {p}{y}", handle(b)), width));
        }
    };
    let title = |v: &Value| {
        let id = handle(v);
        let title = string(&v["title"]);
        if columns {
            format!("› {id}  {title}")
        } else {
            format!("› {title}")
        }
    };
    both("", title(a), title(b));
    if columns {
        both("", " ".into(), " ".into());
    }
    both(
        "Permission",
        detail::label(app, a).into(),
        detail::label(app, b).into(),
    );
    let compiler = |v: &Value| {
        v["compiler_proof"]
            .as_str()
            .unwrap_or(string(&v["proof"]))
            .to_owned()
    };
    both("Compiler", compiler(a), compiler(b));
    let test = |f: &Value| {
        string(&f["tests_label"])
            .strip_prefix("Tests ")
            .unwrap_or(string(&f["tests_label"]))
            .to_string()
    };
    both("Tests", test(a), test(b));
    for (field, label) in [
        ("allocation", "Allocation"),
        ("effects", "Effects"),
        ("api", "API"),
        ("synchronization", "Sync"),
        ("panic", "Panic risk"),
    ] {
        both(
            label,
            string(&a["dimensions"][field]).into(),
            string(&b["dimensions"][field]).into(),
        );
    }
    both(
        "Consumers",
        detail::joined(&a["verified_dependents"]),
        detail::joined(&b["verified_dependents"]),
    );
    both(
        "Files",
        detail::joined(&a["modified_files"]),
        detail::joined(&b["modified_files"]),
    );
    let (mine, theirs) = (detail::warnings(a), detail::warnings(b));
    for i in 0..mine.len().max(theirs.len()) {
        let at = |v: &[String]| v.get(i).cloned().unwrap_or_default();
        both("", at(&mine), at(&theirs));
    }
    if hidden > 0 {
        out.push(detail::dim(&format!(
            "  {hidden} equal rows hidden · = shows all"
        )));
    }
    out.push(String::new());
    let left = detail::patch(a, false, 0);
    let right = detail::patch(b, false, 0);
    if columns {
        for i in 0..left.len().max(right.len()) {
            let x = left.get(i).map_or("", String::as_str);
            let y = right.get(i).map_or("", String::as_str);
            let l = wrap_diff(x, cell);
            let r = wrap_diff(y, cell);
            for j in 0..l.len().max(r.len()) {
                out.push(format!(
                    "{}{COLUMN}{}",
                    detail::pad(l.get(j).map_or("", String::as_str), cell),
                    r.get(j).map_or("", String::as_str)
                ));
            }
        }
    } else {
        out.push(title(a));
        out.extend(left);
        out.push(title(b));
        out.extend(right);
    }
    for f in [a, b] {
        if f["tests"].is_object() {
            out.push(String::new());
            let mut rows = detail::tests(&f["tests"]);
            rows[0] = format!("› Test evidence · {} {}", handle(f), string(&f["title"]));
            out.extend(rows);
        }
    }
    out
}
