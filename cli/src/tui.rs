//! Keyboard-first terminal review. One selection drives source, alternatives,
//! patch, tests and permission. Cargo and file mutations live in job workers.
mod consent;
mod detail;
mod draw;
mod explore;
mod guide;
mod input;
mod job;
mod menu;
mod state;
mod views;
mod watch;

use crate::{
    args,
    engine::{self, Snapshot},
    filter::{self, handle, item, items, primary, string, Hit, Index},
    runner, storage,
    terminal::{clean, cut, location},
    Options, Result,
};
use cargo_borrowmap::{actions, apply, list, workspace};
use crossterm::{
    event::{self, Event, KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers as Mods},
    execute, terminal as tty,
};
use job::{Outcome, Prepared, Preview, Target, Task, Worker};
use ratatui::{backend::CrosstermBackend, Terminal};
use serde_json::Value;
use state::{App, Dialog, Pane, Prompt, Sort};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Guard;
impl Guard {
    fn enter() -> io::Result<Self> {
        tty::enable_raw_mode()?;
        let guard = Self;
        execute!(
            io::stdout(),
            tty::EnterAlternateScreen,
            event::EnableBracketedPaste,
            crossterm::cursor::Hide
        )?;
        Ok(guard)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            crossterm::style::ResetColor,
            crossterm::cursor::Show,
            event::DisableBracketedPaste,
            tty::LeaveAlternateScreen,
            crossterm::cursor::Show
        );
        let _ = tty::disable_raw_mode();
    }
}

pub(super) fn launch(start: &Path, opt: Options) -> Result<Option<i32>> {
    with_terminal(opt.tui, |term| interactive(term, start, opt))
}

fn with_terminal(
    explicit: bool,
    run: impl FnOnce(&mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<(i32, Option<String>)>,
) -> Result<Option<i32>> {
    let setup = || -> io::Result<_> {
        let guard = Guard::enter()?;
        let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        Ok((guard, terminal))
    };
    let (guard, mut terminal) = match setup() {
        Ok(v) => v,
        Err(_) if !explicit => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Cannot initialize the terminal ({e}). Try --plain."
            ))
        }
    };
    // Report panics after the raw terminal has been restored. Never let a
    // worker diagnostic write into the alternate screen or redraw over it.
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut terminal)));
    std::panic::set_hook(old);
    drop(terminal);
    drop(guard);
    let (status, summary) = outcome.map_err(|_| {
        "Terminal review stopped unexpectedly. Check the workspace and retry with --plain."
            .to_string()
    })??;
    // Leave a path back after restoring the user's screen. Script and
    // explicit output modes do not pass through this function.
    if let Some(summary) = summary {
        println!("BorrowMap · {}", clean(&summary));
    }
    Ok(Some(status))
}

fn interactive(
    term: &mut Terminal<CrosstermBackend<io::Stdout>>,
    start: &Path,
    opt: Options,
) -> Result<(i32, Option<String>)> {
    let signal = runner::signal();
    let mut app = App::new(start, opt);
    let mut dirty = true;
    let mut drawn = Instant::now();
    loop {
        if signal != runner::signal() {
            if let Some(job) = &app.worker {
                job.run.cancel();
            }
            return Ok((130, None));
        }
        dirty |= app.tick();
        if app.quit && app.worker.is_none() {
            break;
        }
        if dirty || (app.worker.is_some() && drawn.elapsed() >= Duration::from_millis(120)) {
            term.draw(|frame| draw::draw(frame, &mut app))
                .map_err(|e| e.to_string())?;
            drawn = Instant::now();
            dirty = false;
        }
        let delay = if app.worker.is_some() { 20 } else { 80 };
        if event::poll(Duration::from_millis(delay)).map_err(|e| e.to_string())? {
            match event::read().map_err(|e| e.to_string())? {
                Event::Key(k)
                    if k.kind == KeyEventKind::Press
                        || (k.kind == KeyEventKind::Repeat
                            && matches!(
                                k.code,
                                Key::Up
                                    | Key::Down
                                    | Key::Left
                                    | Key::Right
                                    | Key::Backspace
                                    | Key::PageUp
                                    | Key::PageDown
                                    | Key::Char('j' | 'k')
                            )) =>
                {
                    app.input(k)
                }
                Event::Paste(text) => app.paste(&text),
                Event::Resize(_, _) => {}
                _ => continue,
            }
            dirty = true;
        }
    }
    Ok((app.status, app.exit_summary()))
}

#[cfg(test)]
mod tests;
