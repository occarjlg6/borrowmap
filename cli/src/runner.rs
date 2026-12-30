//! Cancellable Cargo commands. A single pipe for the test stream preserves
//! Cargo's target headers in order relative to libtest's output. Compiler
//! stdout remains a separate JSON channel.
mod stage;
use crate::terminal;
use process_wrap::std::CommandWrap;
use serde_json::Value;
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

// The signal handler only records a generation. Each operation captures
// the current generation, with its own cancellation flag and progress sink.
static SIGNAL: AtomicU64 = AtomicU64::new(0);

pub fn install() -> crate::Result<()> {
    ctrlc::set_handler(|| {
        SIGNAL.fetch_add(1, Ordering::Relaxed);
    })
    .map_err(|e| format!("Cannot install the cancellation handler ({e})"))
}
pub fn signal() -> u64 {
    SIGNAL.load(Ordering::Relaxed)
}

pub enum Event {
    Warning(String),
    Phase(String),
    Scope(Value),
    First(Value),
    /// Edits that compiled so far in the running analysis.
    Found(usize),
    /// A test failed with the chosen fixes. Parts of the choice run alone now.
    Sifting,
    Tests {
        passes: usize,
        count: usize,
        protected: Vec<String>,
    },
}

// A matrix has one budget across all rows, including their baselines,
// activity probes, compiler retries and dependency checks.
struct Budget {
    max: u64,
    seconds: u64,
    checks: AtomicU64,
    denied: AtomicBool,
}
struct State {
    stage: std::sync::Mutex<Option<stage::Stage>>,
    budget: std::sync::OnceLock<Budget>,
    signal: u64,
    cancel: AtomicBool,
    enough: AtomicBool,
    next_log: AtomicU64,
    started: Instant,
    events: Option<mpsc::SyncSender<Event>>,
}

#[derive(Clone)]
pub struct Run(Arc<State>);

impl Default for Run {
    fn default() -> Self {
        Self::new(None)
    }
}
impl Run {
    pub fn new(events: Option<mpsc::SyncSender<Event>>) -> Self {
        Self(Arc::new(State {
            stage: Default::default(),
            budget: std::sync::OnceLock::new(),
            signal: signal(),
            cancel: AtomicBool::new(false),
            enough: AtomicBool::new(false),
            next_log: AtomicU64::new(5),
            started: Instant::now(),
            events,
        }))
    }
    pub fn set_budget(&self, max: u64, seconds: u64) -> crate::Result<()> {
        self.0
            .budget
            .set(Budget {
                max,
                seconds,
                checks: AtomicU64::new(0),
                denied: AtomicBool::new(false),
            })
            .map_err(|_| "This analysis already has a configuration budget.".to_owned())
    }
    pub fn bound_reason(&self) -> Option<&'static str> {
        let b = self.0.budget.get()?;
        if b.denied.load(Ordering::Relaxed) {
            Some("Cargo check limit reached")
        } else if self.elapsed().as_secs() >= b.seconds {
            Some("Matrix time limit reached")
        } else {
            None
        }
    }
    pub fn trial_count(&self) -> u64 {
        self.0
            .budget
            .get()
            .map_or(0, |b| b.checks.load(Ordering::Relaxed))
    }
    fn reserve(&self, cmd: &Command) -> io::Result<()> {
        if let Some(b) = self.0.budget.get() {
            if let Some(reason) = self.bound_reason() {
                return Err(io::Error::other(reason));
            }
            // One worker issues commands sequentially. Keep the counter
            // stable when the next reservation would exceed the limit.
            if cmd.get_args().next().is_some_and(|arg| arg == "check") {
                if b.checks.load(Ordering::Relaxed) >= b.max {
                    b.denied.store(true, Ordering::Relaxed);
                    return Err(io::Error::other("Cargo check limit reached"));
                }
                b.checks.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(())
    }
    pub fn cancel(&self) {
        self.0.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.0.cancel.load(Ordering::Relaxed) || self.0.signal != signal()
    }
    /// Start no further trial edits. Unlike cancel, the analysis finishes
    /// with what it has and publishes that as its report.
    pub fn enough(&self) {
        self.0.enough.store(true, Ordering::Relaxed);
    }
    pub fn has_enough(&self) -> bool {
        self.0.enough.load(Ordering::Relaxed)
    }
    pub fn checkpoint(&self) -> crate::Result<()> {
        if self.cancelled() {
            return Err("Stopped. The previous report was not replaced.".into());
        }
        Ok(())
    }
    pub fn elapsed(&self) -> Duration {
        self.0.started.elapsed()
    }
    pub fn interactive(&self) -> bool {
        self.0.events.is_some()
    }
    pub fn event(&self, event: Event) {
        if let Some(tx) = &self.0.events {
            // Progress may be coalesced. The operation result travels on
            // the worker's join handle, so completion can never be dropped.
            let _ = tx.try_send(event);
        }
    }
}

struct Progress<'a> {
    run: &'a Run,
    phase: &'a str,
    tty: bool,
    visible: bool,
    next: Duration,
    quiet: bool,
}

impl<'a> Progress<'a> {
    fn new(run: &'a Run, phase: &'a str, quiet: bool) -> Self {
        if run.interactive() {
            run.event(Event::Phase(phase.to_owned()));
        }
        let tty = io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");
        Self {
            run,
            tty,
            phase,
            quiet: quiet || run.interactive(),
            visible: false,
            next: if tty {
                Duration::from_millis(400)
            } else {
                Duration::from_secs(5)
            },
        }
    }

    fn update(&mut self) {
        let time = self.run.elapsed();
        if self.quiet || time < self.next {
            return;
        }
        let seconds = time.as_secs();
        if !self.tty {
            if seconds < self.run.0.next_log.load(Ordering::Relaxed) {
                return;
            }
            self.run.0.next_log.store(seconds + 10, Ordering::Relaxed);
        }
        let phase = terminal::clean(self.phase);
        let width = if self.tty {
            terminal_size::terminal_size().map_or(80, |(w, _)| w.0.into())
        } else {
            110usize
        };
        let label = terminal::cut(&phase, width.saturating_sub(23));
        let status = format!("[borrowmap] {label}  {}:{:02}", seconds / 60, seconds % 60);
        if self.tty {
            let _ = write!(io::stderr(), "\r\x1b[2K{status}");
            self.visible = true;
        } else {
            let _ = writeln!(io::stderr(), "{status}");
        }
        self.next = time + Duration::from_secs(if self.tty { 1 } else { 10 });
    }
}
impl Drop for Progress<'_> {
    fn drop(&mut self) {
        if self.visible {
            let _ = write!(io::stderr(), "\r\x1b[2K");
        }
    }
}

// Read concurrently so neither a large compiler message nor a long-running
// test filling its output pipe can block cancellation.
fn drain(pipe: io::PipeReader, tx: mpsc::Sender<(bool, io::Result<Vec<u8>>)>, stdout: bool) {
    std::thread::spawn(move || {
        let mut bytes = vec![];
        // Bound memory if a failing harness emits an unbounded stream.
        // Closing the reader also wakes a writer stuck on a full pipe.
        const LIMIT: u64 = 128 * 1024 * 1024;
        let result = pipe.take(LIMIT + 1).read_to_end(&mut bytes).and_then(|n| {
            if n as u64 > LIMIT {
                Err(io::Error::other(
                    "Cargo output exceeded 128 MiB. Narrow the selection.",
                ))
            } else {
                Ok(bytes)
            }
        });
        let _ = tx.send((stdout, result));
    });
}

pub fn run(
    run: &Run,
    mut cmd: Command,
    purpose: &str,
    quiet: bool,
    test_timeout: Option<Duration>,
) -> io::Result<Output> {
    let stop = || io::Error::new(io::ErrorKind::Interrupted, "Cancelled");
    if run.cancelled() {
        return Err(stop());
    }
    run.reserve(&cmd)?;
    let started = Instant::now();
    let mut progress = Progress::new(run, purpose, quiet);
    cmd.stdin(std::process::Stdio::null());
    let (reader, writer) = io::pipe()?;
    let err = if test_timeout.is_some() {
        cmd.stderr(writer.try_clone()?);
        None
    } else {
        let (r, w) = io::pipe()?;
        cmd.stderr(w);
        Some(r)
    };
    cmd.stdout(writer);
    let mut group = CommandWrap::from(cmd);
    #[cfg(unix)]
    group.wrap(process_wrap::std::ProcessGroup::leader());
    #[cfg(windows)]
    group.wrap(process_wrap::std::JobObject);
    let mut child = group.spawn()?;
    drop(group); // close this process's copies of the pipe writers
    let (tx, rx) = mpsc::channel();
    if let Some(stderr) = err {
        drain(stderr, tx.clone(), false);
    }
    drain(reader, tx, true);
    let mut stdout = None;
    let mut stderr = test_timeout.map(|_| vec![]);
    let mut ended = None;
    let mut status = None;
    loop {
        if run.cancelled()
            || run.bound_reason().is_some()
            || test_timeout.is_some_and(|d| started.elapsed() >= d)
        {
            let _ = child.start_kill();
            let _ = child.wait();
            return Err(if run.cancelled() {
                stop()
            } else if let Some(reason) = run.bound_reason() {
                io::Error::other(reason)
            } else {
                io::Error::new(io::ErrorKind::TimedOut, format!("Tests timed out after {}s. Increase --test-timeout or narrow the test selection.",test_timeout.unwrap().as_secs()))
            });
        }
        progress.update();
        if stdout.is_some() && stderr.is_some() {
            if status.is_none() {
                status = child.try_wait()?;
            }
            if let Some(status) = status {
                return Ok(Output {
                    status,
                    stdout: stdout.take().unwrap(),
                    stderr: stderr.take().unwrap(),
                });
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok((out, result)) => {
                let bytes = match result {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        let _ = child.kill();
                        return Err(err);
                    }
                };
                if out {
                    stdout = Some(bytes);
                } else {
                    stderr = Some(bytes);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                return Err(io::Error::other("Cargo output ended unexpectedly"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if status.is_none() {
                    status = child.try_wait()?;
                }
                // A background descendant may keep the inherited pipe open
                // after Cargo exits. Do not lose or misattribute its output.
                if status.is_some()
                    && ended.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2)
                {
                    let _ = child.start_kill();
                    return Err(io::Error::other(
                        "A child left the Cargo output stream open",
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_backpressure_are_per_operation() {
        let (tx, rx) = mpsc::sync_channel(1);
        let first = Run::new(Some(tx));
        first.event(Event::Phase("first".into()));
        first.event(Event::Phase("dropped".into()));
        first.clone().cancel();
        assert!(first.checkpoint().is_err());
        let next = Run::default();
        assert!(next.checkpoint().is_ok());
        assert!(matches!(rx.try_recv(),Ok(Event::Phase(s)) if s=="first"));
    }
}
