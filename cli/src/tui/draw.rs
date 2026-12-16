use super::*;
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy)]
struct Theme {
    accent: Style,
    muted: Style,
    title: Style,
    plus: Style,
    minus: Style,
    warn: Style,
    active: Style,
    chosen: Style,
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
            minus: fg(Color::Red).add_modifier(Modifier::BOLD),
            warn: fg(Color::Yellow),
            base,
            active: accent.add_modifier(Modifier::REVERSED),
            chosen: bold.add_modifier(Modifier::UNDERLINED),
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
    fn style(self, s: &str) -> Style {
        if s.starts_with('!') {
            self.warn
        } else if s.starts_with(['▶', '-']) && !s.starts_with("---") {
            self.minus
        } else if s.starts_with('+') && !s.starts_with("+++") {
            self.plus
        } else if s.starts_with('›') || s.starts_with("@@") {
            self.accent
        } else if s.starts_with('•') || s.starts_with("       ↳") {
            self.warn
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
fn inside(f: &mut Frame, r: Rect, title: &str, focus: bool, t: Theme) -> Rect {
    let b = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if focus { t.accent } else { t.muted })
        .title(Line::from(Span::styled(
            format!(" {}{} ", if focus { "▸ " } else { "" }, clean(title)),
            if focus { t.accent } else { t.title },
        )));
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
fn slice(s: &str, x: usize) -> &str {
    if x == 0 {
        return s;
    }
    let mut pos = 0;
    for (i, c) in s.char_indices() {
        if pos >= x {
            return &s[i..];
        }
        pos += c.width().unwrap_or_default();
    }
    ""
}
fn wrap_row(s: &str, width: usize) -> Vec<String> {
    let mut parts = vec![];
    let mut rem = s;
    if width < 4 {
        return vec![s.to_owned()];
    }
    loop {
        let mut used = 0;
        let mut end = 0;
        let mut word = 0;
        for (i, c) in rem.char_indices() {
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
            break;
        }
        let point = if word > 0 { word } else { end };
        parts.push(rem[..point].into());
        rem = rem[point..].trim_start();
    }
    parts.push(rem.to_owned());
    parts
}

fn rows(
    f: &mut Frame,
    area: Rect,
    t: Theme,
    lines: &[String],
    pos: &mut usize,
    x: &mut usize,
    wrap: bool,
) {
    if area.is_empty() {
        return;
    }
    let width = area.width as usize;
    let height = area.height as usize;
    let mut content = vec![];
    let mut widest = 0;
    for s in lines {
        let style = t.style(s);
        let safe = clean(s);
        if wrap {
            content.extend(wrap_row(&safe, width).into_iter().map(|s| (style, s)));
        } else {
            widest = widest.max(safe.width());
            content.push((style, safe));
        }
    }
    *pos = (*pos).min(content.len().saturating_sub(height));
    *x = (*x).min(widest.saturating_sub(width));
    for (i, (style, s)) in content.iter().skip(*pos).take(height).enumerate() {
        line(f, area, i as u16, slice(s, *x), *style);
    }
    if content.len() > height {
        let y = (*pos * (height - 1)) / content.len().saturating_sub(height).max(1);
        let rail = Rect::new(area.right(), area.y, 1, area.height);
        if rail.x < f.area().right() {
            line(f, rail, y as u16, "┃", t.accent);
        }
    }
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
    let narrow = area.width < 78 || area.height < 21;
    let wide = area.width >= 114 && area.height >= 29;
    let (header, rest) = split_y(area, 2);
    let (body, footer) = split_y(rest, rest.height - 2);
    header_rows(f, header, app, t);
    app.page = body.height.saturating_sub(4).max(1) as usize;
    if app.data.is_none() {
        waiting(f, body, app, t);
    } else if app.hits.is_empty() {
        empty(f, body, app, t);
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
        let (left, right) = split_x(body, percent(body.width, 36).clamp(39, 70));
        let height = if app.hits.len() == 1 {
            7
        } else {
            (left.height / 2).max(9)
        };
        let (a, b) = split_y(left, height);
        let (c, d) = split_y(right, percent(right.height, 46).max(9));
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
        sheet(f, area, app, t);
    }
}

fn header_rows(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let mode = if app.opt.audit { "Audit" } else { "Check" };
    let count = app.marks.len();
    let marks = if count > 0 {
        format!(" · {count} marked")
    } else {
        String::new()
    };
    let flag = if app.worker.is_some() && app.data.is_some() {
        "previous"
    } else if app.worker.is_some() {
        "running"
    } else if app.consumed.is_some() {
        "used"
    } else if app.report()["application"]["state"] == "stale" {
        "stale"
    } else if app.report()["application"].is_object() {
        "read only"
    } else if app.saved {
        "saved"
    } else {
        "local"
    };
    let id = app.id();
    let flag = if app.watch.is_some() {
        format!("watch · {flag}")
    } else {
        flag.to_owned()
    };
    let tag = if id.is_empty() || r.width < 68 {
        flag.to_string()
    } else {
        let age = detail::age(app.report());
        let suffix = if age.is_empty() || r.width < 86 {
            String::new()
        } else {
            format!(" · {age}")
        };
        format!("{} · {flag}{suffix}", cut(&id, 16))
    };
    let (a, b) = split_x(r, r.width.saturating_sub(tag.width() as u16 + 1));
    line(
        f,
        a,
        0,
        &format!(" BorrowMap  /  {}  ·  {mode}{marks}", app.project),
        t.accent,
    );
    line(
        f,
        b,
        0,
        &tag,
        if app.locked().is_some() {
            t.warn
        } else {
            t.muted
        },
    );
    if app.query.is_empty() {
        let tests = if app.report()["tests"].is_object() {
            format!("tests {}", string(&app.report()["tests"]["scope"]))
        } else if app.report()["matrix"]["verify_tests"] == true || app.opt.tests {
            "tests requested".into()
        } else {
            "tests not requested".into()
        };
        let size = list(&app.report()["selection"]["omitted"]).len();
        let omitted = if size > 0 {
            format!(" · {size} omitted")
        } else {
            String::new()
        };
        line(
            f,
            r,
            1,
            &format!(" {}{omitted} · {tests}", app.scope),
            t.base,
        );
    } else {
        let total = app.data.as_ref().map_or(0, |p| p.index.len());
        line(
            f,
            r,
            1,
            &format!(
                " / {} of {total}  ·  {}  ·  Esc clears",
                app.hits.len(),
                app.query
            ),
            t.warn,
        );
    }
}

fn footer_rows(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    if let Some(w) = &app.worker {
        let time = w.run.elapsed();
        line(
            f,
            r,
            0,
            &format!(
                " {}  {}.{:01}s  ·  {}",
                w.name,
                time.as_secs(),
                time.subsec_millis() / 100,
                app.phase
            ),
            t.accent,
        );
        line(f, r, 1, " Ctrl+C cancel   q stop & quit   ? keys", t.title);
        return;
    }
    let action = if !app.note.is_empty() {
        app.note.clone()
    } else if let Some(why) = app.locked() {
        why.to_owned()
    } else if app.data.is_none() {
        "r retry   u preview last undo".into()
    } else if app.hits.is_empty() && !app.query.is_empty() {
        "Esc clear filters   / edit query".into()
    } else if app.report()["matrix"].is_object() {
        let m = &app.report()["matrix"];
        format!(
            "M builds {}/{}{}   e evidence   G gaps   / config:m1   ·   review only",
            m["completed"],
            list(&m["rows"]).len(),
            if m["partial"] == true { " partial" } else { "" }
        )
    } else if app.hits.is_empty() {
        "i scope   t verify tests   x switch check / audit   u undo".into()
    } else if !app.marks.is_empty() {
        format!(
            "{} marked · a preview entire set   m inspect   C clear",
            app.marks.len()
        )
    } else if app.cursor.pane == Pane::Findings && app.hits.len() > 1 {
        let next = if app.fixes().is_empty() {
            "source"
        } else {
            "fixes"
        };
        format!(
            "Enter {next}   ·   {}   ·   {}",
            location(primary(app.current())),
            string(&app.current()["title"])
        )
    } else if matches!(app.cursor.pane, Pane::Patch | Pane::Source) {
        let what = if app.cursor.pane == Pane::Source {
            "[ ] pins   c context   o rustc"
        } else {
            "[ ] hunks   | split   e evidence"
        };
        format!("{what}   z maximize   w wrap   ←→ scroll")
    } else if let Some(why) = app.reason() {
        if app.selected().is_null() {
            "s source   o rustc   e evidence   ·   No verified fix".into()
        } else {
            format!("e details   ·   {why}")
        }
    } else {
        let compare = if app.fixes().len() > 1 {
            "d compare   "
        } else {
            ""
        };
        let test = if app.report()["tests"].is_object() {
            "T results"
        } else {
            "t tests"
        };
        format!(
            "#{} · {}   a preview   {compare}s source   e evidence   {test}",
            handle(app.selected()),
            detail::label(app, app.selected())
        )
    };
    let warning = app.locked().is_some()
        || !app.note.is_empty()
        || !app.marks.is_empty()
        || app.selected()["permission"] == "read-first";
    line(
        f,
        r,
        0,
        &format!(" {action}"),
        if warning { t.warn } else { t.title },
    );
    // Keep the return path visible even at the minimum supported size.
    let end = "Esc back  ? keys  q quit";
    let nav = [
        "↑↓ move  Tab pane  Enter open  / search  f filters  r check  u undo  Ctrl+P commands",
        "↑↓ move  Tab pane  Enter open  / search  f filters  r check  Ctrl+P commands",
        "↑↓ move  Tab pane  Enter open  / filter  r check",
        "↑↓ move  Tab pane  / filter",
        "↑↓ move  Tab pane",
    ]
    .into_iter()
    .find(|s| s.width() + end.width() + 3 <= r.width as usize)
    .unwrap_or("Tab pane");
    let gap = (r.width as usize).saturating_sub(nav.width() + end.width() + 2);
    let help = format!("{nav}  {end}");
    let mut spans = vec![];
    for group in help
        .trim_start()
        .split("  ")
        .filter(|s| !s.trim().is_empty())
    {
        let first = spans.is_empty();
        let (key, caption) = group.trim().split_once(' ').unwrap_or((group, ""));
        let space = if first {
            1
        } else if key == "Esc" {
            gap.max(2)
        } else {
            2
        };
        spans.push(Span::styled(
            format!("{}{key}", " ".repeat(space)),
            t.accent,
        ));
        spans.push(Span::styled(format!(" {caption}"), t.base));
    }
    f.render_widget(Line::from(spans), Rect::new(r.x, r.y + 1, r.width, 1));
}

fn waiting(f: &mut Frame, r: Rect, app: &App, t: Theme) {
    let b = inside(
        f,
        r,
        if app.worker.is_some() {
            "Workspace"
        } else {
            "No report"
        },
        true,
        t,
    );
    if let Some(c) = &app.first {
        line(
            f,
            b,
            0,
            &format!("{}  {}", string(&c["code"]), string(&c["title"])),
            t.minus,
        );
        line(f, b, 1, &location(primary(c)), t.title);
        let lines = detail::source(c, false);
        for (i, row) in lines.iter().enumerate() {
            line(f, b, i as u16 + 2, row, t.style(row));
        }
    } else {
        line(f, b, 1, &app.scope, t.title);
        line(
            f,
            b,
            3,
            if app.worker.is_none() {
                "No completed analysis. Press r to try again."
            } else if app.saved {
                "Opening saved evidence. No Cargo commands."
            } else {
                "Cargo may run build scripts and procedural macros. Use trusted workspaces."
            },
            t.base,
        );
        if app.opt.tests {
            line(
                f,
                b,
                4,
                "Tests can contact services and change data.",
                t.warn,
            );
        }
        line(f, b, 6, &app.note, t.muted);
    }
}
fn empty(f: &mut Frame, r: Rect, app: &mut App, t: Theme) {
    let filtered = !app.query.is_empty() && app.data.as_ref().is_some_and(|p| p.index.len() > 0);
    let report = app.report();
    let title = if filtered {
        "No matching findings"
    } else if app.opt.audit {
        "No confirmed audit findings"
    } else if report["ok"] == true {
        "Check passed for this selection"
    } else {
        "Compiler check incomplete"
    };
    let b = inside(f, r, title, true, t);
    let rows_content = if filtered {
        vec!["The filter hides all findings. Clear with Esc or edit with /.".into()]
    } else {
        let mut lines = detail::scope(report);
        if app.opt.audit {
            lines.push("G lists unconfirmed and unsuccessful sites.".into());
        } else {
            lines.push("x starts an audit of copies and signatures.".into());
        }
        lines
    };
    rows(
        f,
        b,
        t,
        &rows_content,
        &mut app.cursor.scroll[0],
        &mut app.cursor.x[0],
        true,
    );
}

fn pane(f: &mut Frame, r: Rect, app: &mut App, pane: Pane, t: Theme) {
    let c = app.current();
    let sel = app.selected();
    let suffix = match pane {
        Pane::Findings => format!(
            "{} / {} · {}",
            app.cursor.row + 1,
            app.hits.len(),
            app.sort.name()
        ),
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
                    format!("{ready} numbered / {total} tried")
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
        Pane::Source => {
            let lines = detail::source(app.current(), app.context);
            rows(
                f,
                b,
                t,
                &lines,
                &mut app.cursor.scroll[2],
                &mut app.cursor.x[2],
                app.wrap,
            );
        }
        Pane::Patch => patch(f, b, app, t),
    }
}

fn findings(f: &mut Frame, b: Rect, app: &App, t: Theme) {
    let height = b.height as usize;
    let compact = app.hits.len() > height / 2;
    let stride = if compact { 1 } else { 2 };
    let available = height / stride;
    for (row, i) in window(app.hits.len(), app.cursor.row, available).enumerate() {
        let hit = &app.hits[i];
        let c = item(app.report(), hit.index);
        let selected = i == app.cursor.row;
        let pin = primary(c);
        let place = location(pin);
        let place = if app.hits.len() > 1 && place.width() + 10 > b.width as usize {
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
                t.chosen
            }
        } else {
            t.base
        };
        let pos = (row * stride) as u16;
        line(f, b, pos, &format!("{marker} {code}  {place}"), style);
        if !compact {
            line(
                f,
                b,
                pos + 1,
                &format!("  {}", string(&c["title"])),
                if selected { t.title } else { t.muted },
            );
        }
        if app.hits.len() == 1 {
            let why = string(&c["cause"]);
            let text = if why.is_empty() {
                string(&c["guidance"])
            } else {
                why
            };
            for (j, s) in wrap_row(&clean(text), b.width.saturating_sub(2) as usize)
                .iter()
                .take(height.saturating_sub(2))
                .enumerate()
            {
                line(f, b, 2 + j as u16, &format!("  {s}"), t.base);
            }
        }
    }
}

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
        for (i, s) in wrap_row(string(&app.current()["guidance"]), b.width as usize)
            .iter()
            .enumerate()
        {
            line(f, b, (i + 1) as u16, s, t.base);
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
    for (i, ix) in window(choices.len(), at, height / stride).enumerate() {
        let index = choices[ix];
        let v = &app.fixes()[index];
        let selected = ix == at;
        let marked = Target::from(v).is_some_and(|v| app.marks.contains(&v));
        let mark = if marked {
            "✓"
        } else if !app.matches().contains(&index) {
            "·"
        } else if selected {
            "›"
        } else {
            " "
        };
        let id = handle(v);
        let name = format!(
            "{mark} {:>2} {}",
            if id.is_empty() { "–" } else { &id },
            string(&v["title"])
        );
        let tag = detail::label(app, v);
        let y = (i * stride) as u16;
        let style = if selected {
            if app.cursor.pane == Pane::Fixes {
                t.active
            } else {
                t.chosen
            }
        } else if !app.matches().contains(&index) {
            t.muted
        } else {
            t.base
        };
        let (left, right) = split_x(b, b.width.saturating_sub(tag.width() as u16 + 1));
        let (left, _) = split_x(left, left.width.saturating_sub(1));
        line(f, if stride > 1 { b } else { left }, y, &name, style);
        line(
            f,
            right,
            if stride > 1 { y + 1 } else { y },
            tag,
            if app.locked().is_some() {
                t.muted
            } else {
                t.permission(v)
            },
        );
        if stride > 1 {
            line(
                f,
                left,
                y + 1,
                &format!("     {}", string(&v["cost"])),
                t.muted,
            );
        }
        if stride > 2 {
            line(f, b, y + 2, &format!("     {}", detail::proof(v)), t.base);
        }
    }
}

fn patch(f: &mut Frame, b: Rect, app: &mut App, t: Theme) {
    let v = app.selected();
    if v.is_null() {
        line(f, b, 0, "No patch recorded for this finding.", t.warn);
        return;
    }
    let label = detail::label(app, v);
    line(
        f,
        b,
        0,
        &format!("{label} · {}", detail::proof(v)),
        if app.locked().is_some() {
            t.warn
        } else {
            t.permission(v)
        },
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
        &mut app.cursor.scroll[3],
        &mut app.cursor.x[3],
        app.wrap,
    );
}

const HELP: &str = "› Review a finding
    Tab / Shift+Tab    Move between panes     1–4 focus directly
    ↑↓ or j k          Move or scroll         ←→ fix or horizontal scroll
    Enter              Finding → fixes → patch → evidence
    Esc                Close, restore a pane, clear filters or go back
    z                  Maximize / restore the focused pane
    s / c / o          Source / nearby context / original rustc diagnostic
    p / | / w          Patch / split diff / toggle wrapping
    [ ]                Previous or next source pin or patch hunk
    < >                Previous or next alternative from any pane
    d                  Compare two alternatives. Enter selects, Esc returns
    e / i              Evidence and tests / workspace, selection and command
› Find and filter
    /                  Type a query. Tab completes, Ctrl+U clears, Esc cancels
    f / b              Filter picker / choose package. Ctrl+E excludes
    g                  Jump to #1, r1, :line, a path or finding text
    S / v / V          Sort / views / save workspace view
    G                  Unconfirmed and unsuccessful audit sites
    M                  Compare configurations and see omitted builds
    Ctrl+P             Search commands    y copy    h HTML export
› Change the workspace
    T                  Browse test targets and failures by name or package
    W                  Toggle refresh on save. No automatic tests
    t                  Review test scope and opt in to execution
    r / x              Fresh check without tests / switch check and audit
    Space / m / C      Mark a fix / review marks / clear marks
    a                  Preview marked edits or the current fix
    u                  Preview the last undo. Only one step is kept
    Ctrl+C             Cancel running work. When idle, interrupt the session
    q                  Quit. A completed check keeps its diagnostic status
› Evidence
    Can apply          Numbered, compiler accepted for this selection
    Read first         Numbered. Review the trade-off before applying
    Review only        No write. Check the advisory or missing evidence
    Not offered        No verified edit is available for this attempt
    Passing tests do not establish that the edited line ran.
    Filtering changes the view only. It never grants permission to apply.";

fn sheet(f: &mut Frame, area: Rect, app: &mut App, t: Theme) {
    let input = matches!(app.dialog, Some(Dialog::Input(_))) && !app.help;
    let width = if input {
        area.width.min(94)
    } else {
        area.width.min(156)
    };
    let height = if input {
        area.height.min(16)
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
    let title = if app.help {
        "Keys · BorrowMap".to_owned()
    } else {
        match app.dialog.as_ref().unwrap() {
            Dialog::Watch => "Watch saved files".into(),
            Dialog::Input(p) => app.prompt_title(p),
            Dialog::Compare { .. } => "Compare · read only".into(),
            Dialog::Info { title, .. } => title.clone(),
            Dialog::Confirm(p) => p.title.clone(),
            Dialog::Consent(o) => {
                if o.tests {
                    "Review test scope".to_owned()
                } else {
                    "Review the next check".to_owned()
                }
            }
        }
    };
    let b = inside(f, r, &title, true, t);
    let (main, keys) = split_y(b, b.height.saturating_sub(2));
    app.page = main.height.saturating_sub(1) as usize;
    if app.help {
        rows(
            f,
            main,
            t,
            &HELP.lines().map(str::to_owned).collect::<Vec<_>>(),
            &mut app.offset,
            &mut app.dx,
            true,
        );
        line(
            f,
            keys,
            1,
            "↑↓ scroll   PageUp / PageDown   Esc back",
            t.accent,
        );
        return;
    }
    match app.dialog.as_ref().unwrap() {
        Dialog::Input(p) => {
            let query = matches!(p, Prompt::Query);
            let max = main.width.saturating_sub(4) as usize;
            let text = clean(&app.field);
            line(
                f,
                main,
                0,
                &format!("› {}▏", slice(&text, text.width().saturating_sub(max))),
                t.title,
            );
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
                line(f, keys, 0, &app.invalid, t.minus);
            } else if query {
                let total = app.data.as_ref().map_or(0, |p| p.index.len());
                line(
                    f,
                    keys,
                    0,
                    &format!(
                        "{} / {total} findings  ·  {}",
                        app.hits.len(),
                        string(&app.current()["title"])
                    ),
                    t.plus,
                );
            } else if choices.is_empty()
                && !matches!(p, Prompt::Save | Prompt::Rename(_) | Prompt::Jump)
            {
                line(f, keys, 0, "No matching values.", t.warn);
            } else if !choices.is_empty() {
                line(
                    f,
                    keys,
                    0,
                    &format!(
                        "{} of {}   ·   type to search",
                        app.offset + 1,
                        choices.len()
                    ),
                    t.muted,
                );
            }
            line(
                f,
                keys,
                1,
                if query {
                    "Tab complete  Enter keep  Esc restore  Ctrl+U clear"
                } else {
                    "↑↓ select   Enter choose   Esc back"
                },
                t.accent,
            );
        }
        Dialog::Info { lines, .. } => {
            rows(f, main, t, lines, &mut app.offset, &mut app.dx, true);
            line(
                f,
                keys,
                1,
                "↑↓ scroll  PageUp / PageDown  Esc back",
                t.accent,
            );
        }
        Dialog::Confirm(p) => {
            rows(f, main, t, &p.lines, &mut app.offset, &mut app.dx, true);
            if p.required.is_empty() {
                line(
                    f,
                    keys,
                    0,
                    "Review the full diff before confirming.",
                    t.warn,
                );
                line(f, keys, 1, "y confirm   Esc cancel   ↑↓ scroll", t.accent);
            } else {
                line(
                    f,
                    keys,
                    0,
                    &format!("Type {} then Enter to apply · Esc cancels", p.required),
                    t.warn,
                );
                line(
                    f,
                    keys,
                    1,
                    &format!("› {}▏  {}", app.field, app.invalid),
                    t.accent,
                );
            }
        }
        Dialog::Watch => {
            let lines=vec![
                "Run a compiler check now and repeat after saved changes to Rust files, manifests, lockfiles and Cargo configuration.".into(),
                format!("Selection  {}",app.scope),
                "! Cargo can run build scripts and procedural macros. Trust this project first.".into(),
                "No tests on save. Use t to request tests for one run.".into(),
                "Each successful refresh replaces the snapshot and clears marks.".into(),
                "The watcher skips target, Git data, caches, links and external inputs. Stop with W. Editing through BorrowMap also stops watch.".into()
            ];
            rows(f, main, t, &lines, &mut app.offset, &mut app.dx, true);
            line(
                f,
                keys,
                1,
                "y start watch   Esc cancel   ↑↓ scroll",
                t.accent,
            );
        }
        Dialog::Consent(o) => {
            let mut lines = detail::consent(o, app);
            if app.saved {
                lines.insert(1,"! This starts a default selection in the current directory. Saved Cargo arguments are never executed.".into());
            }
            rows(f, main, t, &lines, &mut app.offset, &mut app.dx, true);
            line(
                f,
                keys,
                0,
                if o.tests {
                    "Tab scope   i unit only   ↑↓ scroll"
                } else {
                    "↑↓ scroll · replaces the previous report on success"
                },
                t.warn,
            );
            line(f, keys, 1, "y start   Esc cancel", t.accent);
        }
        Dialog::Compare {
            left,
            right,
            second,
            all,
        } => {
            let selected = if *second { *right } else { *left };
            let text = format!(
                "Selected {} · Enter chooses this fix   = equal rows",
                handle(&app.fixes()[selected])
            );
            let content = compare(
                &app.fixes()[*left],
                &app.fixes()[*right],
                *all,
                main.width as usize,
                app,
            );
            rows(f, main, t, &content, &mut app.offset, &mut app.dx, false);
            line(f, keys, 0, &text, t.warn);
            line(
                f,
                keys,
                1,
                "←→ side  ↑↓ alternative  PgUp/PgDn scroll  Esc back",
                t.accent,
            );
        }
    }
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
            format!("{label}  ")
        };
        if columns {
            let l = wrap_row(&clean(&format!("{p}{x}")), cell);
            let r = wrap_row(&clean(&format!("{p}{y}")), cell);
            for i in 0..l.len().max(r.len()) {
                let lx = l.get(i).map_or("", String::as_str);
                let ry = r.get(i).map_or("", String::as_str);
                out.push(format!("{} │ {}", detail::pad(lx, cell), ry));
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
    both(
        "",
        detail::warnings(a).join(" "),
        detail::warnings(b).join(" "),
    );
    if hidden > 0 {
        out.push(format!("  {hidden} equal rows hidden · = shows all"));
    }
    let left = detail::patch(a, false, 0);
    let right = detail::patch(b, false, 0);
    if columns {
        for i in 0..left.len().max(right.len()) {
            let x = left.get(i).map_or("", String::as_str);
            let y = right.get(i).map_or("", String::as_str);
            let l = wrap_row(x, cell);
            let r = wrap_row(y, cell);
            for j in 0..l.len().max(r.len()) {
                out.push(format!(
                    "{} │ {}",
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
            out.push(title(f));
            out.extend(detail::tests(&f["tests"]));
        }
    }
    out
}
