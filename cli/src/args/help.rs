//! Also used by Cargo's built-in `cargo help borrowmap` dispatch.
use super::{spec, Result};

const TOP: &str = r#"BorrowMap · Review compiler-checked Rust ownership fixes in your terminal
  cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]
  cargo borrowmap audit          Find redundant copies and strict signatures
  cargo borrowmap show [1 2]     Reopen a report or compare fixes without Cargo
  cargo borrowmap apply 1        Write a fix. Add --dry-run to preview
  cargo borrowmap undo           Reverse the last apply. Supports --dry-run
  cargo borrowmap report         Export saved HTML and open it on a terminal
  cargo borrowmap cache status   Inspect cache. Preview clean with --dry-run
  cargo borrowmap completions    Set up Tab completion for Zsh or Bash
  cargo borrowmap help TOPIC     check, tui, filters, tests, profiles or command

  --plain / --tui                Force text or request full-screen review
  --open / --html                Open or save HTML from a fresh analysis
  --summary / --format short     Group by crate or show one line per issue
  --json                         Emit schema 4 JSON for other tools
  --verify-tests / --no-tests    Run your tests on every fix, or on none
  --profile NAME                 Use a workspace selection. See help profiles
  --manifest-path PATH           Start at a specific Cargo.toml
  -h, --help   -V, --version     Show help or the installed version

Cargo flags work directly, including -p, -F, --workspace and --all-features.
The review runs your tests on each fix. Other output needs --verify-tests.
Trust the project first. Cargo runs its build scripts, macros and tests as you.
Press L for keys, H for the guide, Ctrl+P for commands or q to quit.
"#;

const TUI: &str = r#"cargo borrowmap [--tui | --plain] [--no-tests]
cargo borrowmap audit [--tui | --plain] [--no-tests]
cargo borrowmap show [--tui | --plain] [--filter QUERY]

Full-screen review starts on an interactive terminal by default. Redirection,
CI, unsupported terminals and explicit output formats use ordinary text or
the requested format. Set BORROWMAP_UI=plain to opt out across projects.
Use --tui to require the interface. It fails if the terminal is unsupported.

Three steps. Choose a finding. Keep pressing Enter to read the cause, the fix
and a preview of the edit. Press y to write it. BorrowMap then checks again
by itself. Esc goes back one step. e explains the selected fix in plain words.

Start in Findings or, for a single result, its Inspector. Check shows the
cause first. Audit opens the patch. With several choices use the selector.

  ↑↓ or j k              Move through findings or alternatives. Scroll a pane.
  Enter / Esc            Go forward or back. Esc also clears an active filter.
  e                      Explain the fix: what it does, how safe, what to do.
  a / u                  Preview apply or undo. Review before confirming.
  r / x                  Check again or switch between Check and Audit.
  t                      Tests: results, on or off, options. Also T.
  Tab / Shift+Tab        Switch Findings and Inspector. Also 1 and 2.
  z / w / l              Maximize, wrap or toggle side by side (also |).
  p / s                  Patch or source. Also 4 and 3.
  n / N                  Next or previous location or hunk (also ] and [).
  B / D                  Previous or next choice (also < and >).
  c / o                  Toggle context or read the original diagnostic.
  d / i                  Compare fixes or see what was checked.
  f / F                  Pick a filter or type a query (also /).
  g / S / v / V          Jump, sort, load a view or save a structured view.
  Space / m / C          Mark fixes, review marks or clear the set.
  W                      Watch saved Rust inputs. Never run tests on save.
  h / y / G              Export HTML, copy, inspect audit coverage gaps.
  M                      Review configuration builds. See help matrix.
  K                      Inspect cache size and preview cleanup.
  R                      Review or reset remembered confirmations.
  L / Ctrl+P             Keyboard guide (also ?) or searchable commands.
  H                      Full guide. Tab contents, F search, b browser.
  Ctrl+C / q             Cancel active work or quit from the main screen.

Can apply     The fix passed its checks. Enter shows it, then previews it.
Read first    The fix has a trade-off. Read the warning and type its number.
By hand       BorrowMap does not write it. Use e for why or y to copy.
Cannot apply  Tests failed or could not finish, or no edit compiled. e says why.
Read only     The files changed since this report. r checks again.

The review runs your tests on each fix that makes the project build, in a
private copy. Start with --no-tests or press t to turn them off. A fix that
leaves other errors is not tested yet, and a clean check runs no tests.
Tests can change data and contact services. Passing tests do not prove
equivalence. Saved evidence can go stale, so each apply or undo checks again.

A new check starts at once. It asks first only when it would drop a saved
report, marked fixes or, for x, the findings on screen. For mode switches
and Watch, y allows once and Shift+Y remembers that action in this workspace.
Writes and cleanup always ask. A fix with a warning, several fixes at once
and marks hidden by a filter also need their numbers typed.
The footer counts finished work in the current stage. A moving indicator
means the total is unknown. Any time remaining applies to that stage only.
"#;

const FILTERS: &str = r#"cargo borrowmap show --filter QUERY
cargo borrowmap report --html --filter QUERY

Press f. Choose a field with arrows and Enter, then choose a value.
Enter adds it. Ctrl+E excludes it. Open f again to remove terms or clear.
F (also /) previews a typed query. Tab completes a suggestion. On an empty
query, Enter picks the highlighted field. Enter confirms a value or the
typed query. Esc restores. Ctrl+U then Enter clears an active query.

  cargo borrowmap show --filter 'error:E0382 eligibility:can-apply'
  cargo borrowmap show --filter 'path:**/src/** -fix:clone'
  cargo borrowmap report --html --filter 'tests:new-failure,failed-after'
  cargo borrowmap show --plain --filter 'status:no-verified-fix'

Text searches ignore case. Use "two words" for a phrase or ~abc for fuzzy
matching. Prefix a term with - to exclude it. Repeated fields and comma lists
match any value. Different fields must match together on the same alternative.
Use * or ? inside a path component, ** across directories, or a trailing /.
The Inspector shows matching choices. Clear filters to see every choice.

Finding     package target path error kind profile triple git impact
Fix         fix id edits status eligibility confidence feature config
Evidence    tests test-kind allocation effects api sync panic

Audit impact ranks direct, indirect and low. It never grants permission.
Use values recorded in the current report. No explicit copy does not prove
zero allocation. The git field uses the revision already checked by audit
--diff. Filtering never starts Cargo or changes permission to edit.
"#;

const REPORT: &str = r#"cargo borrowmap report [--html | --open] [--filter QUERY] [--redacted]
                       [--manifest-path PATH]

Export the last saved analysis. No compiler, tests or source writes.
Without flags, print the path and request the default browser when interactive.
  --html       Print the path only. Use this for CI and remote shells.
  --open       Request the default browser even when output is redirected.
  --filter     Include matching findings with all their alternatives.
  --redacted   Export aggregate counts only. No diffs, sources, paths or logs.

Full and filtered exports can contain private code. Check before sharing.
Files in target/borrowmap are replaced or removed on a new analysis, apply or
undo. Copy an export elsewhere to keep it. HTML is a snapshot, never live.

For a fresh check and browser report use cargo borrowmap --open.
For saved terminal review use cargo borrowmap show.
The separate option --report ID pins a show, apply or undo to one report.
"#;

const CHECK: &str = r#"cargo borrowmap [OPTIONS] [-- CARGO_CHECK_OPTIONS]

Save your files. Start in a trusted project containing Cargo.toml. BorrowMap
runs cargo check and tries repairs in a private copy. Only apply and undo edit
your Rust files. Select packages and features as you would with Cargo.
The full-screen review also runs your tests on the fixes. See help tests.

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
  --lib / --bins          Check the library or all binaries.
  --examples / --benches  Check all examples or all benchmarks.
  --bin NAME / --test NAME  Select a binary or integration test.
  --example NAME / --bench NAME  Select an example or benchmark.
  --target TRIPLE         Select a compilation target.
  --offline               Disallow network access by Cargo itself.
  --locked / --frozen     Require the lockfile. Frozen also implies offline.
  --profile NAME          Select workspace flags. See help profiles.
  --cache-mib N           Retain up to N MiB after a run. See help cache.
  --low-storage           Disable incremental trials and clear scratch on exit.
  --manifest-path PATH    Start at this Cargo.toml, including for show and undo.

  --plain                 Use ordinary text. Also set BORROWMAP_UI=plain.
  --tui                   Require the terminal interface. See help tui.
  --summary               Triage errors by package without inline diffs.
  --format short          Emit one quickfix line per issue.
  --json                  Emit only the schema 4 report on stdout.
  --open                  Open the local HTML report in your browser.
  --html                  Export HTML too and print the path.
  --verify-tests          Run project tests. See help tests for limits.
  --no-tests              Keep the full-screen review from running tests.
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
cargo borrowmap --no-tests

Only use trusted workspaces. Tests can contact real services or change data.
The full-screen review runs tests by default. Start it with --no-tests, or
press t there, to keep them off. Text, JSON and HTML output runs tests only
with --verify-tests. BorrowMap uses a scratch copy, with your environment,
and may run tests repeatedly for the baseline and each eligible edit.
A patch blocked by a compiler warning is skipped before test execution.

The review tests a fix once the project builds with it. While other errors
remain nothing can run, so that fix stays applicable and reads not tested
yet. A clean check runs no tests there. With --verify-tests in other output
the baseline always runs, and a fix whose tests cannot finish is held back.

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
  --no-tests               Start the full-screen review with tests off.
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

const SHOW: &str = r#"cargo borrowmap show [NUMBER|rN]... [--report ID] [--manifest-path PATH]

Read diffs and verification evidence from a saved report. Use diff as an alias.
Compare alternatives for the same error. A review ID such as r1 is read-only.
An applied report stays readable until the next analysis replaces it. The
full-screen review runs that analysis itself after each apply or undo.

  cargo borrowmap show
  cargo borrowmap show --plain --filter 'eligibility:read-first'
  cargo borrowmap show --gaps
  cargo borrowmap show 1
  cargo borrowmap show 1 2 r1
  cargo borrowmap show 1 --report ID

With no IDs, browse interactively or use --plain for text. --gaps shows
audit sites without a confirmed finding. See help filters for --filter.
With IDs, show prints the requested comparisons as text.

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
This includes tests if the analysis ran them, as the full-screen review does
by default. Every selected edit must still match. An rN review ID cannot be
applied.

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
Changes can alter method resolution even with passing tests. Press G or use
cargo borrowmap show --gaps to inspect unconfirmed sites.

  cargo borrowmap audit -p stock
  cargo borrowmap audit --diff HEAD --verify-tests
  cargo borrowmap audit --public --manifest-path lib/Cargo.toml --summary

  --plain / --tui         Force text or request full-screen review.
  --diff REV              Inspect changed lines in tracked files since REV.
  --public                Include public signatures for review only.
  --matrix [--plan]       Sample feature builds. See help matrix.
  --verify-tests          Execute tests for the baseline and candidates.
  --no-tests              Keep the full-screen review from running tests.
  --format short          Print one finding per line.
  --summary / --json      Group by package or emit schema 4 JSON.
  --open / --html         Open the offline report or print its path.
  -p, --package NAME      Select a package. See help check for all selectors.
  --manifest-path PATH    Start from the specified Cargo.toml.
  --profile NAME          Use named flags. See help profiles.

See help tests for scope, --unit-only and --test-timeout.
"#;

const MATRIX: &str = r#"cargo borrowmap audit --matrix [--plan] [OPTIONS]

Compare Cargo feature selections. This is a bounded, read-only experiment.
Use it on trusted projects. The first build uses your requested flags.

  cargo borrowmap audit --matrix --plan --verify-tests
  cargo borrowmap audit --matrix -p core_lib --max-configs 4
  cargo borrowmap show --plain --filter 'config:m2'
  cargo borrowmap show --gaps

  --plan              Preview exact builds from sources and Cargo metadata.
                      No checks, tests or reports. With --verify-tests,
                      estimate test passes. Add --json for tooling.
  --max-configs N     1..16 builds including the first. Default 8.
  --max-trials N      1..4096 Cargo checks across builds. Default 512.
                      Includes baselines, activity probes and retries.
  --matrix-timeout S  1..3600 seconds shared across builds. Default 180.
  --verify-tests      Off unless given, also in the full-screen review.
                      Tests can repeat per build and edit, including side
                      effects. The check count excludes test commands.

Package and target selectors stay fixed. Features you specify stay enabled.
--all-features requests one build. Omit it to explore alternatives. Feature
and cfg hints guide sampling. An early row can combine up to eight features
used in both positive and negative conditions. Only checks count as evidence.

M inspects builds, G shows gaps and T inspects tests for the selected build.
A finding keeps one review-only patch per successful observation. To apply
an eligible edit, run a single audit using that build's command.

Exit 2 signals incomplete planned builds or an error. When no build finishes
or you cancel, the last report stays in place. Omitted proposals are outside
the plan. The report never establishes complete coverage.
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

const CACHE: &str = r#"cargo borrowmap cache status [--manifest-path PATH]
cargo borrowmap clean --dry-run
cargo borrowmap clean
cargo borrowmap clean --all [--dry-run | --forget-undo]

Status shows the retained scratch size, free disk and the default budget.
Preview with clean --dry-run. Clean removes the verified workspace scratch
copy. It keeps normal builds, reports, HTML, saved views and undo. The next
build may take longer. These commands do not run Cargo builds or tests.

Use clean --all --dry-run to preview removal of all verified BorrowMap
files in this checkout, including reports and HTML. Clean --all requires
--forget-undo when recovery exists. Applied source edits and settings stay.
Only an empty target created by BorrowMap is eligible for removal. Unknown
files, links and busy workspaces stop cleanup. No Cargo command runs.

  --cache-mib N    Keep up to N MiB of scratch after a check or audit.
  --low-storage    Disable incremental trial builds and retain no scratch.

The default is 256 MiB per workspace. Set BORROWMAP_CACHE_MIB to change it.
Command flags take priority. Zero means --low-storage. Use K in the terminal.
The budget applies after a run. Temporary builds can use more. Sizes count
file bytes once per file, excluding filesystem overhead and protected data.
Busy or unsafe trees are left alone. Fix the cause before trying again.

  cargo borrowmap audit --cache-mib 512
  cargo borrowmap --low-storage --verify-tests
"#;

pub(super) fn print(topic: &str) -> Result<()> {
    print!("{}", page(topic)?);
    Ok(())
}

pub(crate) fn page(topic: &str) -> Result<&'static str> {
    let output = match topic {
        "cache" | "cache status" | "clean" => CACHE,
        "" | "help" => TOP,
        "check" => CHECK,
        "tui" => TUI,
        "filters" => FILTERS,
        "report" => REPORT,
        "completions" => COMPLETIONS,
        "tests" | "verify-tests" => TESTS,
        "show" | "diff" => SHOW,
        "apply" => APPLY,
        "undo" => UNDO,
        "audit" => AUDIT,
        "matrix" => MATRIX,
        "profiles" | "profile" => PROFILES,
        _ => return Err(unexpected(topic)),
    };
    Ok(output)
}

pub(super) fn unexpected(arg: &str) -> String {
    match arg.split('=').next() {
        Some("--report") => return "Use cargo borrowmap report to reopen saved HTML or cargo borrowmap --open for a fresh analysis. --report ID pins a saved report for show, apply or undo.".into(),
        Some("--dry-run") => return "Use --dry-run with apply, undo or clean. Try cargo borrowmap apply --dry-run 1.".into(),
        Some("--forget") => return "Use cargo borrowmap undo --forget to discard the last recovery record.".into(),
        Some("--filter") => return "Use --filter with cargo borrowmap show or cargo borrowmap report. See cargo borrowmap help filters.".into(),
        Some("--verify-tests") => return "Use --verify-tests on a fresh check or audit. Saved reports never execute tests.".into(),
        _ => {}
    }
    let key = arg.split('=').next().unwrap_or(arg);
    let hint = if key.len() > 2 && key.len() <= 32 {
        spec::words()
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
            CACHE,
            TUI,
            FILTERS,
            REPORT,
            CHECK,
            TESTS,
            AUDIT,
            MATRIX,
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
