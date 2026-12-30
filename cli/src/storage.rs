//! Scratch-only by default. Full cleanup requires an explicit --all and
//! independent permission to discard any recovery record.
use crate::{runner, terminal, Options, Result};
use cargo_borrowmap::workspace::scratch;
use cargo_borrowmap::{apply, workspace};
pub use scratch::{finish, Action, Permit};
use std::path::{Path, PathBuf};

pub const DEFAULT_MIB: u64 = 256;
const MIB: u64 = 1024 * 1024;
const LOW: u64 = 512 * MIB;

pub fn parse_limit(value: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|n| n.checked_mul(MIB).is_some())
        .ok_or_else(|| "Use a whole number of MiB for --cache-mib or BORROWMAP_CACHE_MIB.".into())
}
impl Options {
    pub fn limit(&self) -> u64 {
        self.cache_mib.unwrap_or(DEFAULT_MIB) * MIB
    }
    /// Cargo separates final artifacts and intermediates in recent releases.
    /// Override both only for private builds. Do not edit the user's profile.
    pub fn isolate(&self, cmd: &mut std::process::Command, scratch: &Path) {
        let target = scratch.join("target");
        cmd.env("CARGO_TARGET_DIR", &target)
            .env("CARGO_BUILD_TARGET_DIR", &target)
            .env("CARGO_BUILD_BUILD_DIR", &target);
        // Explicit --config keys and files outrank environment overrides.
        // Keep support for other Cargo settings while pinning both output
        // roots last. Use TOML-compatible double-quoted paths, even on NT.
        if cmd
            .get_args()
            .any(|a| a == "--config" || a.to_string_lossy().starts_with("--config="))
        {
            let path = serde_json::Value::String(target.to_string_lossy().into_owned());
            for key in ["target-dir", "build-dir"] {
                cmd.arg("--config").arg(format!("build.{key}={path}"));
            }
        }
        if self.limit() == 0 {
            cmd.env("CARGO_INCREMENTAL", "0");
        }
    }
}

pub fn units(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < MIB {
        format!("{:.1} KiB", n as f64 / 1024.0)
    } else if n < 1024 * MIB {
        format!("{:.1} MiB", n as f64 / MIB as f64)
    } else {
        format!("{:.1} GiB", n as f64 / (1024 * MIB) as f64)
    }
}
fn available(root: &Path) -> Option<u64> {
    fs4::available_space(root.join("target/borrowmap"))
        .or_else(|_| fs4::available_space(root))
        .ok()
}
fn warn_low_space(run: &runner::Run, space: Option<u64>, limit: u64) {
    let Some(free) = space.filter(|n| *n < LOW) else {
        return;
    };
    let advice = if limit == 0 {
        "Low-storage builds still need temporary space."
    } else {
        "Try --low-storage or free up space."
    };
    let text = format!("Low disk · {} free. {advice}", units(free));
    if run.interactive() {
        run.event(runner::Event::Warning(text));
    } else {
        eprintln!("BorrowMap: {text}");
    }
}

pub struct Usage {
    pub bytes: u64,
    pub free: Option<u64>,
    pub limit: u64,
    pub permit: Option<Permit>,
}
impl Usage {
    pub fn size(&self) -> String {
        if self.bytes < 1024 {
            format!("{} bytes", self.bytes)
        } else {
            format!("{} ({} bytes)", units(self.bytes), self.bytes)
        }
    }
    pub fn budget(&self) -> String {
        if self.limit == 0 {
            "Low storage · retain nothing".into()
        } else {
            format!("{} MiB after each run", self.limit / MIB)
        }
    }
}

pub const COST: &str = "The next build may be slower. Reports and undo stay available.";

fn output(action: Action, usage: &Usage) {
    let size = usage.size();
    match action {
        Action::Status => {
            println!("Scratch       {size} retained · all reclaimable");
            println!("Budget        {}", usage.budget());
            if let Some(available) = usage.free {
                println!("Disk free     {}", units(available));
            }
            if usage.permit.is_some() {
                println!("Preview       cargo borrowmap clean --dry-run");
            }
        }
        Action::Preview => {
            println!("Would free {size} in target/borrowmap/scratch. No files changed.");
            if usage.permit.is_some() {
                println!("{COST}\nRun cargo borrowmap clean to continue.");
            }
        }
        Action::Clean | Action::Confirm(_) => {
            println!("Freed {size} in target/borrowmap/scratch.");
            if usage.permit.is_some() {
                println!("{COST}");
            }
        }
    }
}

// Discover the closest manifest without launching Cargo. A member can
// address its enclosing workspace only if a verified local report lists
// that exact manifest. An unrelated nested project cannot clean a parent.
fn locate(start: &Path) -> Result<PathBuf> {
    let nearest = start
        .ancestors()
        .find(|p| p.join("Cargo.toml").symlink_metadata().is_ok())
        .ok_or("Run in a Rust workspace or use --manifest-path path/to/Cargo.toml.")?;
    if !nearest
        .join("Cargo.toml")
        .symlink_metadata()
        .is_ok_and(|m| workspace::direct(&m) && m.is_file())
    {
        return Err("The workspace manifest must be a regular file.".into());
    }
    if scratch::present(nearest)? {
        return Ok(nearest.to_owned());
    }
    for parent in nearest.ancestors().skip(1) {
        if !parent.join("Cargo.toml").is_file() || !scratch::present(parent)? {
            continue;
        }
        let relative = nearest.join("Cargo.toml");
        let key = workspace::report_path(
            relative
                .strip_prefix(parent)
                .unwrap()
                .to_str()
                .ok_or("Use the workspace root manifest.")?,
        );
        let _lock = workspace::lock_existing(parent)?;
        if let Ok(report) = apply::snapshot(parent, None) {
            if cargo_borrowmap::list(&report["member_manifests"])
                .iter()
                .any(|n| n.as_str() == Some(&key))
            {
                return Ok(parent.to_owned());
            }
        }
        break;
    }
    Ok(nearest.to_owned())
}

pub fn command(start: &Path, action: Action, opt: &Options) -> Result<i32> {
    let root = locate(start)?;
    if opt.clean_all {
        let preview = action == Action::Preview;
        println!("Workspace     {}", terminal::clean(&root.to_string_lossy()));
        let usage =
            scratch::purge::clean(&root, preview, opt.forget_undo, || opt.run.checkpoint())?;
        if !usage.present {
            println!("No BorrowMap files. 0 bytes.");
            return Ok(0);
        }
        let mut items = vec!["workspace lock"];
        if usage.scratch {
            items.push("scratch");
        }
        if usage.reports {
            items.push("reports and exports");
        }
        if usage.undo {
            items.push("undo history");
        }
        if usage.target {
            items.push("empty target/");
        }
        let verb = if preview { "Would remove" } else { "Removed" };
        println!(
            "{verb} {} ({} bytes) · {}",
            units(usage.bytes),
            usage.bytes,
            items.join(", ")
        );
        if preview {
            println!("No files changed. Applied source edits will stay.");
            if usage.undo {
                println!("Discard undo explicitly with cargo borrowmap clean --all --forget-undo.");
            }
        } else if usage.undo {
            println!("Undo discarded. Applied source edits remain.");
        }
        return Ok(0);
    }
    let result = inspect(&root, action, opt.limit(), &opt.run)?;
    println!("Workspace     {}", terminal::clean(&root.to_string_lossy()));
    output(action, &result);
    Ok(0)
}

/// No side effects when a workspace has never been analyzed. A preview
/// carries no path. Re-open the fixed root, re-lock and re-scan to confirm.
pub fn inspect(root: &Path, action: Action, limit: u64, run: &runner::Run) -> Result<Usage> {
    let permit = scratch::access(root, action, || run.checkpoint())?;
    Ok(Usage {
        bytes: permit.map_or(0, |p| p.bytes),
        permit,
        free: available(root),
        limit,
    })
}

pub fn begin(root: &Path, run: &runner::Run, limit: u64) -> Result<()> {
    run.checkpoint()?;
    // The low-storage profile changes Cargo fingerprints. Drop the
    // previous build first so both profiles never have to fit at once.
    if limit == 0 {
        finish(root, 0)?;
    }
    warn_low_space(run, available(root), limit);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn short_display_uses_binary_units_and_cli_keeps_exact_bytes() {
        for (bytes, label) in [
            (0, "0 B"),
            (3 * 1024, "3.0 KiB"),
            (2 * MIB, "2.0 MiB"),
            (2048 * MIB, "2.0 GiB"),
        ] {
            assert_eq!(units(bytes), label);
            let usage = Usage {
                bytes,
                permit: None,
                free: None,
                limit: 0,
            };
            assert!(usage.size().contains(&format!("{bytes} bytes")));
        }
    }

    #[test]
    fn low_space_is_a_warning_only_on_an_actual_reading() {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let run = runner::Run::new(Some(tx));
        warn_low_space(&run, None, MIB);
        warn_low_space(&run, Some(LOW), MIB);
        assert!(rx.try_recv().is_err());
        warn_low_space(&run, Some(LOW - 1), MIB);
        assert!(
            matches!(rx.try_recv(), Ok(runner::Event::Warning(s)) if s.contains("--low-storage"))
        );
        warn_low_space(&run, Some(0), 0);
        assert!(
            matches!(rx.try_recv(), Ok(runner::Event::Warning(s)) if s.contains("0 B free") && !s.contains("--low-storage"))
        );
        assert_eq!(parse_limit("0").unwrap(), 0);
        assert!(parse_limit(&(u64::MAX / MIB + 1).to_string()).is_err());
    }

    #[test]
    fn an_interrupted_inspection_or_changed_preview_never_removes_data() {
        let root =
            std::env::temp_dir().join(format!("borrowmap-storage-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let lock = workspace::lock(&root).unwrap();
        workspace::sync(&root).unwrap();
        let scratch = root.join("target/borrowmap/scratch");
        let file = scratch.join("old");
        fs::write(&file, "contents").unwrap();
        drop(lock);
        let run = runner::Run::default();
        let old = inspect(&root, Action::Preview, MIB, &run)
            .unwrap()
            .permit
            .unwrap();
        fs::rename(&file, scratch.join("new")).unwrap();
        let stale = inspect(&root, Action::Confirm(old), MIB, &run);
        assert!(matches!(stale, Err(msg) if msg.contains("Cache changed")));
        let renewed = inspect(&root, Action::Preview, MIB, &run)
            .unwrap()
            .permit
            .unwrap();
        assert_eq!(old.bytes, renewed.bytes);
        assert_ne!(old, renewed);
        run.cancel();
        assert!(inspect(&root, Action::Confirm(renewed), MIB, &run).is_err());
        assert_eq!(fs::read(scratch.join("new")).unwrap(), b"contents");
        fs::remove_dir_all(&root).unwrap();
    }
}
