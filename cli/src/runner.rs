//! Cancellable Cargo commands. A single pipe for the test stream preserves
//! Cargo's target headers in order relative to libtest's output. Compiler
//! stdout remains a separate JSON channel.
use crate::terminal;
use process_wrap::std::CommandWrap;
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

static CANCEL: AtomicBool = AtomicBool::new(false);
static NEXT_LOG: AtomicU64 = AtomicU64::new(5);
static START: OnceLock<Instant> = OnceLock::new();

pub fn install() -> crate::Result<()> {
    START.get_or_init(Instant::now);
    ctrlc::set_handler(|| CANCEL.store(true, Ordering::Relaxed))
        .map_err(|e| format!("Cannot install the cancellation handler ({e})"))
}

pub fn cancelled() -> bool {
    CANCEL.load(Ordering::Relaxed)
}

pub fn checkpoint() -> crate::Result<()> {
    if cancelled() {
        return Err("Analysis stopped. The previous report was not replaced.".into());
    }
    Ok(())
}

pub fn elapsed() -> Duration {
    START.get_or_init(Instant::now).elapsed()
}

struct Progress<'a> {
    phase: &'a str,
    tty: bool,
    visible: bool,
    next: Duration,
    quiet: bool,
}

impl<'a> Progress<'a> {
    fn new(phase: &'a str, quiet: bool) -> Self {
        let tty = io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");
        Self {
            tty,
            phase,
            quiet,
            visible: false,
            next: if tty {
                Duration::from_millis(400)
            } else {
                Duration::from_secs(5)
            },
        }
    }

    fn update(&mut self) {
        let time = elapsed();
        if self.quiet || time < self.next {
            return;
        }
        let seconds = time.as_secs();
        if !self.tty {
            if seconds < NEXT_LOG.load(Ordering::Relaxed) {
                return;
            }
            NEXT_LOG.store(seconds + 10, Ordering::Relaxed);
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
    mut cmd: Command,
    purpose: &str,
    quiet: bool,
    test_timeout: Option<Duration>,
) -> io::Result<Output> {
    let stop = || io::Error::new(io::ErrorKind::Interrupted, "Cancelled");
    if cancelled() {
        return Err(stop());
    }
    let started = Instant::now();
    let mut progress = Progress::new(purpose, quiet);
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
        if cancelled() || test_timeout.is_some_and(|d| started.elapsed() >= d) {
            let _ = child.start_kill();
            let _ = child.wait();
            return Err(if cancelled() {
                stop()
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
