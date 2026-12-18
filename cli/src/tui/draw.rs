//! One idea per screen. A result says what happened and offers the next step
//! as a menu. A list shows a title and one quiet line per row. Details stay
//! one key away, and every dialog is sized to what it has to say.
mod progress;
mod reader;
mod review;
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
            "review-only" => self.warn,
            _ => self.muted,
        }
    }
    fn style(self, s: &str, flow: Flow) -> Style {
        let diff = flow == Flow::Diff;
        if s.starts_with('!') {
            self.warn
        } else if s.starts_with('✓') {
            self.ok
        } else if s.starts_with('✗') {
            self.alert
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
/// Prefer a boundary in the latter half of the line, but keep every byte
/// of code, including indentation and spaces inside string literals.
fn code_row(s: &str, width: usize) -> (&str, &str) {
    debug_assert!(width >= 2);
    let (mut used, mut boundary) = (0, 0);
    for (i, c) in s.char_indices() {
        if used > width / 2 && matches!(c, ' ' | '.') {
            boundary = i;
        }
        used += c.width().unwrap_or_default();
        if used > width {
            return s.split_at(if boundary == 0 { i } else { boundary });
        }
    }
    (s, "")
}

#[test]
fn wrapped_code_preserves_spaces_and_multibyte_characters() {
    let original = "            f(\"  緑  🦀      x\").call().other(  )";
    for width in 8..40 {
        let mut text = original;
        let mut collected = String::new();
        while !text.is_empty() {
            let (row, more) = code_row(text, width);
            assert!(!row.is_empty() && row.width() <= width);
            collected.push_str(row);
            text = more;
        }
        assert_eq!(collected, original);
    }
}

/// The width of the sign and both line numbers in a numbered diff row.
const HANG: &str = "           ";
fn numbered_diff(s: &str, gutter: usize) -> bool {
    s.len() > gutter
        && matches!(s.as_bytes()[0], b' ' | b'+' | b'-')
        && s.as_bytes()[1..gutter]
            .iter()
            .all(|b| *b == b' ' || b.is_ascii_digit())
        && s.as_bytes()[1..gutter].iter().any(u8::is_ascii_digit)
}
/// Like `wrap_row` for a numbered diff row. Later rows start under the code.
fn wrap_diff(s: &str, width: usize, gutter: usize) -> Vec<String> {
    if !numbered_diff(s, gutter) || width < gutter + 12 {
        return wrap_row(s, width);
    }
    let (head, mut rest) = code_row(s, width);
    let mut rows = vec![head.to_owned()];
    while !rest.is_empty() {
        let (next, tail) = code_row(rest, width - gutter);
        rows.push(format!("{}{next}", &HANG[..gutter]));
        rest = tail;
    }
    rows
}
pub(super) fn side_by_side(out: &mut Vec<String>, x: &str, y: &str, cell: usize, gutter: usize) {
    let l = wrap_diff(x, cell, gutter);
    let r = wrap_diff(y, cell, gutter);
    for j in 0..l.len().max(r.len()) {
        out.push(format!(
            "{}{COLUMN}{}",
            detail::pad(l.get(j).map_or("", String::as_str), cell),
            r.get(j).map_or("", String::as_str)
        ));
    }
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
    // A tick or a cross in the label is the verdict. The sentence stays calm.
    let name = if warn {
        t.warn
    } else if label.starts_with('✓') {
        t.ok
    } else if label.starts_with('✗') {
        t.alert
    } else {
        t.muted
    };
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
                        Some(_) => part.starts_with(&HANG[..6]),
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
        let numbered = mode.flow == Flow::Diff && numbered_diff(body, HANG.len());
        if numbered {
            hang = HANG.len();
        }
        if !mode.wrap || width < first.max(hang) + 8 {
            widest = widest.max(safe.width());
            lead.push((style, body.to_owned()));
            out.push(lead);
            continue;
        }
        // Wrapped code stays right of its gutter and a warning under its text.
        let mut room = width - first;
        loop {
            let (head, tail) = if first > 0 || numbered {
                code_row(body, room)
            } else {
                take_row(body, room)
            };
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

/// Jump in the same visual coordinates as the Inspector, even when a
/// single source line or diff occupies multiple terminal rows.
pub(super) fn jump(app: &App, source: bool, forward: bool) -> Option<usize> {
    let width = app.inspector_width as usize;
    let (lines, flow) = if source {
        (detail::source(app.current(), app.context), Flow::Source)
    } else {
        (detail::displayed_patch(app, width), Flow::Diff)
    };
    let mode = Mode {
        wrap: app.wrap,
        flow,
    };
    let (rows, _) = layout(&lines, width, mode, Theme::new());
    let mut anchors = rows.iter().enumerate().filter_map(|(i, row)| {
        let text = &row.first()?.1;
        let target = if source {
            text.starts_with(['▶', '•'])
        } else {
            text.starts_with("@@")
        };
        target.then_some(i)
    });
    if forward {
        anchors.find(|i| *i > app.viewport.0)
    } else {
        anchors.rfind(|i| *i < app.viewport.0)
    }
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
    let display = layout(lines, area.width as usize, mode, t);
    draw_rows(f, area, t, display, scroll);
}

fn draw_rows(
    f: &mut Frame,
    area: Rect,
    t: Theme,
    (content, widest): (Vec<Vec<Seg>>, usize),
    (pos, x): (&mut usize, &mut usize),
) {
    let width = area.width as usize;
    let height = area.height as usize;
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
/// Keep the reading order and give up the named keys, least needed first,
/// until the rest fits. The way to act and the way out are never named.
fn trim<'a>(
    mut pairs: Vec<(&'a str, &'a str)>,
    room: usize,
    t: Theme,
    spare: &[&str],
) -> Vec<(&'a str, &'a str)> {
    for key in spare {
        if span_width(&keys(&pairs, t, false)) <= room {
            break;
        }
        pairs.retain(|(k, _)| k != key);
    }
    pairs
}
/// The columns that the last row of a text dialog has on this screen.
fn foot_room(area: Rect, max: u16) -> usize {
    let roomy = area.width >= 64 && area.height >= 16;
    let outer = if roomy {
        area.width.saturating_sub(4).min(max)
    } else {
        area.width
    };
    outer.saturating_sub(4) as usize
}

pub(super) fn draw(f: &mut Frame, app: &mut App) {
    let t = Theme::new();
    let area = f.area();
    app.screen_width = area.width;
    app.inspector_width = area.width.saturating_sub(4);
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
    let (header, rest) = split_y(area, 2);
    let (body, footer) = split_y(rest, rest.height - 1);
    header_rows(f, header, app, t);
    app.page = body.height.saturating_sub(4).max(1) as usize;
    if app.data.is_none() || app.fresh_run() {
        progress(f, body, app, t);
    } else if app.hits.is_empty() {
        outcome(f, body, app, t);
    } else {
        review::draw(f, body, app, t);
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
    let checking = app.worker.as_ref().is_some_and(|w| w.checking);
    let state = if checking && app.data.is_some() && !app.fresh_run() {
        match app.consumed {
            Some(job::Change::Applied) => "applied · checking again",
            Some(job::Change::Undone) => "undone · checking again",
            None => "checking again",
        }
        .to_owned()
    } else if app.worker.is_some() {
        "working".into()
    } else if let Some(change) = app.consumed {
        match change {
            job::Change::Applied => "applied · press r to check again",
            job::Change::Undone => "undone · press r to check again",
        }
        .into()
    } else if r["application"]["state"] == "stale" {
        "out of date · press r to check again".into()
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
    // While a run in the other mode replaces the screen, show where it goes.
    let audit = app
        .worker
        .as_ref()
        .and_then(|w| w.analysis.as_ref())
        .filter(|_| app.fresh_run())
        .map_or(app.opt.audit, |o| o.audit);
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
        "checking".into()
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
        let (warning, tests) = detail::tests_state(app);
        let size = list(&app.report()["selection"]["omitted"]).len();
        let omitted = if size > 0 {
            format!(" · {size} not included")
        } else {
            String::new()
        };
        // What was checked on the left. The few words about tests keep one
        // place on the right, from screen to screen.
        let scope = format!("{}{omitted}", app.scope);
        let mut chip = vec![(if warning { t.warn } else { t.muted }, tests)];
        let key = (t.muted, "   t tests".to_owned());
        if scope.width() + span_width(&chip) + key.1.width() + 3 <= width {
            chip.push(key);
        }
        let w = span_width(&chip).min(width) as u16;
        let right = Rect::new(row.right().saturating_sub(w), row.y, w, row.height);
        let mut left = row;
        left.width = row.width.saturating_sub(w + 3);
        line(f, left, 1, &scope, t.muted);
        paint(f, right, 1, &chip, 0, None);
    } else {
        let total = app.data.as_ref().map_or(0, |p| p.index.len());
        line(
            f,
            row,
            1,
            &format!(
                "Filter · {} of {total}  ·  {}  ·  f edit",
                app.hits.len(),
                app.query
            ),
            t.warn,
        );
    }
}

/// One persistent action row. Keep back/help on the right, even on a laptop.
fn footer_rows(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let r = Rect::new(r.x + 1, r.y, r.width.saturating_sub(2), r.height);
    let width = r.width as usize;
    if let Some(w) = &app.worker {
        let stop = keys(&[("Ctrl+C", "cancel")], t, false);
        let (mut left, right) = split_x(r, width.saturating_sub(span_width(&stop)) as u16);
        left.width = left.width.saturating_sub(2);
        let now = progress::activity(
            &w.run,
            w.name,
            &app.phase,
            app.disk_warning.as_deref(),
            left.width as usize,
            t,
        );
        paint(f, left, 0, &now, 0, None);
        paint(f, right, 0, &stop, 0, None);
        return;
    }
    let back = app.cursor.zoom
        || !app.query.is_empty()
        || (!app.hits.is_empty() && app.cursor.pane != Pane::Findings);
    let mut end = vec![];
    if width >= 70 {
        end.push(("Ctrl+P", "actions"));
    }
    if back {
        end.push(("Esc", "back"));
    }
    if width >= 54 || !back {
        end.push(("L", "keys"));
    }
    if width >= 60 || !back {
        end.push(("q", "quit"));
    }
    let message = if app.note.is_empty() {
        app.locked()
    } else {
        Some(app.note.as_str())
    };
    let pairs = if message.is_some() {
        vec![]
    } else if !app.actions().is_empty() {
        vec![("↑↓", "choose"), ("Enter", "select")]
    } else if !app.hits.is_empty() {
        review::hints(app)
    } else {
        vec![]
    };
    if let Some(text) = message {
        // What just happened matters more than a reminder of the global keys.
        let room = width.saturating_sub(text.width() + 2);
        let spare: &[&str] = if back {
            &["Ctrl+P", "L", "q"]
        } else {
            &["Ctrl+P", "L"]
        };
        end = trim(end, room, t, spare);
    } else {
        // So do the keys of the screen in front: the way forward, how to
        // move, and the two questions "what is this" and "is it tested".
        let first = span_width(&keys(&pairs[..pairs.len().min(4)], t, false));
        end = trim(end, width.saturating_sub(first + 2), t, &["Ctrl+P"]);
    }
    let end = keys(&end, t, true);
    let room = width.saturating_sub(span_width(&end) + 2);
    let (mut left, right) = split_x(r, width.saturating_sub(span_width(&end)) as u16);
    left.width = room as u16;
    if let Some(text) = message {
        line(f, left, 0, text, t.warn);
    } else {
        paint(f, left, 0, &keys(fit(&pairs, room, t), t, false), 0, None);
    }
    paint(f, right, 0, &end, 0, None);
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
/// A run is three steps, and the card says which one is happening.
fn progress(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let Some(worker) = &app.worker else {
        let c = Card {
            mark: "!".into(),
            tone: t.warn,
            headline: "No result to review yet".into(),
            blocks: vec![(
                vec!["No check has finished. Press r to try again.".into()],
                PROSE,
            )],
        };
        card(f, r, app, t, c);
        return;
    };
    const SPIN: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let mark = SPIN[(worker.run.elapsed().as_millis() / 120) as usize % SPIN.len()];
    let mut blocks = vec![];
    let run = worker.analysis.as_deref();
    let tests = run.is_some_and(|o| o.tests);
    let audit = run.is_some_and(|o| o.audit);
    let count = worker
        .run
        .progress()
        .filter(|s| matches!(s.unit, "patches" | "test passes"))
        .map_or(String::new(), |s| format!(" · {} of {}", s.done, s.total));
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
        blocks.push((
            vec![detail::dim(&if app.step >= 3 {
                format!("Step 3 of 3 · running your tests on each fix{count}")
            } else {
                format!("Step 2 of 3 · trying fixes in a private copy{count}")
            })],
            PROSE,
        ));
        format!("{}  {}", string(&c["code"]), string(&c["title"]))
    } else {
        let mut lines = vec![];
        let verb = match worker.name {
            "Check" => "Checking",
            "Audit" => "Auditing",
            "Read saved evidence" => "Opening",
            _ => "Working on",
        };
        if worker.checking && run.is_some() {
            lines.extend(detail::steps(audit, tests, app.step, &count));
            lines.push(String::new());
            if tests {
                lines.push(
                    "This builds the project and runs its tests, as cargo test does. Only use it on code you trust."
                        .into(),
                );
                lines.push(detail::dim("t turns tests off."));
            } else {
                lines.push(
                    "This builds the project, as cargo check does. Only use it on code you trust."
                        .into(),
                );
            }
        } else if worker.name == "Read saved evidence" {
            lines.push("Opening a saved result. Nothing is built or run.".into());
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
        lines.push(if app.opt.audit {
            "The code compiles and the audit has no suggestion, but the tests need a look.".into()
        } else {
            "The code compiles, but the tests need a look.".to_owned()
        });
        lines.push(String::new());
        lines.push(if matrix {
            detail::kv("Tests", "M shows them for each build.")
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
        let unconfirmed = counts["unconfirmed"].as_u64().unwrap_or_default();
        lines.push(match counts["sites"].as_u64() {
            None | Some(0) => {
                "BorrowMap found no place where a copy or a strict signature might be avoided."
                    .to_owned()
            }
            Some(sites) => format!(
                "BorrowMap tried {sites} place{} where a copy or a strict signature might not be needed. No change passed the compiler check.",
                if sites == 1 { "" } else { "s" }
            ),
        });
        lines.push(String::new());
        lines.push(detail::kv("Audited", &app.scope));
        if unconfirmed > 0 {
            lines.push(detail::kv(
                "! Not sure",
                &format!(
                    "{unconfirmed} place{} could not be checked. G lists {}.",
                    if unconfirmed == 1 { "" } else { "s" },
                    if unconfirmed == 1 { "it" } else { "them" }
                ),
            ));
        }
        lines.extend(detail::gaps(report, true));
        if unconfirmed > 0 {
            ("!", t.warn, "No suggestions from the audit")
        } else {
            ("✓", t.ok, "No suggestions from the audit")
        }
    } else if report["ok"] == true {
        if let Some(summary) = report["tests"]["summary"].as_str() {
            lines.push(detail::kv("Tests", summary));
        }
        lines.push(detail::kv("Checked", &app.scope));
        lines.extend(detail::gaps(report, true));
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

// Keep each reminder to one row even at the 44-column minimum.
// The first block is all a newcomer needs. The manual carries the full
// explanations and decision criteria.
const HELP: &str = "› The basics
  ↑↓       Move
  Enter    Go forward
  Esc      Go back
  e        Explain the selected fix
  a        Apply it (you see it first)
  u        Undo the last apply
  r        Check again
  x        Switch Check / Audit
  t        Tests: results, on or off
  q        Quit
  Ctrl+C   Cancel running work

› Help
  H        Open full guide
  Ctrl+P   Find an action
  L or ?   Keyboard help

› Look closer
  Tab      Next pane · Shift+Tab back
  1 2      Findings, Inspector
  3 4      Source, patch (also s p)
  B D      Previous / next fix (< >)
  d        Compare two fixes
  v or =   Equal rows in comparison
  c o      Context, compiler message
  w l z    Wrap, split (also |), zoom
  n N      Next / previous change (] [)
  i        What was checked, report ID
  y h      Copy, export HTML

› Find
  F or /   Search · Tab completes
  f b      Filters, package
  g        Jump to ID, line or path
  S v V    Sort, views, save view
  G M      Audit gaps, feature builds

› More
  W        Watch saves without tests
  Space    Mark or unmark a fix
  m C      Review or clear marks
  R        Remembered confirmations
  K        Storage and cleanup";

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
                "BorrowMap checks again each time you save a Rust file or a Cargo file.".into(),
                String::new(),
                detail::kv("Checks", &app.scope),
                detail::kv("Tests", "Watch never runs tests. Press r for one check with them."),
                detail::kv(
                    "Stops",
                    &format!(
                        "When you press W again, or apply a {} here.",
                        detail::noun_of(app.opt.audit)
                    ),
                ),
                String::new(),
                detail::dim("Each check replaces the result on screen and clears marks."),
                "This builds the project on every save, as cargo check does. Only use it on code you trust.".into(),
            ];
            let sheet = Sheet {
                title: "Watch saved files".into(),
                mode: PROSE,
                notice: None,
                foot: if app.pending_consent.is_some() {
                    keys(
                        &[
                            ("y", "start watch"),
                            (
                                "Shift+Y",
                                if area.width < 68 {
                                    "remember"
                                } else {
                                    "remember here"
                                },
                            ),
                            ("Esc", "cancel"),
                        ],
                        t,
                        false,
                    )
                } else {
                    keys(&[("y", "start watch"), ("Esc", "cancel")], t, false)
                },
                max: 84,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Consent(o) => {
            let lines = detail::consent(o, app);
            // The title asks the question that `y` answers.
            let switch = o.audit != app.opt.audit;
            let (title, yes) = match (o.audit, switch) {
                (true, true) => ("Switch to Audit?", "start audit"),
                (true, false) => ("Audit again?", "start audit"),
                (false, true) => ("Switch to Check?", "start check"),
                (false, false) => ("Check again?", "start check"),
            };
            let compact = area.width < 64;
            let mut pairs = vec![("y", yes)];
            if app.pending_consent.is_some() {
                pairs.push((
                    "Shift+Y",
                    if compact { "remember" } else { "remember here" },
                ));
            }
            pairs.push(("Esc", "cancel"));
            let sheet = Sheet {
                title: title.to_owned(),
                mode: PROSE,
                notice: None,
                foot: keys(&pairs, t, false),
                max: 84,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Why { more } => {
            let more = *more;
            let lines = detail::why(app, more);
            let fix = !app.selected().is_null();
            let audit = app.current()["kind"] == "audit";
            let title = match (fix, audit) {
                (false, _) => "About this problem",
                (true, true) => "About this suggestion",
                (true, false) => "About this fix",
            };
            let mut pairs = vec![];
            if app.apply_reason().is_none() {
                pairs.push(("a", "apply"));
            } else if fix && app.locked().is_none() {
                pairs.push(("y", "copy"));
            }
            pairs.push(("m", if more { "less" } else { "more detail" }));
            pairs.push(("t", "tests"));
            pairs.push(("Esc", "back"));
            pairs.push(("↑↓", "scroll"));
            let pairs = trim(pairs, foot_room(area, 92), t, &["↑↓", "t", "m"]);
            let sheet = Sheet {
                title: title.into(),
                mode: PROSE,
                notice: None,
                foot: keys(&pairs, t, false),
                max: 92,
            };
            app.page = text_sheet(f, area, t, sheet, &lines, (&mut app.offset, &mut app.dx));
        }
        Dialog::Tests { opt, options } => {
            let options = *options;
            let lines = detail::tests_sheet(app, opt, options);
            let listed = app.baseline_tests().is_object() || app.selected()["tests"].is_object();
            let room = foot_room(area, 88);
            let pairs = if options {
                let pairs = vec![
                    ("y", "start with these"),
                    ("Tab", "packages"),
                    ("i", "unit only"),
                    ("o", "back"),
                    ("Esc", "close"),
                ];
                // Each row of the options names its own key.
                trim(pairs, room, t, &["i", "Tab", "o"])
            } else {
                let mut pairs = vec![(
                    "t",
                    if app.tests_on {
                        "turn tests off"
                    } else {
                        "turn tests on"
                    },
                )];
                if listed {
                    pairs.push(("Enter", "every test"));
                }
                pairs.push(("o", "options"));
                pairs.push(("Esc", "back"));
                trim(pairs, room, t, &["Enter", "o"])
            };
            let sheet = Sheet {
                title: if options { "Which tests run" } else { "Tests" }.into(),
                mode: PROSE,
                notice: None,
                foot: keys(&pairs, t, false),
                max: 88,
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
    let choosing = query && app.choosing_suggestion() && !choices.is_empty();
    app.offset = app.offset.min(choices.len().saturating_sub(1));
    for (row, i) in window(choices.len(), app.offset, n).enumerate() {
        let selected = i == app.offset;
        let style = if selected && (!query || choosing) {
            t.active
        } else if selected {
            t.accent
        } else {
            t.base
        };
        line(f, main, 2 + row as u16, &choices[i].1, style);
    }
    let total = app.data.as_ref().map_or(0, |p| p.index.len());
    if !app.invalid.is_empty() && !(choosing && app.field.ends_with(':')) {
        line(f, foot, 0, &app.invalid, t.alert);
    } else if query {
        let detail = if choosing && app.field.ends_with(':') {
            "Choose a value"
        } else if app.hits.is_empty() {
            "No match"
        } else {
            string(&app.current()["title"])
        };
        line(
            f,
            foot,
            0,
            &format!("{} / {total} findings  ·  {detail}", app.hits.len()),
            if app.hits.is_empty() { t.warn } else { t.plus },
        );
    } else if let (Prompt::Values(field), Some((value, _)), Some(data)) =
        (p, choices.get(app.offset), app.data.as_ref())
    {
        // Global counts belong to the value list. This preview shows the
        // number that will remain with *all* active terms applied.
        let q = app.with_filter(field, value, false);
        match data.index.search(&q) {
            Ok(hits) => line(
                f,
                foot,
                0,
                &format!("{} / {total} with this filter  ·  {q}", hits.len()),
                t.plus,
            ),
            Err(e) => line(f, foot, 0, &e, t.warn),
        }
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
        Prompt::Query if choosing => vec![
            ("↑↓", "choose"),
            (
                "Enter",
                if choices[app.offset].1.ends_with(':') {
                    "values"
                } else {
                    "apply"
                },
            ),
            ("Esc", "back"),
            ("Tab", "insert"),
            ("Ctrl+U", "clear"),
        ],
        Prompt::Query => vec![
            ("Enter", "apply"),
            ("Esc", "restore"),
            ("Tab", "complete"),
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
        Prompt::Explore(_) => vec![("↑↓", "select"), ("Enter", "open"), ("Esc", "back")],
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
        "Selected {} · Enter chooses this {}",
        handle(&app.fixes()[selected]),
        detail::noun(app.report())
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
        ("v", "equal rows"),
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
        if !label.is_empty() && x == y && !all && !matches!(label, "Apply" | "Tests" | "Compiler") {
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
        "Apply",
        detail::label(app, a).into(),
        detail::label(app, b).into(),
    );
    let compiler = |v: &Value| detail::compile_chip(v).1;
    both("Compiler", compiler(a), compiler(b));
    let test = |f: &Value| detail::test_chip(app.report(), f).1;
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
    // The Tests row already says what the tests found.
    let notes = |f: &Value| {
        detail::warnings(f)
            .into_iter()
            .filter(|note| {
                !actions::tests_block(&f["tests"])
                    || note.strip_prefix("! ") != f["tests_label"].as_str()
            })
            .collect::<Vec<_>>()
    };
    let (mine, theirs) = (notes(a), notes(b));
    for i in 0..mine.len().max(theirs.len()) {
        let at = |v: &[String]| v.get(i).cloned().unwrap_or_default();
        both("", at(&mine), at(&theirs));
    }
    if hidden > 0 {
        out.push(detail::dim(&format!(
            "  {hidden} equal rows hidden · v shows all"
        )));
    }
    out.push(String::new());
    let left = detail::patch(a, false, 0);
    let right = detail::patch(b, false, 0);
    if columns {
        for i in 0..left.len().max(right.len()) {
            let x = left.get(i).map_or("", String::as_str);
            let y = right.get(i).map_or("", String::as_str);
            side_by_side(&mut out, x, y, cell, HANG.len());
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
            let mut rows = detail::tests(&f["tests"], detail::noun(app.report()));
            rows[0] = format!("› Tests · {} {}", handle(f), string(&f["title"]));
            out.extend(rows);
        }
    }
    out
}
