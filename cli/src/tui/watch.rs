//! Optional, session-local source monitoring. This observer never executes
//! Cargo. The main loop schedules at most one compiler refresh after a quiet
//! interval, using options from the live session only.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

const POLL: Duration = Duration::from_millis(250);
const QUIET: Duration = Duration::from_millis(400);

pub(super) struct Watch {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<()>>>,
    events: mpsc::Receiver<Instant>,
    pub pending: Option<Instant>,
    scope: Option<String>,
}

impl Watch {
    fn start(root: PathBuf, scope: Option<String>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let (send, events) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("borrowmap-files".into())
            .spawn(move || {
                let done = || cancelled.load(Ordering::Acquire);
                let mut last = None;
                while !done() {
                    let next = workspace::inventory(&root, done)?;
                    if last.as_ref().is_some_and(|old| old != &next) {
                        let _ = send.try_send(Instant::now());
                    }
                    last = Some(next);
                    thread::park_timeout(POLL);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stop,
            thread: Some(thread),
            events,
            pending: None,
            scope,
        })
    }
    fn stop(&mut self) -> Result<()> {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            t.join()
                .map_err(|_| "File observer stopped unexpectedly.")??;
        }
        Ok(())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

impl App {
    pub fn toggle_watch(&mut self) {
        if self.watch.take().is_some() {
            self.note = "Watch off. Press r to refresh manually.".into();
        } else if self.opt.matrix || self.report()["matrix"].is_object() {
            self.note = "Use r for a matrix refresh. Watch runs single configurations only.".into();
        } else if self.worker.is_some() || self.data.is_none() || self.saved {
            self.note = "Watch needs a completed live check. Refresh with r first.".into();
        } else {
            self.ask(Dialog::Watch);
        }
    }

    pub fn begin_watch(&mut self, scope: Option<String>) {
        self.close();
        match Watch::start(self.root().to_owned(), scope) {
            Ok(w) => {
                self.watch = Some(w);
                // Establish a fresh reference even if the editor saved before
                // the observer acquired its first metadata sample.
                self.verify_without_tests();
            }
            Err(e) => self.info("Watch unavailable", vec![e]),
        }
    }

    pub fn poll_watch(&mut self) -> bool {
        let Some(w) = self.watch.as_mut() else {
            return false;
        };
        if w.thread.as_ref().is_none_or(|t| t.is_finished()) {
            let reason = w
                .stop()
                .err()
                .unwrap_or_else(|| "File observer stopped.".into());
            self.watch = None;
            self.note = format!("Watch off · {reason}");
            return true;
        }
        if let Ok(at) = w.events.try_recv() {
            w.pending = Some(at);
            self.note = "Workspace changed · checking after saves stop.".into();
            return true;
        }
        if w.pending.is_none_or(|at| at.elapsed() < QUIET)
            || self.quit
            || self.worker.is_some()
            || self.dialog.is_some()
            || self.help
            || self.reader.is_some()
            || self.too_small
        {
            return false;
        }
        w.pending = None;
        if let Some(known) = w.scope.clone() {
            if self
                .approval_scope(apply::consent::Action::Watch, &self.opt)
                .as_ref()
                != Ok(&known)
            {
                self.watch = None;
                self.ask(Dialog::Watch);
                self.note = "Build scope changed · review before restarting Watch.".into();
                return true;
            }
        }
        self.verify_without_tests();
        true
    }

    fn verify_without_tests(&mut self) {
        let mut opt = self.opt.clone();
        opt.tests = false;
        opt.test_scope = args::TestScope::Selected;
        opt.test_timeout = None;
        opt.unit_only = false;
        opt.request = None;
        opt.gaps = false;
        opt.filter = None;
        self.start_job(Task::Analyze(Box::new(opt)));
    }
}
