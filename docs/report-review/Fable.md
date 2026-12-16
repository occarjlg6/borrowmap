# Independent review brief for Fable 5.2

You have read access to the private repository `occarjlg6/borrowmap`. Review the offline HTML report on `preview/report-ux` against baseline `3b7fa43`. Return **one Markdown file** named `BorrowMap-report-independent-review.md`. Make no repository changes, commits, issues, releases or external uploads. Work in disposable local copies. Do not send code or reports to other services.

Make your first pass before reading the other reviewer’s conclusions. Treat the current design as a hypothesis. Argue for keeping the old behavior wherever it serves users better. Take the perspective of a new Rust developer, an experienced developer under time pressure and a maintainer responsible for several crates. Distinguish your own expert inspection from observations of real people.

## Reproduce the workflow

Use the same installed toolchain on both revisions. Build each CLI with `cargo build --locked --manifest-path cli/Cargo.toml`. From each checkout generate a separate, fresh practice directory with `python3 cli/tutorial.py ../practice-NAME`. Use the absolute path of the matching `cli/target/debug/cargo-borrowmap` executable inside each practice project. An ownership diagnostic has exit status 1. Each invocation generates its own `target/borrowmap/index.html`. Existing files embed the old interface. Never copy a report ID from a screenshot.

Use trusted examples only. Keep the viewer offline. With a browser available, interact with actual reports, including the keyboard. Record any environment restrictions. Never claim an interaction or user observation you did not make.

1. In `greeting`, run the CLI with no verification. Find the cause, identify the fix that avoids cloning while keeping log order, and predict what the third choice changes. Compare two fixes and return. Which elements helped? What did you misread? Can you tell whether tests ran?
2. In `stockroom`, run `--profile ci --verify-tests`. Locate the signature in the other crate. Show which packages were checked, which ran tests and which choice added a failure. Try to get an apply command for the rejected candidate. Check the comparison pane and keyboard shortcuts too.
3. On a disposable `greeting` copy, inspect a dry run, apply one fix with the report ID and refresh the report. Undo and refresh. Re-run the analysis and try the old ID. Distinguish a stale page from a consumed report. Flag any moment the UI could plausibly lead to running the wrong command.
4. Use `python3 bench/production/triage.py ../triage-NAME` and run the matching CLI with `--workspace --verify-tests --test-scope affected`. Find a later error by package, navigate with keys, compare where possible, clear filters and recover your place. Try a case with no verified fix and a clean check. Identify where developer time goes.
5. Repeat critical tasks at 1366 × 768, at a large desktop size, at 390 px, with increased text size and in dark mode. Check focus order, long paths, wrapped source, reduced motion, non-color cues, clipboard denial and whether code is readable without a mouse. If possible verify opening a real local HTML file in a second browser.
6. Separately test command discovery on the preview. In an isolated shell read `cargo borrowmap help completions`, enable completion and try `cargo borrowmap un` followed by Tab. Check flags, ordinary Cargo completion and whether the instructions work without modifying a real shell profile. State exactly which shells were tested.

## Deliverable

Lead with the three most consequential decisions and whether to ship, revise or revert each. Include a task-by-task comparison with observed steps, misclicks, hidden information, scroll distances where measurable, and where you lost confidence. Mark measurements, hypotheses and untested cases separately. For each issue give severity, affected users, reproduction, observed and expected behavior, relevant source locations, a concrete change and a falsifiable acceptance check. Show one proposed desktop layout and one narrow-screen layout in text. Say what to remove. Close with a prioritized implementation sequence, risks, and a short moderated usability protocol. Keep all evidence in the one Markdown file.
