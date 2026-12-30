//! One step on screen. The text explains, the decision sits below it, and a
//! trade-off never scrolls away from the button that accepts it.
use super::*;
use crate::{
    tui::steps::{
        cards::{self, Kind},
        count, Choice, Look, Sheet, Stage, Steps,
    },
    words::{self, Story},
};

/// Longer lines are harder to read, however wide the window is.
const WIDE: u16 = 92;
/// Keeps the buttons in one place from card to card.
const CARD: usize = 15;
const SPIN: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

type Row = Vec<Seg>;
type Cell = (Style, char);

/// How a page uses the height of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Roomy,
    /// No margin at the top and no line of its own for the file name.
    Tight,
    /// Not everything fits, as in the terminal panel of an editor. Leave out
    /// empty rows, and show the fix before the explanation, so that nobody
    /// accepts a change that is out of sight.
    Short,
}

#[derive(Default)]
struct Page {
    /// Scrolls when the window is too small for it.
    body: Vec<Row>,
    /// Always visible, right above the buttons.
    foot: Vec<Row>,
    /// Rows of the body that a person has to see before they can decide.
    least: usize,
}

pub(in crate::tui) fn draw(f: &mut Frame, s: &mut Steps) {
    let t = Theme::new();
    let area = f.area();
    s.pointer.redraw();
    let width = area.width.saturating_sub(4).min(WIDE);
    let choices = s.choices();
    let menu = s.is_menu();
    let places = if menu {
        list_of(&choices, width)
    } else {
        row_of(&choices, width)
    };
    let tall = places.last().map_or(0, |r| r.y + 1);
    let arrange = |space: Space| {
        let page = page(s, width as usize, space, t);
        // Rows over the header, under it, and between foot and buttons.
        let (top, under, gap) = match space {
            Space::Roomy => (1, 1, 1),
            Space::Tight => (0, 1, 1),
            Space::Short => (0, 0, 0),
        };
        let gap = if page.foot.is_empty() { 0 } else { gap };
        let taken = top + 1 + under + 1 + page.foot.len() as u16 + gap + tall;
        let room = area.height.saturating_sub(taken) as usize;
        (space, page, room, (top, under, gap))
    };
    let mut plan = arrange(if area.height > 20 {
        Space::Roomy
    } else {
        Space::Tight
    });
    for space in [Space::Tight, Space::Short] {
        if plan.1.body.len() > plan.2 {
            plan = arrange(space);
        }
    }
    let (space, page, room, (top, under, gap)) = plan;
    let fits = page.body.len() <= room;
    // The last row says how much is left.
    let seen = if fits {
        page.body.len()
    } else {
        room.saturating_sub(1)
    };
    s.hidden = width < 30 || seen < page.least.max(1);
    if s.hidden {
        line(f, area, 0, "Make this window a little bigger.", t.warn);
        return;
    }
    let left = area.x + (area.width - width) / 2;
    header(f, Rect::new(left, area.y + top, width, 1), s, space, t);
    s.view = (if fits { room } else { seen }, page.body.len());
    s.scroll = s.scroll.min(page.body.len() - seen);

    let mut y = area.y + top + 1 + under;
    let body = Rect::new(left, y, width, room as u16);
    for (y, row) in page.body.iter().skip(s.scroll).take(seen).enumerate() {
        paint(f, body, y as u16, row, 0, None);
    }
    if !fits {
        let below = page.body.len() - s.scroll - seen;
        let hint = if below > 0 {
            format!("↓ {}", count(below, "more line", "more lines"))
        } else {
            "↑ back to the start".into()
        };
        line(f, body, seen as u16, &hint, t.muted);
    }
    let card = s.stage == Stage::Choose && s.sheet.is_none();
    y += if !fits {
        room
    } else if card {
        seen.max(CARD.min(room))
    } else {
        seen
    } as u16;
    y += 1;
    for row in &page.foot {
        paint(f, Rect::new(left, y, width, 1), 0, row, 0, None);
        y += 1;
    }
    y += gap;
    for (i, (choice, place)) in choices.iter().zip(&places).enumerate() {
        let r = Rect::new(left + place.x, y + place.y, place.width, 1);
        if r.bottom() > area.bottom() {
            break;
        }
        let row = if menu {
            entry(choice, i == s.menu, place.width as usize, t)
        } else {
            button(choice, t)
        };
        let fill = (menu && i == s.menu).then_some(t.active);
        paint(f, r, 0, &row, 0, fill);
        s.pointer.add(r, choice.act);
    }
}

/// Which question is on screen.
fn place_of(s: &Steps) -> String {
    let (at, all) = s.position();
    let kind = if s.ideas() { "Idea" } else { "Problem" };
    format!("{kind} {at} of {all}")
}

fn header(f: &mut Frame, r: Rect, s: &Steps, space: Space, t: Theme) {
    let saved = !s.saves.is_empty();
    // The step on screen, counted from 0. Past the end, all are done.
    let now = match s.stage {
        Stage::Look(_) | Stage::Stuck { .. } => 0,
        Stage::Choose | Stage::Leave => 1,
        Stage::Done if saved => 3,
        Stage::Done => 1,
        _ => 2,
    };
    let still = s.stage == Stage::Done && !saved;
    let mut steps: Row = vec![];
    for (i, name) in ["Check", "Choose", "Save"].into_iter().enumerate() {
        if i > 0 {
            steps.push((t.muted, " › ".into()));
        }
        steps.push(if i < now {
            (t.plus, format!("✓ {name}"))
        } else if i == now && !still {
            (t.accent, format!("{} {name}", i + 1))
        } else {
            (t.muted, format!("{} {name}", i + 1))
        });
    }
    // A short card has no line of its own for this.
    let card = space == Space::Short && s.stage == Stage::Choose && s.sheet.is_none();
    let (name, more) = if card {
        (place_of(s), string(&primary(s.case())["file"]))
    } else {
        ("BorrowMap".into(), &*s.project)
    };
    let mut wide = span_width(&steps);
    if name.width() + 2 + wide > r.width as usize {
        steps = vec![(t.accent, format!("Step {} of 3", now.min(2) + 1))];
        wide = span_width(&steps);
    }
    let (left, right) = split_x(r, r.width - wide as u16);
    let title = vec![(t.accent, name), (t.muted, format!("  {more}"))];
    let left = Rect::new(left.x, left.y, left.width.saturating_sub(2), left.height);
    paint(f, left, 0, &title, 0, None);
    paint(f, right, 0, &steps, 0, None);
}

fn key_name(key: Key) -> String {
    match key {
        Key::Enter => "Enter".into(),
        Key::Esc => "Esc".into(),
        Key::Right => "→".into(),
        Key::Char(c) => c.to_uppercase().collect(),
        _ => String::new(),
    }
}
fn button(c: &Choice, t: Theme) -> Row {
    let key = key_name(c.key);
    if c.key == Key::Enter {
        return vec![(t.active, format!(" {key}  {} ", c.name))];
    }
    vec![(t.accent, key), (t.base, format!("  {}", c.name))]
}
/// Buttons in reading order, on a second row when the first is full.
fn row_of(choices: &[Choice], width: u16) -> Vec<Rect> {
    let t = Theme::new();
    let (mut x, mut y) = (0, 0);
    let mut out = vec![];
    for c in choices {
        let wide = (span_width(&button(c, t)) as u16).min(width);
        if x > 0 && x + wide > width {
            (x, y) = (0, y + 1);
        }
        out.push(Rect::new(x, y, wide, 1));
        x += wide + 4;
    }
    out
}
fn entry(c: &Choice, active: bool, width: usize, t: Theme) -> Row {
    let key = key_name(c.key);
    let name = cut(&c.name, width.saturating_sub(key.width() + 6));
    let gap = width.saturating_sub(name.width() + key.width() + 4);
    let (name_style, key_style) = if active {
        (t.active, t.active)
    } else {
        (t.base, t.muted)
    };
    vec![
        (
            name_style,
            format!(" {} {name}", if active { "›" } else { " " }),
        ),
        (key_style, format!("{}{key} ", " ".repeat(gap))),
    ]
}
fn list_of(choices: &[Choice], width: u16) -> Vec<Rect> {
    let long = choices.iter().map(|c| c.name.width()).max().unwrap_or(0) as u16;
    (0..choices.len() as u16)
        .map(|y| Rect::new(0, y, (long + 14).min(width), 1))
        .collect()
}

fn page(s: &Steps, width: usize, space: Space, t: Theme) -> Page {
    match s.sheet {
        Some(Sheet::More) => {
            let mut body = head("More", t.title, width, t);
            body.push(vec![]);
            body.extend(prose(
                "Nothing here is needed to fix your code.",
                t.muted,
                width,
                t,
            ));
            return Page {
                body,
                ..Page::default()
            };
        }
        Some(Sheet::Words) => {
            let mut body = head("What the Rust compiler says", t.title, width, t);
            body.push(vec![]);
            for text in string(&s.case()["rendered"]).trim_end().lines() {
                body.extend(code(text, t.base, width, 0));
            }
            return Page {
                body,
                ..Page::default()
            };
        }
        None => {}
    }
    match &s.stage {
        Stage::Look(look) => looking(s, *look, width, t),
        Stage::Choose => card(s, width, space, t),
        Stage::Save => saving(s, width, t),
        Stage::Undo => Page {
            body: busy(s, "Putting your files back", width, t),
            ..Page::default()
        },
        Stage::Failing {
            names,
            unsure,
            again,
        } => failing(s, names, (*unsure, *again), width, t),
        Stage::Untested(reason) => {
            let mut body = head("Your tests gave no result", t.warn, width, t);
            body.extend(prose(reason, t.base, width, t));
            body.push(vec![]);
            body.extend(prose("Nothing has been saved yet.", t.base, width, t));
            Page {
                body,
                ..Page::default()
            }
        }
        Stage::Leave => {
            let n = s.numbers().len();
            let mut body = head("Quit without saving?", t.title, width, t);
            let text = format!(
                "You said yes to {}. Nothing has been saved yet.",
                count(n, "fix", "fixes")
            );
            body.extend(prose(&text, t.base, width, t));
            Page {
                body,
                ..Page::default()
            }
        }
        Stage::Done => done(s, width, t),
        Stage::Stuck { title, lines } => {
            let mut body = head(title, t.alert, width, t);
            body.push(vec![]);
            for text in lines {
                body.extend(prose(text, t.base, width, t));
            }
            Page {
                body,
                ..Page::default()
            }
        }
    }
}

fn join(cells: &[Cell]) -> Row {
    let mut row: Row = vec![];
    for (style, c) in cells {
        match row.last_mut() {
            Some((last, text)) if last == style => text.push(*c),
            _ => row.push((*style, c.to_string())),
        }
    }
    row
}
/// Break cells into rows. Text drops the space it breaks at, code keeps it.
fn fold(cells: &[Cell], width: usize, text: bool) -> Vec<Row> {
    let width = width.max(1);
    let mut rows = vec![];
    let mut start = 0;
    while start < cells.len() {
        let (mut used, mut end, mut space) = (0, start, None);
        while let Some((_, c)) = cells.get(end) {
            used += c.width().unwrap_or_default();
            if used > width {
                break;
            }
            if *c == ' ' && end > start {
                space = Some(end);
            }
            end += 1;
        }
        if end < cells.len() && cells[end].1 != ' ' {
            let half = start + (end - start) / 2;
            end = space.filter(|at| text || *at > half).unwrap_or(end);
        }
        end = end.max(start + 1);
        rows.push(join(&cells[start..end]));
        start = end;
        while text && cells.get(start).is_some_and(|(_, c)| *c == ' ') {
            start += 1;
        }
    }
    if rows.is_empty() {
        rows.push(vec![]);
    }
    rows
}
/// A sentence. Code between backticks gets a colour of its own, and keeps
/// its backticks where there is no colour.
fn prose(text: &str, base: Style, width: usize, t: Theme) -> Vec<Row> {
    let text = clean(text);
    let color = t.plus.fg.is_some();
    let paired = text.matches('`').count().is_multiple_of(2);
    let mut inside = false;
    let mut cells = vec![];
    for c in text.chars() {
        if c == '`' && paired {
            inside = !inside;
            if color {
                continue;
            }
        }
        let style = if inside && color {
            base.fg(Color::Cyan)
        } else {
            base
        };
        cells.push((style, c));
    }
    fold(&cells, width, true)
}
fn head(text: &str, style: Style, width: usize, t: Theme) -> Vec<Row> {
    prose(text, style.add_modifier(Modifier::BOLD), width, t)
}
/// Rows that continue under their own text, not under the mark.
fn marked(mark: &str, style: Style, text: Vec<Row>) -> Vec<Row> {
    let blank = " ".repeat(mark.width());
    text.into_iter()
        .enumerate()
        .map(|(i, row)| {
            let lead = if i == 0 { mark } else { &blank };
            [vec![(style, lead.to_owned())], row].concat()
        })
        .collect()
}
fn note(warn: bool, text: &str, width: usize, t: Theme) -> Vec<Row> {
    let (mark, style) = if warn {
        ("! ", t.warn)
    } else {
        ("· ", t.muted)
    };
    marked(mark, style, prose(text, style, width - 2, t))
}
fn code(text: &str, style: Style, width: usize, indent: usize) -> Vec<Row> {
    let cells: Vec<_> = clean(text).chars().map(|c| (style, c)).collect();
    let rows = fold(&cells, width.saturating_sub(indent), false);
    marked(&" ".repeat(indent), style, rows)
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
/// A running title, with the time on the right.
fn busy(s: &Steps, title: &str, width: usize, t: Theme) -> Vec<Row> {
    let time = s
        .worker
        .as_ref()
        .map(|w| w.run.elapsed())
        .unwrap_or_default();
    let spin = SPIN[(time.as_millis() / 120) as usize % SPIN.len()];
    let stopping = s.worker.as_ref().is_some_and(|w| w.run.cancelled());
    let title = if stopping { "Stopping" } else { title };
    let gap = width.saturating_sub(title.width() + 2 + 6);
    vec![vec![
        (t.accent, format!("{spin} ")),
        (t.title, title.to_owned()),
        (t.muted, format!("{}{:>6}", " ".repeat(gap), clock(time))),
    ]]
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Done,
    Now,
    Later,
}
fn item(state: State, text: &str, more: &str, t: Theme) -> Row {
    let (mark, tone, style) = match state {
        State::Done => ("✓", t.ok, t.base),
        State::Now => ("›", t.accent, t.title),
        State::Later => ("·", t.muted, t.muted),
    };
    vec![
        (tone, format!("  {mark} ")),
        (style, text.to_owned()),
        (t.muted, format!("  {more}")),
    ]
}

fn place(c: &Value) -> String {
    let p = primary(c);
    format!("{}, line {}", string(&p["file"]), p["line"])
}

fn looking(s: &Steps, look: Look, width: usize, t: Theme) -> Page {
    use State::*;
    let title = match look {
        Look::Check => "Checking your code",
        Look::Ideas => "Looking for things to clean up",
        Look::Again => "Checking what is left",
    };
    let mut body = busy(s, title, width, t);
    body.push(vec![]);
    let trial = s.worker.as_ref().and_then(|w| w.run.progress());
    let tried = trial.map_or_else(String::new, |p| format!("{} of {} tried", p.done, p.total));
    if look == Look::Ideas {
        if s.compiles == Some(true) {
            body.push(item(Done, "Your code compiles. Nothing is broken.", "", t));
        }
        let first = "building a copy first";
        let mut more = if trial.is_some() { tried } else { first.into() };
        if s.found > 0 {
            more += &format!(", {} worked", s.found);
        }
        body.push(item(Now, "Try small cleanups on a copy", &more, t));
    } else if let Some(c) = &s.first {
        body.push(item(Done, "Rust found a problem", "", t));
        let story = words::story(c);
        body.extend(marked(
            "    ",
            t.base,
            prose(&story.title, t.base, width - 4, t),
        ));
        body.push(vec![(t.muted, format!("    {}", place(c)))]);
        body.push(item(Now, "Try fixes on a copy", &tried, t));
    } else {
        body.push(item(Now, "Ask Rust what is wrong", "", t));
        body.push(item(Later, "Try fixes on a copy", "", t));
    }
    let mut foot = vec![];
    for text in [&s.notice, &s.warning] {
        if !text.is_empty() {
            foot.extend(note(true, text, width, t));
        }
    }
    let calm = "Nothing in your files changes until you say so.";
    foot.extend(prose(calm, t.muted, width, t));
    Page {
        body,
        foot,
        ..Page::default()
    }
}

fn card(s: &Steps, width: usize, space: Space, t: Theme) -> Page {
    let (Some(card), c, f) = (s.card(), s.case(), s.fix()) else {
        return Page::default();
    };
    let (roomy, short) = (space == Space::Roomy, space == Space::Short);
    let file = string(&primary(c)["file"]);
    let own_row = || roomy.then(|| vec![(t.muted, file.to_owned())]);
    let mut body = vec![];
    if !short {
        let mut label = place_of(s);
        if !roomy {
            label += &format!(" · {file}");
        }
        body.push(vec![(t.muted, label)]);
    }
    if !s.notice.is_empty() {
        body.extend(note(true, &s.notice, width, t));
    }
    let story = words::story(c);
    body.extend(head(&story.title, t.base, width, t));

    let mut why = vec![];
    if !story.why.is_empty() {
        why.extend(prose(&story.why, t.base, width, t));
    }
    // The line of an idea is the line that changes. Show it once.
    let once = s.ideas() && !f.is_null();
    if !once {
        why.push(vec![]);
        why.extend(own_row());
        why.extend(marks(&story, width, t));
    }

    let mut answer = vec![];
    let mut change_at = 0;
    if card.kind == Kind::Open {
        let title = "BorrowMap has no fix for this one";
        answer.extend(head(title, t.base, width, t));
        answer.extend(prose(&words::advice(c), t.base, width, t));
    } else {
        let picks = card.picks.len();
        let label = match picks {
            1 => "The fix".into(),
            n => format!("Fix {} of {n}", card.pick + 1),
        };
        let title = words::fix(c, f);
        if short {
            answer.extend(head(&format!("{label}: {title}"), t.base, width, t));
        } else {
            let mut label = vec![(t.muted, label)];
            if picks > 1 && card.pick == 0 && card.dropped == 0 && card.kind == Kind::Offer {
                label.push((t.muted, " · ".into()));
                label.push((t.plus, "recommended".into()));
            }
            answer.push(label);
            answer.extend(head(&title, t.base, width, t));
            if once {
                answer.extend(own_row());
            }
        }
        change_at = answer.len();
        answer.extend(change(string(&f["patch"]), width, t));
    }
    // A decision needs the start of the change, or all of the title.
    let least = if short {
        body.len() + answer.len().min(change_at + 1)
    } else {
        0
    };
    let (first, second) = if short { (answer, why) } else { (why, answer) };
    body.extend(first);
    if !second.is_empty() {
        body.push(vec![]);
        body.extend(second);
    }

    let mut foot = vec![];
    match card.kind {
        Kind::Open => {
            let text = "Change it in your editor, then check again.";
            foot.extend(note(false, text, width, t));
        }
        Kind::ByHand => {
            let text = format!("This one is for you to do. {}", words::by_hand(f));
            foot.extend(note(true, &text, width, t));
        }
        Kind::Offer => {
            for n in words::notes(c, f) {
                foot.extend(note(n.warn, &n.text, width, t));
            }
            let proof = if short {
                "Tried on a copy."
            } else if s.ideas() {
                "Tried on a copy: your code still compiles."
            } else if f["remaining"].as_u64().unwrap_or(0) > 0 {
                "Tried on a copy: this problem is gone."
            } else {
                "Tried on a copy: your code compiles."
            };
            let tests = if s.tests {
                "Your tests run before it is saved."
            } else {
                "Your tests will not run."
            };
            let text = prose(&format!("{proof} {tests}"), t.muted, width - 2, t);
            foot.extend(marked("✓ ", t.ok, text));
        }
    }
    Page { body, foot, least }
}

const GUTTER: usize = 7;
/// Spaces only, so that a cut there never splits a wider character.
fn indent(text: &str) -> usize {
    text.len() - text.trim_start_matches(' ').len()
}
/// The lines that matter, with a few words on what each one does.
fn marks(story: &Story, width: usize, t: Theme) -> Vec<Row> {
    let source: Vec<String> = story
        .marks
        .iter()
        .map(|m| clean(string(&m.pin["text"])))
        .collect();
    let shift = source.iter().map(|s| indent(s)).min().unwrap_or(0);
    let room = width.saturating_sub(GUTTER);
    let long = source.iter().map(|s| s[shift..].width()).max().unwrap_or(0);
    let column = long.min(room * 3 / 5);
    let quiet = if t.plus.fg.is_some() {
        t.base.fg(Color::Cyan)
    } else {
        t.muted
    };
    let mut rows: Vec<Row> = vec![];
    let mut before = None;
    for (mark, text) in story.marks.iter().zip(&source) {
        let number = mark.pin["line"].as_u64().unwrap_or_default();
        if before.is_some_and(|n| number > n + 1) {
            rows.push(vec![(t.muted, "     ⋮".into())]);
        }
        before = Some(number);
        let tone = if mark.main { t.alert } else { quiet };
        let edge = if mark.main { tone } else { t.muted };
        // Underline what the message is about. Columns count characters of
        // the original line, in which a tab is one.
        let at = |field: &str| mark.pin[field].as_u64().unwrap_or(0) as usize;
        let end = if mark.pin["end_line"].as_u64().is_some_and(|n| n > number) {
            usize::MAX
        } else {
            at("end_col")
        };
        let strong = tone.add_modifier(Modifier::UNDERLINED);
        let mut cells: Vec<Cell> = vec![];
        for (col, c) in (1..).zip(string(&mark.pin["text"]).chars()) {
            let style = if (at("col")..end).contains(&col) && !c.is_whitespace() {
                strong
            } else {
                t.base
            };
            cells.extend(clean(&c.to_string()).chars().map(|c| (style, c)));
        }
        cells.drain(..shift.min(cells.len()));
        let gutter = vec![(edge, format!("{number:>4} │ "))];
        let wide = text[shift..].width();
        let label = clean(&mark.label);
        let beside = column.max(wide) + 3 + label.width() <= room;
        let mut folded = fold(&cells, room, false).into_iter();
        let mut row = [gutter, folded.next().unwrap_or_default()].concat();
        if beside {
            let gap = " ".repeat(column.max(wide) - wide + 3);
            row.push((tone, format!("{gap}{label}")));
        }
        rows.push(row);
        for more in folded {
            rows.push([vec![(edge, "     │ ".into())], more].concat());
        }
        if !beside && !label.is_empty() {
            rows.push(vec![
                (edge, "     │ ".into()),
                (tone, format!("  ↑ {label}")),
            ]);
        }
    }
    rows
}

/// Where two versions of a line differ, as a range of characters in each.
fn differs(a: &str, b: &str) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let (a, b): (Vec<_>, Vec<_>) = (a.chars().collect(), b.chars().collect());
    let same = |x: &(&char, &char)| x.0 == x.1;
    let head = a.iter().zip(&b).take_while(same).count();
    let most = a.len().min(b.len()) - head;
    let tail = a.iter().rev().zip(b.iter().rev()).take(most);
    let tail = tail.take_while(same).count();
    // Two lines with little in common are easier to read as a whole.
    (2 * (head + tail) >= a.len().min(b.len()))
        .then(|| (head..a.len() - tail, head..b.len() - tail))
}
fn change(patch: &str, width: usize, t: Theme) -> Vec<Row> {
    use cards::Row::{File, New, Old, Same};
    let source = cards::rows(patch);
    let files = source.iter().filter(|r| matches!(r, File(_))).count();
    let text = |row: &cards::Row| match row {
        Old(_, s) | New(_, s) | Same(_, s) => clean(s),
        File(_) => String::new(),
    };
    let shift = source
        .iter()
        .map(text)
        .filter(|s| !s.trim().is_empty())
        .map(|s| indent(&s))
        .min()
        .unwrap_or(0);
    let mut rows = vec![];
    let mut i = 0;
    while i < source.len() {
        if let File(path) = &source[i] {
            // One file needs no name. The code above comes from it.
            if files > 1 {
                rows.push(vec![(t.muted, (*path).to_owned())]);
            }
            i += 1;
            continue;
        }
        let room = width.saturating_sub(GUTTER);
        if let Same(number, _) = &source[i] {
            let line = text(&source[i]);
            let cells: Vec<Cell> = line.chars().skip(shift).map(|c| (t.muted, c)).collect();
            for (n, part) in fold(&cells, room, false).into_iter().enumerate() {
                let lead = if n == 0 {
                    format!("{number:>4}   ")
                } else {
                    " ".repeat(GUTTER)
                };
                rows.push([vec![(t.muted, lead)], part].concat());
            }
            i += 1;
            continue;
        }
        let old = source[i..]
            .iter()
            .take_while(|r| matches!(r, Old(..)))
            .count();
        let new = source[i + old..]
            .iter()
            .take_while(|r| matches!(r, New(..)))
            .count();
        for (k, row) in source[i..i + old + new].iter().enumerate() {
            let line = text(row);
            let twin = if k < old { i + k + old } else { i + k - old };
            let range = (old == new)
                .then(|| differs(&line, &text(&source[twin])))
                .flatten()
                .map(|(mine, _)| mine);
            let (sign, tone, number) = match row {
                Old(n, _) => ('-', t.minus, *n),
                New(n, _) => ('+', t.plus, *n),
                File(_) | Same(..) => continue,
            };
            let strong = tone.add_modifier(Modifier::BOLD);
            let cells: Vec<Cell> = line
                .chars()
                .enumerate()
                .skip(shift)
                .map(|(n, c)| match &range {
                    Some(r) if !r.contains(&n) => (t.base, c),
                    Some(_) => (strong, c),
                    None => (tone, c),
                })
                .collect();
            for (n, part) in fold(&cells, room, false).into_iter().enumerate() {
                let lead = if n == 0 {
                    vec![
                        (t.muted, format!("{number:>4} ")),
                        (strong, format!("{sign} ")),
                    ]
                } else {
                    vec![(t.muted, " ".repeat(GUTTER))]
                };
                rows.push([lead, part].concat());
            }
        }
        i += (old + new).max(1);
    }
    rows
}

fn saving(s: &Steps, width: usize, t: Theme) -> Page {
    use State::*;
    let n = s.numbers().len();
    let mut body = busy(s, &format!("Saving {}", count(n, "fix", "fixes")), width, t);
    body.push(vec![]);
    let first = if n == 1 {
        "Try the fix on a copy"
    } else {
        "Try the fixes together on a copy"
    };
    let state = if s.testing { Done } else { Now };
    body.push(item(state, first, "", t));
    if s.tested {
        let text = if s.sifting {
            "A test failed. Find out which fix it is"
        } else {
            "Run your tests"
        };
        body.push(item(if s.testing { Now } else { Later }, text, "", t));
    }
    body.push(item(Later, "Write the change to your files", "", t));
    let calm = "Nothing is written before the rest is done.";
    Page {
        body,
        foot: prose(calm, t.muted, width, t),
        ..Page::default()
    }
}

fn failing(
    s: &Steps,
    names: &[String],
    (unsure, again): (bool, bool),
    width: usize,
    t: Theme,
) -> Page {
    let n = names.len().max(1);
    let verb = if n == 1 { "fails" } else { "fail" };
    let fix = if s.numbers().len() == 1 {
        "this fix"
    } else {
        "these fixes"
    };
    let title = format!("{} {verb} with {fix}", count(n, "test", "tests"));
    let mut body = head(&title, t.warn, width, t);
    for name in names.iter().take(4) {
        body.push(vec![(t.base, format!("  {name}"))]);
    }
    if names.len() > 4 {
        body.push(vec![(t.muted, format!("  and {} more", names.len() - 4))]);
    }
    body.push(vec![]);
    let text = if again {
        "The same happened with the other fix, so the fix is probably not the reason. Take a look at the test itself."
    } else if unsure {
        "Your code compiles with it. The test may have failed before, too. BorrowMap can't tell, because the code did not compile then."
    } else {
        "It passed before, so the change does more than it should."
    };
    body.extend(prose(text, t.base, width, t));
    body.extend(prose("Nothing has been saved yet.", t.base, width, t));
    Page {
        body,
        ..Page::default()
    }
}

fn done(s: &Steps, width: usize, t: Theme) -> Page {
    let open: Vec<_> = s.open().collect();
    let left = open.len() + s.others().len();
    let saved: usize = s.saves.iter().map(|x| x.fixes.len()).sum();
    let fixes = count(saved, "fix", "fixes");
    let (good, title) = match s.compiles {
        _ if s.undone && saved > 0 => {
            let stay = if saved == 1 {
                "This fix stays:"
            } else {
                "These fixes stay:"
            };
            (true, format!("The last save is undone. {stay}"))
        }
        _ if s.undone => (true, "Undone. Your files are as they were.".to_owned()),
        Some(true) if saved > 0 => (true, format!("Saved {fixes}. Your code compiles.")),
        Some(true) if s.tidy() && s.small.is_empty() => (
            true,
            "Your code compiles, and there is nothing to clean up.".into(),
        ),
        Some(true) if !s.cards.is_empty() || !s.left_out.is_empty() => {
            (true, "Your code compiles. Nothing was changed.".into())
        }
        Some(true) => (true, "Your code compiles. There is nothing to fix.".into()),
        Some(false) if saved > 0 => (false, format!("Saved {fixes}. There is more to fix.")),
        Some(false) if s.open().next().is_none() => (
            false,
            "Rust found a problem that BorrowMap can't fix".into(),
        ),
        Some(false) => (false, "Nothing was changed.".into()),
        None if saved > 0 => (true, format!("Saved {fixes}. The rest was not checked.")),
        None => (false, "Stopped. Nothing was changed.".into()),
    };
    let (mark, tone) = if good { ("✓ ", t.ok) } else { ("! ", t.warn) };
    let mut body = marked(mark, tone, head(&title, t.base, width - 2, t));
    let under = |text: &str, style: Style| marked("  ", t.base, prose(text, style, width - 2, t));
    let counts = &s.report()["audit_counts"];
    let number = |field: &str| counts[field].as_u64().unwrap_or(0);
    let tried = number("sites").saturating_sub(number("unconfirmed") + number("untried"));
    let search = match tried {
        _ if !s.tidy() => None,
        0 if saved == 0 => None,
        0 => Some("BorrowMap found nothing to clean up.".to_owned()),
        1 => Some("BorrowMap tried 1 small cleanup on a copy. It is not a sure win.".into()),
        n => Some(format!(
            "BorrowMap tried {n} small cleanups on a copy. None of them is a sure win."
        )),
    };
    if !s.saves.is_empty() {
        body.push(vec![]);
        for save in &s.saves {
            for fix in &save.fixes {
                body.extend(marked("  · ", t.muted, prose(fix, t.base, width - 4, t)));
            }
        }
        let mut files: Vec<_> = s.saves.iter().flat_map(|x| &x.files).cloned().collect();
        files.sort();
        files.dedup();
        body.extend(under(&format!("Changed: {}", files.join(", ")), t.muted));
        if let Some(tests) = s.tests_line() {
            body.push(vec![]);
            body.extend(under(tests, t.base));
        }
    }
    if let Some(text) = search {
        body.push(vec![]);
        body.extend(under(&text, t.base));
    }
    if !s.left_out.is_empty() {
        body.push(vec![]);
        body.extend(under("Left out:", t.muted));
        for text in &s.left_out {
            body.extend(marked("  · ", t.muted, prose(text, t.base, width - 4, t)));
        }
    }
    if left > 0 {
        body.push(vec![]);
        let verb = if left == 1 { "is" } else { "are" };
        let title = format!("{} {verb} still open:", count(left, "problem", "problems"));
        body.extend(under(&title, t.muted));
        let own = open.iter().map(|(card, c)| {
            // The card said what to do. Someone who is about to do it needs
            // that here as well.
            let advice = match card.kind {
                Kind::Open => words::advice(c),
                _ => String::new(),
            };
            (words::story(c).title, place(c), advice)
        });
        let other = s.others().iter().map(|c| {
            let title = words::sentence(string(&c["title"]));
            (title, place(c), String::new())
        });
        for (title, place, advice) in own.chain(other).take(5) {
            body.extend(marked("  · ", t.muted, prose(&title, t.base, width - 4, t)));
            body.push(vec![(t.muted, format!("    {place}"))]);
            if !advice.is_empty() {
                body.extend(marked("    ", t.base, prose(&advice, t.base, width - 4, t)));
            }
        }
        if left > 5 {
            body.push(vec![(t.muted, format!("    and {} more", left - 5))]);
        }
        if !s.others().is_empty() {
            body.push(vec![]);
            let text = "Rust may not look for borrow problems until errors like this are gone. Repair them in your editor, then check again.";
            body.extend(under(text, t.base));
        }
    }
    Page {
        body,
        ..Page::default()
    }
}
