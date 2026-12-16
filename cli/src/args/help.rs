//! Also used by Cargo's built-in `cargo help borrowmap` dispatch.
use super::Result;

const TOP: &str = r#"BorrowMap · Diagnose ownership errors and compare compiler-checked Rust fixes
  cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]
  cargo borrowmap show 1 2       Compare diffs and evidence. Use r1 for review.
  cargo borrowmap apply 1        Apply a checked fix. Add --dry-run to preview.
  cargo borrowmap undo           Reverse the last apply. Supports --dry-run.
  cargo borrowmap audit          Explore copies and signatures on a clean build.
  cargo borrowmap completions    Set up Tab completion in Zsh or Bash.
  cargo borrowmap help TOPIC     check show apply undo audit tests profiles

  --open / --html                Open the offline report or print its path
  --summary / --format short     Group by crate or print one line per issue
  --json                         Emit schema 4 JSON instead of terminal text
  --verify-tests                 Execute tests before and after candidate edits
  --test-scope S                 selected (default), affected or workspace
  --unit-only  --test-timeout N  Limit tests to units or set seconds per command
  --profile NAME                 Use a named workspace selection
  --manifest-path PATH           Start at a specific Cargo.toml

Cargo flags work directly. Use -- for others, including -- --tests to compile.
  -p, --package NAME --workspace  --exclude NAME  --all-targets  --target TRIPLE
  -F, --features LIST --all-features  --no-default-features  --locked  --offline
  --frozen   -V, --version   -h, --help   --tests (deprecated, executes tests)
Trust the project first. Cargo can run build scripts and procedural macros.
Exit 0 clean check (even if tests fail), 1 ownership, 2 tool, 3 other errors.
"#;

const CHECK: &str = r#"cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]

Save your files. Start in a trusted project containing Cargo.toml. BorrowMap
runs cargo check and tries repairs in a private copy. Only apply and undo edit
your Rust files. Select packages and features as you would with Cargo.

  cargo borrowmap
  cargo borrowmap --open --verify-tests --all-features
  cargo borrowmap -p checkout -F labels -- --tests
  cargo borrowmap --workspace --exclude worker --all-targets --summary
  cargo borrowmap --manifest-path 'my app/Cargo.toml' --offline

  -p, --package NAME      Check a member. Repeat to select several.
  --workspace             Select every member, including non-default members.
  --exclude NAME          Omit a member from --workspace. Repeatable.
  -F, --features LIST     Enable features such as checkout/labels.
  --all-features          Enable all features, even mutually exclusive ones.
  --no-default-features   Disable the default feature set.
  --all-targets           Include tests, examples and benchmarks in cargo check.
  --target TRIPLE         Select a compilation target.
  --offline               Disallow network access by Cargo itself.
  --locked / --frozen     Require the lockfile. Frozen also implies offline.
  --profile NAME          Select workspace flags. See help profiles.
  --manifest-path PATH    Start at this Cargo.toml, including for show and undo.

  --summary               Triage errors by package without inline diffs.
  --format short          Emit one quickfix line per issue.
  --json                  Emit only the schema 4 report on stdout.
  --open                  Open the local HTML report in your browser.
  --html                  Print the path. HTML and JSON are always saved.
  --verify-tests          Run project tests. See help tests for limits.
  --tests                 Deprecated alias that runs tests. Use -- --tests to
                          compile test targets without executing the tests.
  -h, --help              Show command help. -V, --version prints the version.

By default Cargo uses its normal member and feature selection. A passing check
can miss gated code. Trial checks include workspace consumers of edited code.
Tests stay within the requested selection unless --test-scope workspace is set.

Reports and recovery files in target/borrowmap may contain private source.
To free space between runs, remove target/borrowmap/scratch. Removing the
whole target/borrowmap directory or running cargo clean discards undo.
"#;

const TESTS: &str = r#"cargo borrowmap --verify-tests [--test-scope S] [--unit-only] [--test-timeout N]

Only use trusted workspaces. Tests can contact real services or change data.
Opt in to each run. BorrowMap uses a scratch copy, with your environment,
and may run tests repeatedly for the baseline and each eligible edit.
A patch blocked by a compiler warning is skipped before test execution.

  cargo borrowmap --verify-tests --workspace --all-features
  cargo borrowmap --verify-tests --workspace --test-scope affected
  cargo borrowmap --verify-tests -p checkout -F labels --test-scope workspace
  cargo borrowmap --verify-tests --unit-only --test-timeout 60
  cargo borrowmap -- --tests

  --test-scope selected    Test the requested members. This is the default.
  --test-scope affected    Limit the selection to changed crates and their
                           workspace dependents. Baseline covers their union.
  --test-scope workspace   Include all workspace members except --exclude.
  --unit-only              Limit execution to library and binary unit tests.
  --test-timeout N         Limit each Cargo test command to 1–86400 seconds.
                           Default 300. A timeout stops later test runs.
  --tests                  Deprecated alias for --verify-tests. Executes tests.
  -- --tests               Compile test targets. With --verify-tests, BorrowMap
                           also runs doctests unless you restrict the targets.

To prevent repeated execution of live-service tests, add workspace limits in
the root Cargo.toml. Use exact package and target names.

  [workspace.metadata.borrowmap.tests]
  exclude-packages = ["live-payments"]
  exclude-targets = ["gateway/remote_db"]

A listed target excludes its entire package during verification. With
--unit-only, a listed integration test, bench or example cannot run and does
not exclude units. If an affected package is excluded, its fix is held for
review. This policy limits test selection only. Build scripts, proc macros
and eligible tests still run with your permissions.

Unit, integration and documentation tests count separately. A failure that
existed before the edit stays visible. New failures and incomplete comparisons
withhold the apply number. Use show r1 to read the diff and the reason.
Exit status reflects the original compiler check, including exit 0 when a
clean project has failing tests. Use cargo test as your CI test gate.
"#;

const SHOW: &str = r#"cargo borrowmap show <NUMBER|rN>... [--report ID] [--manifest-path PATH]

Read diffs and verification evidence from a saved report. Use diff as an alias.
Compare alternatives for the same error. A review ID such as r1 is read-only.
An applied report remains readable until another analysis replaces it.

  cargo borrowmap show 1
  cargo borrowmap show 1 2 r1
  cargo borrowmap show 1 --report ID

Use the report ID printed beside the suggested command. A replaced report
is refused. No compiler, tests or source writes. To validate a proposed apply
against saved files, use cargo borrowmap apply --dry-run 1.
"#;

const APPLY: &str = r#"cargo borrowmap apply [--dry-run] <N>... [--report ID] [--manifest-path PATH]

Apply one or several compatible fixes from the latest authenticated report.
Save editor buffers first. Review each diff with show. Use the actual ID
printed in the analysis to protect against a later run reusing a number.

  cargo borrowmap show 1 --report ID
  cargo borrowmap apply --dry-run 1 --report ID
  cargo borrowmap apply 1 3 --report ID
  cargo borrowmap undo --dry-run

  --dry-run   Check selection, input hashes, paths and write permissions.
              Print diffs without writing sources or invoking Cargo.
  --report ID Require this report. Omit only to select the latest analysis.

Applying multiple fixes or one checked in a batch invokes Cargo again.
This includes tests if the original run used --verify-tests. Every selected
edit must still match. An rN review ID cannot be applied.

Each apply replaces the previous undo record. The report becomes read-only.
Review your diff, run cargo fmt --check and rerun your project checks.
"#;

const UNDO: &str = r#"cargo borrowmap undo [--dry-run | --forget] [--report ID] [--manifest-path PATH]

Reverse the last apply across all its files. No Git, Cargo checks or tests.
The next apply replaces the recovery record. An analysis leaves it intact.

  cargo borrowmap undo --dry-run
  cargo borrowmap undo --report ID
  cargo borrowmap undo --forget

  --dry-run   Check every file and print the reverse diff without writing.
  --forget    Discard the recovery record without modifying source.
  --report ID Require the original apply report ID.

BorrowMap preserves later edits only when exact applied lines and their context
are unambiguous. If refused, inspect target/borrowmap/last-apply.patch. Undo
has one step. Removing target/borrowmap or running cargo clean discards it.
"#;

const AUDIT: &str = r#"cargo borrowmap audit [--diff REV] [--public] [OPTIONS] [-- CARGO_CHECK_OPTIONS]

Experimental. Look for removable clones, conversions or unnecessarily strict
private signatures on a clean check. A passing check cannot prove equivalence.
Inspect a signature diff with show r1. Signature findings are advisory.

  cargo borrowmap audit -p stock
  cargo borrowmap audit --diff HEAD --verify-tests
  cargo borrowmap audit --public --manifest-path lib/Cargo.toml --summary

  --diff REV              Inspect changed lines in tracked files since REV.
  --public                Include public signatures for review only.
  --verify-tests          Execute tests for the baseline and candidates.
  --format short          Print one finding per line.
  --summary / --json      Group by package or emit schema 4 JSON.
  --open / --html         Open the offline report or print its path.
  -p, --package NAME      Select a package. See help check for all selectors.
  --manifest-path PATH    Start from the specified Cargo.toml.
  --profile NAME          Use named flags. See help profiles.

See help tests for scope, --unit-only and --test-timeout.
"#;

const PROFILES: &str = r#"cargo borrowmap --profile NAME [OPTIONS]

Define a shared check selection in the workspace Cargo.toml. A profile only
takes effect when named. It cannot run tests or open a browser on its own.

  [workspace.metadata.borrowmap.profiles.ci]
  args = ["--workspace", "--all-features"]

  cargo borrowmap --profile ci
  cargo borrowmap --profile ci --verify-tests --open

If some features conflict, select compatible ones in your profile instead.
  args = ["--workspace", "-F", "checkout/labels"]

Allowed profile arguments select members, features, targets and Cargo network
or lockfile policy. Explicit member, feature or target flags replace that
group from the profile. Use -- --profile NAME for a Cargo build profile.

For a trusted workspace, save this shortcut in .cargo/config.toml.

  [alias]
  bm-check = "borrowmap --profile ci --open --verify-tests"

Every cargo bm-check runs project tests and opens the report. Use
cargo borrowmap show or undo for saved reports. On a clean build you can
also run cargo borrowmap audit --profile ci.
"#;

const COMPLETIONS: &str = r#"cargo borrowmap completions <zsh|bash>

Enable Tab completion in this terminal. Run one of these in your shell.

  source <(cargo borrowmap completions zsh)    # macOS Zsh
  source <(cargo borrowmap completions bash)   # Bash or Git Bash

Type cargo borrowmap un and press Tab. Try apply --dr or --veri too.
For future terminals put the matching source line at the end of ~/.zshrc
or ~/.bashrc, after Cargo completion. Remove that line to uninstall.
The command prints shell code. It never writes to your startup files.
"#;

pub(super) fn print(topic: &str) -> Result<()> {
    let output = match topic {
        "" | "help" => TOP,
        "check" => CHECK,
        "completions" => COMPLETIONS,
        "tests" | "verify-tests" => TESTS,
        "show" | "diff" => SHOW,
        "apply" => APPLY,
        "undo" => UNDO,
        "audit" => AUDIT,
        "profiles" | "profile" => PROFILES,
        _ => return Err(unexpected(topic)),
    };
    print!("{output}");
    Ok(())
}

pub(super) fn unexpected(arg: &str) -> String {
    if matches!(arg.split('=').next(), Some("--report")) {
        return "Use cargo borrowmap --open for a fresh browser report or --html for its path. --report ID pins a saved report for show, apply or undo.".into();
    }
    let words = [
        "completions",
        "apply",
        "show",
        "diff",
        "audit",
        "undo",
        "help",
        "check",
        "tests",
        "profiles",
        "--verify-tests",
        "--test-timeout",
        "--test-scope",
        "--unit-only",
        "--profile",
        "--all-targets",
        "--all-features",
        "--features",
        "--no-default-features",
        "--package",
        "--workspace",
        "--exclude",
        "--manifest-path",
        "--summary",
        "--locked",
        "--frozen",
        "--offline",
        "--json",
        "--format",
        "--help",
        "--dry-run",
        "--report",
        "--html",
        "--open",
        "--public",
        "--diff",
        "--target",
        "--forget",
        "--version",
    ];
    let key = arg.split('=').next().unwrap_or(arg);
    let hint = if key.len() > 2 && key.len() <= 32 {
        words
            .iter()
            .filter(|w| w.starts_with('-') == key.starts_with('-'))
            .map(|w| (distance(key, w), w))
            .min()
            .filter(|(d, _)| (1..=2).contains(d))
            .map(|(_, word)| format!(" Did you mean {word}?"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    format!("Unexpected argument {arg}.{hint} See cargo borrowmap --help.")
}

fn distance(a: &str, b: &str) -> usize {
    let mut row = (0..=b.len()).collect::<Vec<_>>();
    for (i, c) in a.bytes().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, d) in b.bytes().enumerate() {
            let n = (last + usize::from(c != d))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            last = row[j + 1];
            row[j + 1] = n;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn help_fits_a_terminal() {
        assert!(TOP.lines().count() <= 24);
        for page in [
            TOP,
            CHECK,
            TESTS,
            AUDIT,
            APPLY,
            SHOW,
            UNDO,
            PROFILES,
            COMPLETIONS,
        ] {
            for line in page.lines() {
                assert!(line.chars().count() <= 80, "{line}");
            }
        }
        assert!(unexpected("aply").contains("mean apply"));
        assert!(unexpected("--verify-test").contains("mean --verify-tests"));
    }
}
