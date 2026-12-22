//! Two full-screen programs on one event loop. `steps` is the default: one
//! problem at a time, one recommended answer. `state` is the Inspector, with
//! filters, comparisons and all evidence. Cargo and file mutations live in
//! job workers.
mod consent;
mod detail;
mod draw;
mod explore;
mod guide;
mod input;
mod job;
mod menu;
mod pointer;
mod state;
mod steps;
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
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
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
        // Alone, because a console without a mouse reports an error here.
        let _ = execute!(io::stdout(), event::DisableMouseCapture);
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
    // Say this in the shell. A screen that opens to close again says less.
    if !start
        .ancestors()
        .any(|dir| dir.join("Cargo.toml").is_file())
    {
        return Err(
            "There is no Rust project here.\nGo to a folder with a Cargo.toml file and run cargo borrowmap again."
                .into(),
        );
    }
    with_terminal(opt.full_screen().is_some(), |term| {
        interactive(term, start, opt)
    })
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
    for (i, line) in summary.iter().flat_map(|s| s.lines()).enumerate() {
        let lead = if i == 0 { "BorrowMap · " } else { "  " };
        println!("{lead}{}", clean(line));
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

/// What the event loop needs from a full-screen program.
trait Screen {
    /// Collect results of running jobs. True if something changed.
    fn tick(&mut self) -> bool;
    fn draw(&mut self, frame: &mut ratatui::Frame);
    fn key(&mut self, key: KeyEvent);
    fn paste(&mut self, _: &str) {}
    fn mouse(&mut self, _: event::MouseEvent) -> bool {
        false
    }
    fn job(&self) -> Option<&Worker>;
    /// Asked to close, and no job is left.
    fn over(&self) -> bool;
}
impl Screen for App {
    fn tick(&mut self) -> bool {
        App::tick(self)
    }
    fn draw(&mut self, frame: &mut ratatui::Frame) {
        draw::draw(frame, self)
    }
    fn key(&mut self, key: KeyEvent) {
        self.input(key)
    }
    fn paste(&mut self, text: &str) {
        App::paste(self, text)
    }
    fn job(&self) -> Option<&Worker> {
        self.worker.as_ref()
    }
    fn over(&self) -> bool {
        self.quit && self.worker.is_none()
    }
}
impl Screen for steps::Steps {
    fn tick(&mut self) -> bool {
        steps::Steps::tick(self)
    }
    fn draw(&mut self, frame: &mut ratatui::Frame) {
        draw::steps::draw(frame, self)
    }
    fn key(&mut self, key: KeyEvent) {
        self.input(key)
    }
    fn mouse(&mut self, event: event::MouseEvent) -> bool {
        steps::Steps::mouse(self, event)
    }
    fn job(&self) -> Option<&Worker> {
        self.worker.as_ref()
    }
    fn over(&self) -> bool {
        steps::Steps::over(self)
    }
}

fn interactive(
    term: &mut Terminal<CrosstermBackend<io::Stdout>>,
    start: &Path,
    mut opt: Options,
) -> Result<(i32, Option<String>)> {
    let input = Input::open()?;
    let mut before = (0, None);
    if opt.steps() {
        if std::env::var("BORROWMAP_MOUSE").as_deref() != Ok("0") {
            execute!(io::stdout(), event::EnableMouseCapture).map_err(|e| e.to_string())?;
        }
        let mut steps = steps::Steps::new(start, opt.clone());
        if !drive(term, &input, &mut steps)? {
            return Ok((130, None));
        }
        before = (steps.status(), steps.summary());
        if !steps.inspect {
            return Ok(before);
        }
        // The Inspector opens on the same evidence, without a new check.
        let _ = execute!(io::stdout(), event::DisableMouseCapture);
        opt.audit = steps.ideas();
        opt.request = steps.handover().map(|id| args::Request {
            preview: true,
            compare: true,
            token: Some(id),
            ..Default::default()
        });
    }
    let mut app = App::new(start, opt);
    if !drive(term, &input, &mut app)? {
        return Ok((130, None));
    }
    // Reading the same report again does not change its verdict.
    let status = if app.saved && app.status == 0 {
        before.0
    } else {
        app.status
    };
    Ok((status, app.exit_summary().or(before.1)))
}

/// Run one program until it closes. False if the terminal went away or a
/// signal arrived, so that nobody is left to read a message.
fn drive(
    term: &mut Terminal<CrosstermBackend<io::Stdout>>,
    input: &Input,
    screen: &mut dyn Screen,
) -> Result<bool> {
    let signal = runner::signal();
    let mut dirty = true;
    let mut drawn = Instant::now();
    loop {
        if signal != runner::signal() || disconnected() {
            if let Some(job) = screen.job() {
                job.run.cancel();
            }
            return Ok(false);
        }
        dirty |= screen.tick();
        if screen.over() {
            return Ok(true);
        }
        let running = screen.job().is_some();
        if dirty || (running && drawn.elapsed() >= Duration::from_millis(120)) {
            term.draw(|frame| screen.draw(frame))
                .map_err(|e| e.to_string())?;
            drawn = Instant::now();
            dirty = false;
        }
        let delay = if running { 20 } else { 80 };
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
                    screen.key(k)
                }
                Event::Paste(text) => screen.paste(&text),
                Event::Mouse(event) => {
                    dirty |= screen.mouse(event);
                    continue;
                }
                Event::Resize(_, _) => {}
                _ => continue,
            }
            dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
