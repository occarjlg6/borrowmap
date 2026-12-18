//! Keyboard-first terminal review. One selection drives source, alternatives,
//! patch, tests and permission. Cargo and file mutations live in job workers.
mod consent;
mod detail;
mod draw;
mod explore;
mod features;
mod flow;
mod guide;
mod input;
mod job;
mod menu;
mod pointer;
mod state;
mod summary;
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
use flow::Review;
use job::{Outcome, Prepared, Preview, Target, Task, Worker};
use ratatui::{backend::CrosstermBackend, Terminal};
use serde_json::Value;
use state::{App, Dialog, Pane, Prompt, Sort};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Guard {
    mouse: bool,
}
impl Guard {
    fn mouse_enabled() -> bool {
        std::env::var("BORROWMAP_MOUSE").as_deref() != Ok("0")
    }

    fn enter() -> io::Result<Self> {
        tty::enable_raw_mode()?;
        let guard = Self {
            mouse: Self::mouse_enabled(),
        };
        execute!(
            io::stdout(),
            tty::EnterAlternateScreen,
            event::EnableBracketedPaste,
            crossterm::cursor::Hide
        )?;
        if guard.mouse {
            execute!(io::stdout(), event::EnableMouseCapture)?;
        }
        Ok(guard)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if self.mouse {
            let _ = execute!(io::stdout(), event::DisableMouseCapture);
        }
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
    // Ratatui's destructor writes a warning to stderr if restoring the
    // cursor fails. When all three PTY handles close at once that write
    // itself can panic. Keep raw-mode restoration independent of it.
    let restored = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(terminal)));
    drop(guard);
    std::panic::set_hook(old);
    // A vanished terminal cannot receive an error message. Report an
    // interruption without writing to its closed stdout or stderr.
    if disconnected() {
        return Ok(Some(130));
    }
    restored.map_err(|_| "Could not restore the terminal.")?;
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

fn disconnected() -> bool {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return true;
    }
    #[cfg(unix)]
    {
        // On Darwin the PTY slave can retain its terminal attributes even
        // after the master has been closed. Only a positive hangup counts.
        // A timeout, EINTR or unsupported poll on /dev/tty is inconclusive.
        use rustix::event::{poll, PollFd, PollFlags, Timespec};
        let input = io::stdin();
        let mut fds = [PollFd::new(&input, PollFlags::IN)];
        poll(&mut fds, Some(&Timespec::default())).is_ok()
            && fds[0].revents().contains(PollFlags::HUP)
    }
    #[cfg(not(unix))]
    false
}

// Crossterm's Unix reader can spin on EOF inside poll when a terminal
// disappears. Keep it off the job-owning thread so a hangup always cancels
// and joins the active Cargo job. Request exactly one read per UI turn to
// avoid consuming input intended for the shell after quitting.
struct Input {
    requests: mpsc::Sender<Duration>,
    replies: mpsc::Receiver<io::Result<Option<Event>>>,
}
impl Input {
    fn open() -> Result<Self> {
        let (requests, reads) = mpsc::channel();
        let (write, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("borrowmap-input".into())
            .spawn(move || {
                for delay in reads {
                    let event =
                        event::poll(delay).and_then(|ready| ready.then(event::read).transpose());
                    if write.send(event).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { requests, replies })
    }

    fn next(&self, delay: Duration, signal: u64) -> Result<Option<Event>> {
        self.requests
            .send(delay)
            .map_err(|_| "Terminal input closed.")?;
        loop {
            match self.replies.recv_timeout(Duration::from_millis(120)) {
                Ok(result) => return result.map_err(|e| e.to_string()),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("Terminal input closed.".into())
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if signal != runner::signal() {
                        return Ok(None);
                    }
                    if disconnected() {
                        return Err("Terminal disconnected.".into());
                    }
                }
            }
        }
    }
}

fn interactive(
    term: &mut Terminal<CrosstermBackend<io::Stdout>>,
    start: &Path,
    opt: Options,
) -> Result<(i32, Option<String>)> {
    let signal = runner::signal();
    let input = Input::open()?;
    let mut app = App::new(start, opt);
    let mouse = Guard::mouse_enabled();
    let mut dirty = true;
    let mut drawn = Instant::now();
    loop {
        if signal != runner::signal() || disconnected() {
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
        if let Some(event) = input.next(Duration::from_millis(delay), signal)? {
            match event {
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
                Event::Mouse(event) => {
                    dirty |= mouse && app.mouse(event);
                    continue;
                }
                _ => continue,
            }
            app.pointer.clear();
            dirty = true;
        }
    }
    Ok((app.status, app.exit_summary()))
}

#[cfg(test)]
mod tests;
