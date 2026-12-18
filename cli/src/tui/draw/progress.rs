//! One line while the worker is active. The cancellation key always fits.
use super::*;

pub(super) fn activity(
    run: &runner::Run,
    name: &str,
    phase: &str,
    warning: Option<&str>,
    width: usize,
    t: Theme,
) -> Vec<Seg> {
    let time = run.elapsed();
    let elapsed = format!("{:.1}s", time.as_secs_f32());
    if run.cancelled() {
        return vec![(t.warn, format!("Stopping…  {elapsed}"))];
    }
    if let Some(disk) = warning {
        return vec![
            (t.warn, disk.split_once(". ").map_or(disk, |v| v.0).into()),
            (t.base, format!("  {name} {elapsed}")),
        ];
    }
    let mut now = vec![];
    if let Some(s) = run.progress() {
        // The engine counts patches and test passes. A person counts fixes
        // and test runs.
        let unit = match s.unit {
            "patches" if name == "Audit" => "changes",
            "patches" => "fixes",
            "test passes" => "test runs",
            other => other,
        };
        let n = format!("{}/{} {unit}", s.done, s.total);
        let room = width.saturating_sub(name.width() + n.width() + 4);
        now.push((t.accent, format!("{name}  ")));
        if room >= 5 {
            let cols = room.min(12);
            let filled = s.done.saturating_mul(cols) / s.total;
            now.push((t.accent, "━".repeat(filled)));
            now.push((t.muted, format!("{}  ", "─".repeat(cols - filled))));
        }
        now.push((t.title, n));
        if let Some(seconds) = s.eta(time) {
            let eta = format!("  ~{seconds}s left");
            if span_width(&now) + eta.width() <= width {
                now.push((t.accent, eta));
            }
        } else if span_width(&now) + elapsed.width() + 2 <= width {
            now.push((t.muted, format!("  {elapsed}")));
        }
    } else {
        const SPIN: [&str; 4] = ["◐", "◓", "◑", "◒"];
        let marker = SPIN[((time.as_millis() / 140) % 4) as usize];
        now.push((t.accent, format!("{marker} {name}  {elapsed}")));
    }
    if !phase.is_empty() && span_width(&now) + 8 <= width {
        now.push((t.base, format!("  ·  {phase}")));
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_totals_activity_warnings_and_cancellation_share_one_row() {
        let run = runner::Run::default();
        let line = |warning| {
            activity(&run, "Audit", "scan", warning, 30, Theme::new())
                .into_iter()
                .map(|(_, s)| s)
                .collect::<String>()
        };
        let unknown = line(None);
        assert!(unknown.contains("scan") && !unknown.contains(['%', '/']));
        let mut c = run.stage("patches", 20);
        c.finish(12);
        let brief = line(None);
        assert!(
            brief.contains("12/20 changes") && brief.contains('━') && brief.width() <= 30,
            "{brief}"
        );
        assert!(line(Some("Low disk. Free space first.")).starts_with("Low disk"));
        run.cancel();
        assert!(line(None).contains("Stopping"));
    }
}
