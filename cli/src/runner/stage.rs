//! Progress belongs to one run. A worker can report many commands per
//! trial, retry a failed batch, or nest a trial stage inside a matrix row.
//! Count completed units only at the scheduling boundary. Reading a single
//! latest value also keeps stage changes independent of the lossy event queue.
use super::Run;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Stage {
    pub unit: &'static str,
    pub total: usize,
    pub done: usize,
    last: Duration,
    samples: [u64; 4],
}

impl Stage {
    fn new(unit: &'static str, total: usize, now: Duration) -> Self {
        Self {
            unit,
            total,
            done: 0,
            last: now,
            samples: [0; 4],
        }
    }
    fn advance(&mut self, units: usize, now: Duration) {
        self.done = self.done.saturating_add(units).min(self.total);
        if units == 1 {
            self.samples.rotate_left(1);
            self.samples[3] = now.saturating_sub(self.last).as_millis() as u64;
        } else {
            // A joint trial can turn into many retries. Do not extrapolate
            // a single fast batch across the remaining individual edits.
            self.samples = [0; 4];
        }
        self.last = now;
    }
    pub fn eta(&self, now: Duration) -> Option<u64> {
        if self.unit != "patches" || self.done == self.total {
            return None;
        }
        let min = *self.samples.iter().min()?;
        let max = *self.samples.iter().max()?;
        let since = now.saturating_sub(self.last).as_millis();
        if min == 0 || max as u128 * 4 > min as u128 * 5 || since > max as u128 * 2 {
            return None;
        }
        let avg = self.samples.iter().map(|n| *n as u128).sum::<u128>() / 4;
        let left = (avg * (self.total - self.done) as u128).saturating_sub(since);
        (left >= 1000).then(|| left.div_ceil(1000) as u64)
    }
}

/// Stages are lexical and only the single scheduling worker updates them.
/// On every exit, including a failed trial, return to the enclosing stage.
pub(crate) struct Counter {
    run: Run,
    parent: Option<Stage>,
}
impl Run {
    pub fn stage(&self, unit: &'static str, total: usize) -> Counter {
        let parent = self
            .0
            .stage
            .lock()
            .unwrap()
            .replace(Stage::new(unit, total, self.elapsed()));
        Counter {
            run: self.clone(),
            parent,
        }
    }
    pub fn progress(&self) -> Option<Stage> {
        self.0.stage.lock().ok()?.filter(|s| s.total > 0)
    }
}
impl Counter {
    pub fn finish(&mut self, n: usize) {
        if let Some(s) = self.run.0.stage.lock().unwrap().as_mut() {
            s.advance(n, self.run.elapsed());
        }
    }
}
impl Drop for Counter {
    fn drop(&mut self) {
        if let Ok(mut stage) = self.run.0.stage.lock() {
            *stage = self.parent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_steady_sequence_of_solo_trials_estimates_this_stage() {
        let mut s = Stage::new("patches", 12, Duration::ZERO);
        for n in 1..=4 {
            s.advance(1, Duration::from_secs(n));
            assert_eq!(s.eta(Duration::from_secs(n)), (n == 4).then_some(8));
        }
        assert_eq!(s.eta(Duration::from_secs(8)), None);
        s.advance(1, Duration::from_secs(8));
        assert_eq!(s.eta(Duration::from_secs(8)), None);
        s.advance(4, Duration::from_secs(9));
        assert_eq!(s.eta(Duration::from_secs(9)), None);
        assert_eq!(s.done, 9);
    }

    #[test]
    fn nested_and_cancelled_stages_never_leak_into_a_new_run() {
        let run = Run::default();
        assert!(run.progress().is_none());
        let mut rows = run.stage("builds", 3);
        rows.finish(1);
        {
            let mut work = run.stage("patches", 8);
            work.finish(5);
            assert_eq!(run.progress().unwrap().done, 5);
            run.cancel();
        }
        assert_eq!(run.progress().unwrap().done, 1);
        drop(rows);
        assert!(run.progress().is_none());
        let fresh = Run::default();
        let _counter = fresh.stage("tests", 2);
        assert_eq!(fresh.progress().unwrap().done, 0);
        assert!(!fresh.cancelled());
    }
}
