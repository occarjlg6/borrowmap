# Using cargo-borrowmap

Build this private preview with stable Rust 1.89 or later. From the repository root, run `cargo install --locked --path cli` and verify `cargo borrowmap --version`. The package is unpublished. The [quick start](../README.md#quick-start) demonstrates the command in a small workspace.

## Inspect a project

Use a trusted checkout. Save your editor buffers first. BorrowMap reads files on disk and runs the installed compiler with Cargo.

| Command | Result |
| --- | --- |
| `cargo borrowmap` | Trace the compiler error and show ranked changes, including a compact diff for the first available fix. |
| `cargo borrowmap -- -p api --features tls --all-targets` | Check a package with its usual Cargo options. |
| `cargo borrowmap --manifest-path path/to/Cargo.toml` | Start at that manifest’s directory. |
| `cargo borrowmap -- --workspace --locked --offline` | Select the workspace and prevent Cargo downloads and dependency resolution changes. |
| `cargo borrowmap --format short` | One line per finding. A change that needs review points to its preview. |
| `cargo borrowmap --json` | Print a [schema 4](../docs/Protocol.md) report on stdout. |
| `cargo borrowmap --html` | Print the local report path. Use `--open` to launch the system browser. |
| `cargo borrowmap --verify-tests` | Compare selected package tests before and after each accepted change. This runs project code. |
| `cargo borrowmap -- --tests` | Pass the test-target selector to `cargo check`. This compiles test targets without running the tests. |

The separator forwards check flags. `-p`, `--workspace`, `--offline`, `--locked` and common target and feature options also work before it. BorrowMap handles the manifest, JSON message format and trial build directory and adds `--keep-going`. Use the same toolchain and flags as the failure. Slow interactive checks print progress on stderr. Captured streams, short format and JSON omit progress. Use `NO_COLOR=1` to disable colored terminal output and links.

**Exit status for analysis** is `0` for a clean compiler check, `1` for any ownership error, `2` for invocation or tool failure, and `3` for other compiler errors alone. A mix of error types returns `1` and lists the other errors separately. An audit is advisory. Preview and apply return `0` for success or `2` for failure. Inspect test results separately. An analysis exit code describes the original compiler check, even when a candidate resolves the error.

## Read and compare

1. Follow the numbered code locations in the terminal or **Source trace**. In the HTML, click a step to focus it, or use the left and right arrows. **Context** expands the nearby lines. Open the original compiler message for the complete wording.
2. Select an option under **Checked fixes**. The first diff names the changed file. **Checked** names packages that were part of the trial. A library change can trigger additional checks of callers outside your package selection.
3. Choose **Compare 2** for the effects, API changes, allocation risks, test outcomes and two diffs. Escape returns to the choices. Use `?` for all shortcuts. On small screens the two diffs stack.
4. Review the diff, warnings and scope. Tests can pass without covering your change. The visible timestamp and optional Git revision give context for the saved snapshot. A star indicates tracked Git changes at analysis time. Save and rerun after editing.

A successful trial removes the target diagnostic without a new observed error in its checked scope. `resolved` can coexist with unrelated errors. A batch groups independent function bodies. Its remaining count refers to the other baseline diagnostics outside that function. Applying a member of a batch triggers a separate check.

- **Local changes** come first. Review any copy, drop or evaluation behavior before choosing.
- **Review behavior or API changes** includes changes to public signatures, execution order, panic conditions or locking. When only these are available, the CLI directs you to inspect the diff.
- **Review only** includes test regressions, incomplete comparisons and advisory API decisions. These have no apply number. **Other attempts** explains partial, rejected or unverified proposals.
- **No local fix found** means this bounded search found no eligible edit. Follow the advice at the diagnostic or inspect the compiler’s own suggestions. The [verification model](../docs/Protocol.md) explains the limits.

## Preview and apply

**After upgrading from 0.2, run `cargo borrowmap` again in the project.** Discard any copied apply command from the old report. New checks can change which edit is first. A report from another version can still be read as HTML, but its numbers cannot be reused with a different receipt format.

```sh
cargo borrowmap show 1 2
cargo borrowmap diff 1
cargo borrowmap apply --dry-run 1
```

`show` and its alias `diff` read the latest local report. They can display mutually exclusive alternatives. The dry run checks that your selection can be staged together. All three are read-only and skip compilation. A dry run of multiple choices prints individual edits. Combined compiler checks happen during actual application.

Use the command shown in your report, including `--report` and its ID when copying between terminals. For two **independent** changes, an example is `cargo borrowmap apply 1 3`. Repeated numbers, alternatives for one error and overlapping edits are refused. One patch that resolves multiple diagnostics has one number. Select it once.

The tool checks a combination in the private copy and repeats test verification if the original analysis requested it. It then verifies the report and inputs again, stages every file and replaces each by rename. A successful apply consumes the authorization for that report. Always inspect `git diff` and rerun the original `cargo check` and relevant tests.

## What test verification covers

`--tests` before the separator is a compatibility alias for `--verify-tests`. The latter is clearer. The test runner keeps the selected package scope even when a public change requires additional compiler checks. It records skipped baseline packages, existing failures and new failures. If a previously unbuildable package has a failing test after a change, there is no passing baseline for it. BorrowMap conservatively withholds the apply number for that failure.

Zero executed tests provide no behavioral evidence. An incomplete harness or a newly observed failure blocks the change. Custom runners, flaky tests and services needed by integration tests warrant a separate check. Use exact member names for per-package verification. Running tests can have external effects.

## Experimental clean-build audit

```sh
cargo borrowmap audit --diff HEAD --verify-tests -- --offline
cargo borrowmap audit --public
```

A clean baseline is required. `--diff REV` considers edited lines of tracked files relative to the revision. Copy removals may have a patch. Private signature findings remain advisory. `--public` includes public API decisions for review. Removing a custom `Clone` can change behavior even if a check succeeds. The audit has a 128 MiB source budget charged by unique file.

## Troubleshooting

| Symptom | Next step |
| --- | --- |
| No usable report or stale receipt | Save, rerun from the correct workspace and use the fresh number. If using a state directory, keep it outside the project. |
| Other compiler errors | Fix the earliest syntax, type or configuration error, then check again. It may hide ownership errors. |
| Missing dependency, target or feature | Reproduce the original Cargo command with the same configuration. Populate the cache before using `--offline`. |
| Link or generated file in the edit path | Change the owning source or generator. BorrowMap refuses edits through links and generated paths. |
| Empty or very large scratch copy | Clean locked builds usually skip scratch. Review build scripts, unsupported layouts and the [limits](../SECURITY.md) for a cold or incomplete build. |

Analysis creates `target/borrowmap/index.html` and `latest.json`. They may include private code and paths. Read [local data and trust](../SECURITY.md) before sharing.

## Development

From this repository root run

```sh
cargo fmt --manifest-path cli/Cargo.toml --check
cargo clippy --locked --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path cli/Cargo.toml
cargo build --locked --release --manifest-path cli/Cargo.toml
python3 cli/tests/protocol.py cli/target/release/cargo-borrowmap
python3 cli/tests/native.py cli/target/release/cargo-borrowmap
python3 cli/tests/progress.py cli/target/release/cargo-borrowmap
node cli/tests/view.cjs
```

Protocol tests use Python’s `jsonschema` package. The PTY test uses POSIX. On Windows add `.exe` to the binary path. The browser test needs Node, Playwright and Chromium. Set `BORROWMAP_PERF=1` on an idle host to enforce a 250 ms budget for six large-report renders. An optional [compiler-corpus check](../docs/Results.md) uses upstream sources. See the [native workflow](../.github/workflows/verify.yml) for exact dependency versions.
