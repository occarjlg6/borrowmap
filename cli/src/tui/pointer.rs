//! Hit regions last for one frame. A drag, keyboard input, resize, modal
//! or new result between press and release cancels the gesture.
use super::*;
use event::{MouseButton::Left, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Click {
    Key(KeyEvent),
    Menu(usize),
    Finding(usize),
    Change(usize, usize),
    Feature(usize),
    Choice(usize),
}

#[derive(Default)]
pub(super) struct Pointer {
    targets: Vec<(Rect, Click)>,
    down: Option<(u16, u16, Click)>,
    last: Option<(u16, u16, Instant)>,
}

impl Pointer {
    pub fn clear(&mut self) {
        self.down = None;
        self.targets.clear();
    }

    // The progress animation can redraw several times during a single
    // click. Keep a press on Cancel, still requiring a matching release.
    pub fn redraw(&mut self, running: bool) {
        self.targets.clear();
        if !running
            || !matches!(self.down, Some((_, _, Click::Key(k)))
            if k.code == Key::Char('c') && k.modifiers == Mods::CONTROL)
        {
            self.down = None;
        }
    }

    pub fn add(&mut self, area: Rect, click: Click) {
        if !area.is_empty() {
            self.targets.push((area, click));
        }
    }

    pub fn key(&mut self, area: Rect, code: Key) {
        self.add(area, Click::Key(KeyEvent::new(code, Mods::NONE)));
    }

    // Only the application's static shortcut labels come here. Never infer
    // actions from buffer cells, source code, report text or feature names.
    pub fn keys(&mut self, area: Rect, pairs: &[(&str, &str)]) {
        let mut x = area.x;
        for &(key, caption) in pairs {
            let width = (key.width() + usize::from(!caption.is_empty()) + caption.width()) as u16;
            if area.is_empty() || x.saturating_add(width) > area.right() {
                break;
            }
            let code = match key {
                "Enter" => Some(Key::Enter),
                "Space" => Some(Key::Char(' ')),
                "Tab" => Some(Key::Tab),
                "Esc" => Some(Key::Esc),
                "Ctrl+P" => Some(Key::Char('p')),
                "Ctrl+C" => Some(Key::Char('c')),
                k if k.len() == 1 => Some(Key::Char(k.as_bytes()[0] as char)),
                _ => None,
            };
            if let Some(code) = code {
                let mods = if key.starts_with("Ctrl+") {
                    Mods::CONTROL
                } else {
                    Mods::NONE
                };
                self.add(
                    Rect::new(x, area.y, width, 1),
                    Click::Key(KeyEvent::new(code, mods)),
                );
            }
            x = x.saturating_add(width + 3);
        }
    }

    fn hit(&self, x: u16, y: u16) -> Option<Click> {
        self.targets
            .iter()
            .rev()
            .find(|(r, _)| r.contains((x, y).into()))
            .map(|(_, click)| *click)
    }
}

impl App {
    pub fn mouse(&mut self, event: MouseEvent) -> bool {
        use MouseEventKind::*;
        let (x, y) = (event.column, event.row);
        if self.too_small || !event.modifiers.is_empty() {
            self.pointer.down = None;
            return false;
        }
        let click = match event.kind {
            Down(Left) => {
                self.pointer.down = self.pointer.hit(x, y).map(|click| (x, y, click));
                return false;
            }
            Up(Left) => {
                let Some((px, py, click)) = self.pointer.down.take() else {
                    return false;
                };
                if (px, py) != (x, y) || self.pointer.hit(x, y) != Some(click) {
                    return false;
                }
                // A double-click must not approve a new dialog or start the
                // next feature if a fast build replaced the clicked row.
                let last = self.pointer.last.replace((x, y, Instant::now()));
                if matches!(
                    click,
                    Click::Menu(_)
                        | Click::Key(KeyEvent {
                            code: Key::Char('y') | Key::Enter,
                            ..
                        })
                ) && last.is_some_and(|(cx, cy, time)| {
                    (cx, cy) == (x, y) && time.elapsed() < Duration::from_millis(450)
                }) {
                    return false;
                }
                click
            }
            ScrollUp | ScrollDown if self.worker.is_none() => {
                let key = if event.kind == ScrollUp {
                    Key::Up
                } else {
                    Key::Down
                };
                Click::Key(KeyEvent::new(key, Mods::NONE))
            }
            _ => {
                self.pointer.down = None;
                return false;
            }
        };
        self.pointer.clear();
        let key = match click {
            Click::Key(key) => key,
            Click::Menu(at) => {
                self.menu = at;
                KeyEvent::new(Key::Enter, Mods::NONE)
            }
            Click::Finding(index) => {
                self.focus(Pane::Findings);
                if index != self.cursor.row {
                    self.choose_row(index);
                }
                KeyEvent::new(Key::Enter, Mods::NONE)
            }
            Click::Change(row, fix) => {
                if row != self.cursor.row {
                    self.choose_row(row);
                }
                self.choose_fix(fix);
                KeyEvent::new(Key::Enter, Mods::NONE)
            }
            Click::Feature(at) => {
                self.offset = at;
                KeyEvent::new(Key::Char(' '), Mods::NONE)
            }
            Click::Choice(at) => {
                self.offset = at;
                self.picking = true;
                KeyEvent::new(Key::Enter, Mods::NONE)
            }
        };
        self.input(key);
        true
    }
}
