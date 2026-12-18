# BorrowMap release backlog

**Current stage · Private preview (0.5.0)**

[Current implementation and verification](docs/Production-Readiness-Review.md) · [Earlier 0.5 review](docs/Review-0.5.md) · [Try the terminal](docs/Terminal.md)

Ratatui is the default on supported interactive terminals for private testing. Keep the public rollout gated on real use, native terminal testing and the safety checks below. The [CLI guide](cli/README.md) documents actual behavior. BM-020 supersedes earlier layout sketches. BM-021 supersedes the explicit test request and the test confirmation for the full-screen review. A checked box records a verified outcome in the private build. Remaining proposals and unchecked acceptance criteria here are work to evaluate before release.

Use this file to track proposed improvements before a public release. Keep each item's ID stable as the idea evolves. Record the user impact, evidence, recommended severity, proposed change and how to verify it.

| Severity | Recommendation |
| --- | --- |
| Critical | Block public release until resolved. |
| High | Address before public release. A workaround exists but creates substantial friction or risk. |
| Medium | Schedule for the preview if practical. A reasonable workaround exists. |
| Low | Revisit after launch or when demand grows. |

## BM-001 · Install BorrowMap without compiling it from source

**Native archive verification · High** · [Install or upgrade privately](docs/Private-preview.md). The packaging test runs the platform installer outside the checkout and checks hashes, changed archives, repeat installs, Cargo discovery, repair, undo and cleanup. Results and remaining platform checks are in the [readiness review](docs/Production-Readiness-Review.md).

**What happened.** A Windows user ran `cargo install --locked --path ./cli` and hit `error calling dlltool 'dlltool.exe': program not found` while compiling Windows dependencies. This is consistent with a GNU target missing a required tool on `PATH`. The active target was never confirmed.

**Why High.** The user could not reach the first report. Asking developers to change a working Rust setup just to try BorrowMap risks losing them at installation. A source build with the required tools is a workaround. We have one report so far and no estimate of how often this occurs.

**Proposed change.** Start with Windows x64, then cover macOS and Linux. Use GitHub Actions to build versioned binaries from the locked dependencies. During private preview, test them as private workflow artifacts. Once a release is approved, distribute the verified archives and SHA-256 checksums through GitHub Releases. Keep [installation from source](cli/README.md#install) available.

Prebuilt binaries remove the need to compile BorrowMap itself. Analyzing a project still requires Cargo, Rust and any build tools that project needs.

### Acceptance checks

- [x] Document supported OS and CPU combinations. Package `cargo-borrowmap.exe` on Windows and `cargo-borrowmap` on macOS and Linux.
- [x] Document download, checksum verification, user-level installation, upgrade and removal. Include Git Bash and PowerShell commands and guidance for the Windows `dlltool.exe` error.
- [x] On Windows with Cargo available and `dlltool.exe` absent from `PATH`, install the archive and run `cargo borrowmap --version` and `cargo help borrowmap` without changing the default Rust toolchain.
- [x] On each supported platform, verify the native archive and run it outside the source checkout. Check the downloaded archive against the build log. In a working Rust environment, reproduce `E0382` in [greeting](cli/README.md#repair-a-moved-string), apply the borrowing fix, run the program and undo the edit.

## BM-002 · Offer package manager installs

**Evaluated · Low · Revisit after public binary release** · No package manager has been adopted. [Channel decisions and checks](distribution/README.md) cover WinGet, Scoop and Homebrew. A local versioned install allows upgrades and rollback during the private preview.

Once the archives and update process are reliable, assess demand for WinGet, Scoop and Homebrew. Verified downloads would cover the immediate installation need. Each additional channel needs ongoing maintenance.

- [ ] For each adopted channel, verify that install, upgrade and removal work on a clean machine and that Cargo finds the expected version.

## BM-003 · Make terminal warnings clear without opening the guide

**Implemented for private testing · Medium** · Each alternative carries an engine-generated warning when its trade-off needs explanation. Apply labels, compiler evidence and test status appear separately. Check whether new users can explain the effect without consulting the guide.

- [x] Explain a reordered pair of effects in the terminal using the statements in the proposed edit. [The moved-string example](cli/README.md#repair-a-moved-string) exercises this rule.

## BM-004 · Make Ratatui the primary interactive experience

**Primary in private preview · High** · [Two-pane workflow](docs/Terminal.md) · [Keys and filters](cli/README.md#review-in-the-terminal) · [Release checks](docs/Production-Readiness-Review.md). BM-020 replaces the original layout. HTML is an optional export.

### Product decision

Build the main interactive BorrowMap experience in Rust with **[Ratatui](https://ratatui.rs/)**. A developer in a terminal should be able to move from a compiler error or audit finding to a reviewed, verified change and back to a clean check without memorizing flags or opening a browser. Today the developer has to carry information between terminal output, a browser snapshot and a command prompt. That becomes particularly error-prone when several crates have similar errors or a new report reuses fix numbers.

Use Lazygit solely as a reference for keyboard navigation, coordinated panes and contextual shortcuts. Design the interactions around Rust diagnostics and evidence. Do not copy Lazygit code, embed it, invoke its executable or depend on it. BorrowMap must work without Lazygit installed.

Keep **HTML as an optional, portable, read-only report**. Concentrate new interactive design work on the terminal. Maintain accurate and accessible HTML exports while deferring a separate browser application. Keep plain text for quick checks and scripting, and the versioned JSON protocol for automation, CI and editor integrations.

### 1. Entry points and compatibility

The [command guide](cli/README.md) covers the current entry points. Check each one when changing terminal detection.

| Invocation | Expected behavior |
| --- | --- |
| `cargo borrowmap` | In a supported interactive terminal, enter the diagnostics view and start the normal check. Show scope and progress immediately. |
| `cargo borrowmap audit` | Enter the same interface in audit mode. Keep audit categories and review restrictions visible. |
| `cargo borrowmap --plain` | Force ordinary text even in an interactive terminal. Support the same option with `audit`. |
| `--json`, `--summary`, `--format short` | Preserve the requested output and existing exit behavior. Never enter the full-screen interface. |
| `show` without numbers | Reopen the current snapshot interactively on a supported terminal. Use `show --plain` for scrollback. |
| `show` with IDs, `diff`, `apply`, `undo`, help and version commands | Retain direct, scriptable behavior. The interactive equivalents delegate to the same operations. |
| `cargo borrowmap --html` or `--open` | Run a fresh analysis, then print the HTML path or open it in the default browser. Preserve these shortcuts for audit runs too. |
| `cargo borrowmap report --html` | Export the latest saved analysis and print the path without rerunning Cargo checks or tests. |
| `cargo borrowmap report --open` | Open the latest saved snapshot in the system browser. Coordinate with BM-005 so bare `report` is the same shortcut. |

- Select Ratatui only when both input and output are interactive, full-screen control is supported, and no explicit output mode takes precedence. Default to plain output for pipes, redirected streams, CI and unsupported terminals. Reject conflicting modes with a short correction. Never mix progress frames, prompts or escape sequences into JSON.
- Retain Cargo package, manifest, feature, target, profile, offline and lockfile settings, arguments after `--` and test policies. Show the effective invocation and let the user copy a reproducible plain command. Help should explain how to opt out before the default changes.
- Opening a saved result, navigating, searching, comparing and exporting must not run analysis or tests. Label the snapshot with the workspace, report ID, revision when known, time, configuration and freshness. A missing, stale or incompatible report should explain the next safe action.
- Preserve the [documented exit codes](cli/README.md#use-the-json-report) for scripts. Define interactive exit behavior for a completed run, cancellation and a failed refresh. Quitting the interface must not silently convert a compiler failure into success.

### 2. One workspace, one selection

Use consistent navigation across single files in Cargo projects, libraries, binaries, examples, tests and multi-crate workspaces. Never hard-code a project, error code, file, fix number or number of alternatives. Make a clean check, an audit with no findings, a failed analysis and an empty filter result visibly different. Use a single package as the initial scope when appropriate and collapse redundant workspace navigation for small projects.

Earlier wide layout for reference. BM-020 supersedes this sketch for the default review screen. Keep the capabilities below available on demand.

```text
Workspace / active package      Diagnostics | Audit | Tests | Changes      Run state
+---------------------------+-----------------------------------------------------+
| Packages and files        | Source and compiler evidence                        |
| Matching / total counts   | Active location, related spans and callers           |
+---------------------------+-----------------------------------------------------+
| Findings                  | Alternatives, verification and trade-offs           |
| Search and active filters +-----------------------------------------------------+
| Selected diagnostic       | Selected patch, changed files and affected crates   |
+---------------------------+-----------------------------------------------------+
Scope / checks / tests / warnings                 Keys for the focused pane / Back
```

- **Workspace and findings.** Show packages, targets and files with matching and total counts. Group or sort by package, file, diagnostic code, category, risk or verification state. Jump to a source location, fix number or review ID. Keep compiler diagnostics distinct from optional audit findings. Switching views must not silently start an audit.
- **Source.** Start at the relevant expression. Connect the owning value, move or borrow, conflicting use, later use and function signature when the report provides them. Navigate across files, expand nearby context, inspect the original rustc diagnostic and copy a location. Label external or unavailable sources. Never invent missing lifetime boundaries.
- **Alternatives.** Show the selected fix, affected files, risk, checked packages, outstanding errors and reason for its eligibility. Update the source, diff, tests and visible actions together. Preserve the active finding when changing alternatives. A finding with no verified fix still needs its cause and a useful next step.
- **Diff and comparison.** Support unified and side-by-side views, before/after excerpts, file and hunk navigation, horizontal scrolling and optional wrapping. Compare two alternatives on allocation, effect ordering, API impact, synchronization, panic risk, checked consumers and test changes. Keep warnings and verdicts visible when matching rows are collapsed. Make the intended side explicit before copying or applying.
- **Tests and changes.** Drill down from totals to configuration, package, target, test kind and individual failure. Show the selected patch set, overlaps, pending verification, last successful apply and available undo. Distinguish the saved report from current files on disk.
- **Small terminals.** Collapse secondary panes first. Offer a single-pane view with a visible path back, a persistent selection summary and a way to maximize or restore a pane. Preserve focus and scroll positions through resizing. Long paths, Unicode, tabs and long Rust lines must remain inspectable.

### 3. Keyboard and discoverability

| Proposed keys | Interaction |
| --- | --- |
| `Tab` / `Shift+Tab` | Move focus forward or backward through visible panes. |
| Arrows or `j` / `k` | Move within the focused list or scroll the focused pane. |
| `Enter` / `Esc` | Open the selected item or return one level. Close overlays before leaving a view. |
| `/` / `f` | Search or open the structured filter picker. |
| `g` / `d` | Go to a finding, fix or review ID, or compare alternatives. |
| `?` / `Ctrl+P` | Open contextual help or a searchable command palette. |
| `r` / `a` / `u` | Request a refresh, preview an apply or preview an undo. |
| `q` | Quit from the top level, handling active work explicitly. |

Expose pane maximize and restore, copy location, copy patch, change sort, switch mode, export and verification actions in the palette. Keep a visible focus marker and a short footer of relevant keys. Include action names, shortcuts and disabled reasons in the palette. Every essential action must be reachable without a mouse. Text entry takes priority over shortcuts. Typing a letter in a search field must never trigger a write or run. Restore the last selection, query, sort order and scroll position when backing out of a comparison or drill-down. Use text and symbols alongside color. Support reduced-color terminals and `NO_COLOR`.

### 4. Advanced search and filters

Provide one filter model shared by the picker, typed queries and saved views. Beginners can discover values without remembering syntax. Advanced users can combine predicates, edit the resulting query and reuse it across runs.

| Field | Supported distinctions |
| --- | --- |
| `package`, `target`, `path` | Workspace member, Cargo target, file, directory prefix or glob. Distinguish diagnostic location from files edited by a patch. |
| `error`, `kind` | Rust error code, move, borrowing, lifetime, clone, conversion or signature finding. |
| `status`, `eligibility` | Compiler verification state and separate action states such as can apply, read first, review only or no verified fix. |
| `tests`, `test-kind` | Not requested, no tests ran, passed, pre-existing failure, new failure, skipped, timeout or incomplete. Unit, integration and documentation tests. |
| `allocation`, `effects`, `api` | Evidence about copies or allocations, ordering, synchronization, panic hazards, internal or public signatures, unchanged APIs and unknowns. |
| `feature`, `profile`, `triple` | Recorded feature sets, requested profile and compilation target. Distinguish default, explicit and unchecked configurations. Integrate BM-009 results when available. |
| `git` | Changed files or lines relative to a recorded revision or branch comparison. State the base and whether untracked files were excluded. |
| `confidence` | Explainable evidence such as individually verified, checked in a batch, incomplete or unconfirmed. Keep confidence separate from severity and usefulness. |

**Example queries for the preview**

```text
package:checkout status:verified allocation:no-explicit-copy
tests:passed api:internal
error:E0502 path:src/services/
package:api package:worker -tests:passed
path:"crates/shared types/**" eligibility:review-only
```

- Combine different fields with AND and repeated positive values of one field with OR. A leading `-` excludes matches. Support quoted values, literal search and optional fuzzy matching of names, paths, codes and messages. Keep structured predicates exact unless a documented pattern is used. Normalize path separators across platforms.
- Evaluate alternative-level conditions against **the same alternative**. A finding with one tested patch and a different patch with no explicit copy must not match a query requiring both properties. Likewise, keep configuration-specific evidence together. Show matching alternatives first and make other choices discoverable.
- Use only recorded evidence. `status:verified` must explain the scope of compiler verification. Test success requires evidence of executed tests. `allocation:no-explicit-copy` describes patch syntax. Reject `allocation:none` because it would imply knowledge of runtime allocation. Unknown allocation cost, missing test data or an unobserved feature must never become a positive guarantee. Disable unavailable filters with an explanation.
- Offer incremental results, matching counts, value suggestions, visible active filters, remove-one and clear-all actions. Preserve the last valid result set during a syntax error and point to the invalid field or value. Distinguish zero matches from zero findings. Keep a stable order and retain the selection while it matches.
- Allow users to save, name, rename, delete and recall common filter sets and sort orders locally. Provide built-in views for newly failing tests, review-only changes and findings without a verified fix. Separate workspace-specific views from reusable presets. Never store commands, credentials or source excerpts in a preset. Make it clear when a saved view hides findings.
- Filtering changes what is displayed. It must not alter Cargo scope, start another run, suppress a selected patch’s risks, grant apply eligibility or change a pending selection silently. Show hidden selected edits before confirmation and offer to reveal them.

### 5. Verification, editing and recovery

1. **Orient.** Show the project, effective Cargo scope, excluded packages and whether tests were requested. Explain that checking trusted projects can run build scripts and procedural macros. Show which stage is running, elapsed time, progress when measurable and a cancel action. Keep browsing and scrolling responsive.
2. **Inspect.** Put a short explanation beside each outcome, following BM-003. Show why a change might affect behavior or callers. Separate compiler success, coverage of dependent crates, test results and eligibility. Review-only IDs may be inspected or copied as previews. Explain the blocker and what additional evidence could resolve it.
3. **Verify.** Let the user choose scope and request test verification explicitly. (BM-021 turns tests on by default in the full-screen review, with an opt-out.) Show the planned packages and targets, estimated passes when available, exclusions, timeouts and possible interaction with data or services. Respect existing test policies. Compare the baseline and candidate by test identity and kind. Preserve existing failures and call out missing tests, newly failing tests, skipped crates and feature mismatches. Passing tests do not establish that the edited line ran.
4. **Preview.** Before a write, show the exact patch, every affected file, selected report ID, remaining errors, warnings and any checks or tests the operation will run. Selecting multiple fixes must detect duplicate patches, overlapping edits and competing alternatives. A batch or combined selection must pass the same joint verification required by the CLI. Keep review-only signature findings subject to BM-008.
5. **Apply.** Require deliberate confirmation and allow cancellation. Delegate to the existing apply path, including report authentication, input freshness, permission checks, staging and recovery. Never authorize a write from a row number, an exported snapshot or cached UI state. A stale report, edited file or workspace change must block the write and offer refresh. Show what changed and make consumed reports read-only.
6. **Undo.** Preview the reverse diff and explain the one-step recovery limit before replacing a previous undo record. Preserve unrelated edits when the existing recovery checks allow it. On conflicts, leave all files untouched and show the recovery location and next step. Keep discarding an undo record separate from reversing a patch.
7. **Reanalyze.** Provide manual refresh and an opt-in watch mode for saved workspace changes. Debounce edits, coalesce pending work and ignore generated output. Prevent concurrent writers and stale results from replacing a newer report. Never repeat tests on save without explicit consent. Restore the selected finding by stable identity when possible, and say when it was resolved or is outside the new scope. Preserve the last usable snapshot on failure or cancellation.

### 6. Shared architecture and terminal reliability

- Keep one analysis engine and [versioned report model](docs/Protocol.md). The engine owns diagnostics, compiler probes, test comparisons, ranking, scope, patch identity and edit authorization. Share filtering, sorting and evidence formatting where applicable. Ratatui, plain text, HTML and JSON must agree about the same report.
- Separate UI state from evidence. Track the report ID, active mode, stable finding and patch identifiers, focused pane, filter expression, navigation history, scroll offsets and pending action. Never persist a fix number as a durable identity across reports. Avoid a second interpretation of compiler rules in the UI.
- Keep Cargo work off the input and redraw path. Send progress, completion, cancellation and errors through a bounded event stream tagged by run. Stop child processes on cancellation. Only publish a completed result for the current run. Restore cursor, input mode, colors and the original terminal screen after quit, errors, interrupts or a panic.
- Render visible rows, index searchable metadata once per report, cache expensive diffs and load long logs on demand. Treat all source, paths, compiler output and test logs as untrusted display text. Escape terminal control sequences and never execute strings taken from a report.
- Measure time to first useful view separately from compilation. Benchmark navigation, filtering, comparison, redraw latency and memory with thousands of findings and large test suites. As an initial target, keep the 95th percentile of keypress-to-visible-update time below 100 ms for ordinary navigation and filtering over 10,000 indexed findings on a documented reference machine. Report measurements and regressions.

### 7. Optional HTML and automation

- Keep HTML self-contained, offline and read-only. Support code review, CI artifacts, team handoff, historical comparisons and people who prefer browser navigation. Include source references, side-by-side patches, risks, basic search and filtering, checked scope, tests, limitations and the time and revision of the snapshot.
- Export from saved evidence without a running terminal session, local server or backend. Preserve a clear distinction between a full export and an explicitly filtered subset. Show omitted counts and active filters on a subset. Never drop relevant warnings or failures. Opening an export cannot run Cargo, write files, apply changes, undo them or start a watcher.
- Treat reports as potentially sensitive. Warn before sharing and offer a redacted export that removes source, patches, absolute paths and sensitive command or log content from the embedded data as well as the visible page. Explain what remains. Never upload automatically or include local edit credentials.
- Generate HTML on explicit request in the target design. Keep the local evidence needed by `show`, `apply` and `undo` independent of HTML generation. Preserve existing `--html` and `--open` workflows. Document the transition for users and CI jobs that currently read an automatically generated `target/borrowmap/index.html`. Avoid leaving an older page looking current. If the browser launcher fails, retain the file and print its path.
- Preserve clean machine-readable stdout, the JSON schema contract and scriptable commands for automation and editor integrations. A separate IDE client can consume the same evidence later. No browser or editor integration is required to complete the terminal workflow.

### 8. Delivery order

- **P0 — Trust and core workflow.** Establish the shared report and action interfaces, terminal lifecycle, plain fallback, keyboard navigation, source evidence, comparison, test verification, safe apply and undo. Keep `--plain` available for an immediate fallback.
- **P1 — Daily use at scale.** Complete advanced filters, saved views, workspace navigation, the command palette, reanalysis, cancellation, accessibility and performance testing. Validate the private default with users before a public launch. Document migration and the plain-text escape hatch.
- **P2 — Portable reporting.** Maintain offline snapshots and compatibility throughout the transition. Prioritize export, redaction and review usability over new browser-only workflows. Coordinate saved-report opening with BM-005.
- **P3 — Integrations.** Keep the protocol suitable for future editor clients. Separate IDE work from this terminal deliverable.

### Acceptance checks

- [ ] With Lazygit absent, start a check and an audit from supported terminals on macOS, Linux and Windows. Verify default mode, explicit plain mode, CI, redirected input and output, help, JSON parsing, exit codes and terminal restoration after interruption.
- [x] Complete the full review workflow using only the keyboard on unrelated single-crate and multi-crate projects. Follow a cross-file diagnostic, compare two fixes, inspect tests, return to the same selection, preview, apply, undo and recheck without opening a browser.
- [x] Exercise narrow and wide layouts, resizing during a diff, long paths, Unicode, keyboard-only navigation, reduced color, a clean project, no verified fix, failed analysis and empty search. The active pane, next action and way back stay discoverable.
- [x] Validate filter composition, quoted paths, exclusions, same-alternative and same-configuration matching, missing evidence, malformed queries, saved views, clear-all and stable selection. Confirm that filtering never starts Cargo or hides a selected patch’s risks.
- [x] Compare outcomes against plain CLI and JSON for individual and grouped changes, partial checks, conflicting edits, public API risks, stale reports and review-only candidates. Changing sort order or refreshing a report must never redirect an action to a different patch.
- [x] Distinguish zero tests from successful execution in a workspace with hundreds of unit, integration and documentation tests. Cover existing failures, a new failure, missing tests, policy exclusions, timeouts and interrupted verification. No unrequested test run occurs during navigation or refresh.
- [x] Exercise multi-file apply and undo with unrelated and overlapping local edits, a replaced report and an interrupted operation. Confirm that each UI action respects the CLI’s write and recovery safeguards.
- [x] Measure a large report during background analysis and repeated file saves. Publish the benchmark fixture, environment and latency results. Verify cancellation, stale-event handling, bounded resource use and recovery after rapid edits.
- [x] Export and reopen a saved report offline with no new analysis. Verify full and filtered views, browser-launch failure, stale snapshot labeling and redaction of embedded data. Check that the normal terminal workflow still works with no HTML file.
- [ ] Before a public launch, observe first-time and experienced Rust developers on unfamiliar projects. Record wrong selections, navigation dead ends, misread test evidence and time to a correctly reviewed change. Resolve any path to unintended edits or misleading verification claims.

## BM-005 · Open the saved report in the default browser

**Implemented for private testing · Medium** · `report` exports the saved result and requests the default browser in interactive use. `report --html` prints a path. Verify desktop integration in VS Code on each platform.

In VS Code, Cmd-clicking the HTML path can open the report as source. Make `cargo borrowmap report` open the latest saved report directly in the system default browser. Keep `--open` for fresh analysis.

- [ ] From VS Code and Terminal, reopen the same report without rerunning checks or tests. If opening fails, print the path. If no report exists, suggest `cargo borrowmap --open`.
- [x] For a misplaced `--report`, explain how to open the report and how to pin a fix with `--report ID`. Never suggest the rejected argument back to the user.

## BM-006 · Set up borrowmap.sh on Cloudflare

**Staged locally · High · Public release decision required** · The [distribution kit](distribution/README.md) prepares a Cloudflare Pages site, install instructions and checksum-pinned POSIX and PowerShell installers. Preview installers accept local archives. Public hosting, release files and DNS remain unchanged.

`borrowmap.sh` is registered with Cloudflare. Give users one place to install BorrowMap without compiling it locally. Keep preview builds private until release.

- [ ] Configure hosting, DNS and HTTPS. Verify that `https://borrowmap.sh` loads and `www` redirects to it.
- [ ] Publish installation instructions at `/install` with links to the docs, Cargo instructions and verified binary downloads from BM-001.
- [ ] Serve inspectable `/install.sh` and `/install.ps1` scripts. Detect the OS and architecture, verify each download before installing, and test `cargo borrowmap --version` on clean macOS, Linux and Windows machines.

## BM-007 · Evaluate `clap` for the CLI

**Evaluated · Medium** · Keep [one shared command vocabulary](cli/src/args/spec.rs) and the current parser in 0.5. Bash and Zsh adapters complete commands through Cargo. Revisit `clap` when the validation rules or number of adapters outgrow that table.

Continue testing help, parsing and completions together as commands grow. The [interactive check](bench/production/completions.py) presses Tab in Bash and Zsh, including `cargo borrowmap un` → `undo`. Even with `clap` and `clap_complete`, the shell must load a completion adapter.

- [x] Weigh clearer errors and simpler maintenance against build time and binary size. Preserve existing commands, Cargo flag forwarding after `--`, exit codes and scripts.

## BM-008 · Allow verified signature edits from `audit`

**Restricted to manual review · High** · A [counterexample](docs/Review-0.5.md#why-signature-audits-stay-read-only) changes which method Rust calls while the existing suite passes. Compiler and test success alone cannot justify automatic promotion. The original proposal below stays blocked pending stronger evidence.

In `serde_json`, changing the private method `f64_from_parts` from `&mut self` to `&self` compiled and 244 tests passed before and after the edit. BorrowMap still showed “Review only · r1” and “0 applicable”, leaving the developer to reproduce the patch manually.

- [ ] Define and validate a criterion that detects changed method dispatch and other observable effects before considering a numbered private signature edit. Support dry run, apply and undo. Require explicit confirmation for public API changes and warn about downstream callers outside the workspace.
- [x] Block application on new test failures. Keep incomplete verification review-only. In the CLI and HTML report, explain the reason and the next step. Offer **Copy apply command** when eligible.
- [x] Test a feature-gated method like `f64_from_parts` with and without `float_roundtrip`. Show which configurations were checked.

## BM-009 · Audit multiple Cargo configurations and rank findings by usefulness

**Read-only comparison in private preview · High** · [Feature comparison guide](cli/README.md#compare-feature-builds). Plans include provisional test costs and uncovered conditions. The report distinguishes physical sites from attempts, ranks impact separately from permission, and shows test results by build. [Independent Cargo comparison](bench/production/README.md#catch-a-regression-in-one-of-two-builds). Grouped recommendations and write access across builds remain gated on proof of identity, combined verification and recovery.

### Problem and outcome

Rust projects can compile different implementations of the same item depending on features, target, package selection or build configuration. A single audit sees only one build. Enabling every feature can exclude negative branches, unify features across workspace members or select incompatible backends. Manually repeating the audit also replaces the last report and leaves the developer to reconcile the patches.

A developer should be able to ask **which changes are useful, where did the compiler validate them, and what remains unchecked?** One run should produce a reproducible plan, one consolidated report and a short list of prioritized changes. Support standalone crates, binary and library packages, virtual workspaces and mixed workspaces. Preserve the existing single-configuration workflow.

### Proposed interface

These commands illustrate the proposed behavior. Flag names and budgets are design choices for review.

```sh
cargo borrowmap audit --matrix --plan
cargo borrowmap audit --matrix --workspace --open
cargo borrowmap audit --matrix -p core_lib --max-configs 6 --verify-tests
cargo borrowmap audit --matrix --profile ci --diff HEAD --json
```

- Make exploration opt-in. Plain `audit` keeps its current cost and semantics. Explain the difference between `--all-features` and `--matrix` in help.
- `--plan` previews selected packages, ordered configurations, exact Cargo arguments, why each row matters, exclusions, limits and estimated work. Planning may read manifests, sources and Cargo metadata. It must leave the checkout, lockfile, report and undo record untouched and run no builds or tests. If full dependency resolution would require writes, defer it and label the estimate. Mark estimates as provisional.
- Use explicit per-run limits for configurations, elapsed time and compiler trials. Start with a proposed default of eight configurations including the requested build. Show how to increase the budget or run a missed configuration directly. Never imply exhaustive coverage from a bounded search.

### 1. Discover the workspace and plan configurations

1. Resolve the manifest, workspace members, default members, enabled targets, dependency edges and named profile using the same scope rules as a normal audit. Preserve package exclusions, `--diff`, `--public`, explicit target selections, Cargo argument forwarding and network or lockfile policies. Analyze editable workspace sources only.
2. Collect declared features, default feature sets, optional dependencies, feature forwarding and target `required-features`. Index relevant `#[cfg]`, `#[cfg_attr]` and `cfg!` conditions, including parent modules, nested predicates and `all`, `any` and `not`. Treat source conditions as planning hints. In particular, `cfg!` evaluates a boolean and both arms of an ordinary `if` can still be type-checked. Cargo and rustc determine what actually compiles.
3. Start with the exact requested build. Respect explicit constraints on every generated row. Show conflicting alternatives as opt-in follow-ups. For unconstrained dimensions, consider defaults, defaults disabled, individual features, combinations required by predicates and feasible complementary branches. Include member-specific builds when feature unification can hide differences. Keep feature names qualified by package.
4. Prefer rows expected to reach the most previously unseen sites or branches for the least work. Use stable tie-breaking and deduplicate equivalent requests. Preserve the requested rows and report any changes to the execution order based on observed coverage. Avoid enumerating the full feature power set. Include an all-features row only when useful. Isolate incompatible combinations so one failed row cannot erase successful results.
5. Allow explicit project profiles or user-supplied rows for cross targets, platform-specific dependencies, custom build-script conditions and mutually exclusive backends. Never install toolchains, fabricate `--cfg` values, provision services or run arbitrary commands from workspace metadata. Explain when another host, runner or dependency is required.

### 2. Establish independent evidence

- Use one source snapshot across rows. Record the toolchain, selected packages, target kinds and triples, requested flags, resolved features per package and relevant build settings. Separate host and target evidence where they differ. Invalidate affected evidence if the source, manifests, lockfile, toolchain or configuration changes. Keep secrets and raw environment contents out of reports.
- Establish an unedited baseline for each row in the existing scratch workspace. A broken baseline, unavailable target, policy exclusion, timeout or cancellation must have its own outcome. Continue independent rows when safe. A baseline failure cannot establish that a proposed edit introduced a regression.
- Reuse the [audit scanner](cli/src/lab/audit.rs) and [compiler probes](cli/src/lab/proof.rs) to confirm each site in each row. Distinguish confirmed active, known inactive, unconfirmed, skipped and failed checks. An absent probe alone leaves a site unconfirmed. Keep generated or macro-expanded code without a reliable editable span visible as a limitation.
- Compare each candidate against its own row’s baseline. Record the patch, compiler verdict, affected consumers, new warnings and test evidence. A clean compilation with the edited branch disabled provides no evidence about that branch. Keep [default-feature checks](cli/src/lab/config.rs) distinct from discovery of new sites.
- Execute tests only with explicit verification consent. Honor test scope, unit-only mode, exclusions and timeouts. Show expected passes before execution and warn about repeated side effects. Compare unit, integration and documentation tests per configuration, preserving existing failures, new failures, missing tests, ignored tests, empty suites and unavailable runners. Never sum repeated runs into a count of unique tests.
- Reuse compatible build artifacts and baseline results within the run. Bound parallelism and scratch storage. On interruption stop child processes, retain a clearly marked partial summary and preserve the previous usable report and recovery record.

### 3. Consolidate findings and validate patches

- Identify a physical site by workspace package, relative file, original span, source fingerprint and transformation. Count it once across repeated builds. Keep distinct implementation spans separate even when their names match.
- Group alternatives only when the module, enclosing type or trait, item identity, conditional relationship and proposed change agree. Show the evidence for grouping. If identity is ambiguous, keep findings separate. A branch that needs exclusive access must retain it.
- Offer a combined diff only for compatible, non-overlapping edits. Recheck the **exact combined patch** in every relevant planned configuration, including affected workspace consumers. Repeat requested tests on the combination. Independent passes cannot establish that the combination works. If it fails, expose the failing row and retain separately validated alternatives with their limits.
- Preserve existing apply restrictions and BM-008. Missing required evidence, new failures or conflicting results must withhold automatic application. Tie any future apply authorization to the exact patch, source snapshot, configuration plan and verification results. Reject stale selections. A combined edit must support a single dry run and one atomic undo across files.

### 4. Present useful results

- In the terminal, lead with distinct findings, configurations completed or skipped and unresolved coverage. Expand details in `show` and the offline HTML report. For each finding show the affected files, per-configuration evidence, trade-offs, reason for any restriction and a reproducible next command.
- Distinguish unique sites, site/configuration attempts and grouped recommendations. A site confirmed in one row can remain unresolved in another. Explain why coverage is incomplete, including budget exhaustion. Never describe unconfirmed sites as missed optimizations.
- Rank usefulness separately from confidence and apply eligibility. Prioritize concrete reductions in required access or demonstrably avoidable work. De-emphasize empty functions, unused parameters and cosmetic conversions, with a reason and a way to reveal them. Recognize callback and trait constraints. Avoid promising fewer allocations when a callee may still perform the same conversion. Keep failures and risk warnings visible regardless of rank.
- Produce one report with stable selection IDs and a configuration-by-finding table. Extend the [JSON protocol](docs/Protocol.md) compatibly or version breaking changes. Preserve existing counters and exit behavior for ordinary audits. Define machine-readable partial-run status and document exit behavior for failed baselines, tool errors and incomplete coverage.

### Suggested delivery order

1. **Planning and discovery.** Add a read-only plan and deterministic fixture coverage for feature selection, limits and unsupported targets.
2. **Execution and reporting.** Run each row through the existing single-build audit, collect evidence in memory or scratch storage, then publish one consolidated report. Start with review-only results while validating coverage and deduplication.
3. **Grouped patches and prioritization.** Verify combinations across rows, expose the ranking rationale and exercise the CLI, HTML and JSON together. Enable apply only for eligible changes once the recovery and stale-report checks cover the entire matrix.

### Acceptance checks

Use small, dependency-light fixtures with known expected outcomes. Compare the matrix against independent Cargo runs on the same source revision.

- [x] A crate with complementary feature gates exposes both implementations across rows. An all-features run alone misses the negative branch. A third, unconditional finding appears once with evidence from both rows.
- [x] Two unrelated methods with the same name stay separate. A pair of conditional implementations where only one permits shared access produces no unsafe combined recommendation.
- [x] A mixed workspace exercises optional dependency forwarding, identical feature names in different members, a feature-gated binary, excluded packages and downstream callers. A failing consumer blocks the affected patch.
- [x] A defaults-disabled library, incompatible feature pair, unavailable cross target and unresolved custom condition yield distinct, actionable results. Other valid rows finish.
- [x] Two edits that pass separately but fail together never receive a combined apply command. A regression in a single configuration remains visible even when all other rows pass.
- [x] A workspace with hundreds of unit, integration and documentation tests preserves per-row counts, exclusions, zero-test cases and existing failures. Without verification no project tests execute. With verification, a timeout or missing runner cannot appear as a pass.
- [x] A no-op helper ranks below an actionable change. Moving a conversion into a callee produces no unsupported performance claim. Both findings remain inspectable.
- [x] Repeating the same inputs produces the same plan and ordering. Enforce limits on a large feature graph, show omitted rows and prove that cancellation and stale reports cannot overwrite user work. Record cold and warm timings, compiler invocations, test passes and peak disk use against manual runs.
- [x] Terminal, HTML and JSON agree on evidence, counts and eligibility. Cover `--plan`, mixed success, partial coverage and zero findings in CLI help, the guide and automated regression tests.

## BM-010 · Reduce and control disk use across workspaces

**Implemented for private testing · High** · [Measurements and safeguards](docs/Review-terminal-storage.md#disk-use-in-an-existing-project) · [Storage controls](cli/README.md#manage-disk-use)

**User impact.** Developers need to know how much space a run can use, what stays on disk and how to reclaim it safely. Each workspace keeps its own build cache. Tests and feature combinations can leave hundreds of MiB per project, even after returning to ordinary checks.

**Evidence from 0.5.0.** On Linux with `serde_json 1.0.157`, three identical checks each left 28.7 MiB in `target/borrowmap`. Two runs with `--verify-tests` each left 454.4 MiB. During a subsequent audit the scratch directory reached at least 662 MiB, then fell back to about 455 MiB. Repeated checks reused space. These figures illustrate temporary peaks and retained builds on one machine. Measure both separately.

**In the preview**

- `K` and `cargo borrowmap cache status` show this workspace’s reclaimable trial cache. Preview with `c` or `cargo borrowmap clean --dry-run`. Confirm with `y` or run `cargo borrowmap clean`. The next check may need to rebuild dependencies.
- Keep up to 256 MiB of scratch after each run. Set `--cache-mib N` or `BORROWMAP_CACHE_MIB`, or choose `--low-storage` for zero retention. Warn below 512 MiB free. Active builds can exceed the retention budget. Trials reuse compatible artifacts by value.
- Restrict cleanup to verified BorrowMap scratch paths under the workspace lock. Preserve source, ordinary Cargo builds, saved reports, views, receipts and undo. Refuse unsafe links and concurrent cleanup.

### Acceptance checks

- [x] Measure peak and retained bytes, cold and warm run times, and rebuilds across repeated checks, tests, audits and feature matrices on small and multi-crate projects. Confirm the cache settles within budget and verification results stay consistent.
- [x] On Linux, compare preview and removal, repeat cleanup, re-open reports and undo. Exercise cancellation, simulated low space, changed previews, locks, links and migration from a previous build.
- [x] Check cache preview, cleanup, ordinary build integrity and link refusal on macOS and Windows, including [Windows directory junctions](cli/tests/native.py).
- [x] Test HTML replacement, Apply and Undo with [child-only file limits and a full disposable Linux filesystem](bench/production/README.md#interrupt-output-without-filling-a-disk). Verify file contents after each refusal and recovery after freeing space.
- [ ] Repeat the Linux out-of-space tests on disposable macOS and Windows volumes before public release.

## BM-011 · Open the full BorrowMap guide from Ratatui

**Implemented for private testing · Medium** · [Guide controls](docs/Terminal.md) · [Validation](docs/Review-terminal-storage.md#security-scope-and-release-gates)

`?` keeps the quick key reminders. `H` (Shift+H) opens the searchable manual. Quick help lists it, and `Ctrl+P` offers **Open full guide**. Use `Tab` for contents, `/` to search and `b` for the local browser edition.

- Bundle the [crate guide](cli/README.md) used by Rustdoc and reuse the installed version’s Cargo help text. Explain each command, flag and result label with examples, trade-offs and limits. Include the equivalent shell command where useful.
- Start at the topic for the current screen or selection. For example, on a **Review only** audit finding, explain why automatic application is unavailable and how to inspect the patch. Offer a table of contents, full-text search and an option to open the same guide in the default browser.
- [x] Verify offline access from an installed binary outside the BorrowMap checkout. Opening help must never run Cargo, build the user’s project or send project data anywhere.
- [x] Verify that `Esc` returns to the same pane, selection, filters, marks and scroll position. Keep the terminal guide usable if the browser cannot open. Covered uppercase H as text in search fields and exercised navigation on Linux in a POSIX terminal and the Code OSS integrated terminal.
- [ ] Repeat in desktop VS Code and standalone terminals on native macOS and Windows, including the OS browser handoff.

## BM-012 · Leave zero BorrowMap leftovers in a project

**Implemented for private testing · High** · [Preview and cleanup](cli/README.md#manage-disk-use) · [Tree, recovery and interruption tests](cli/tests/storage.rs). Cleanup checks local receipts, file hashes, directory identity and the workspace lock. The command leaves unrecognized files alone and explains why cleanup stopped.

**User impact.** After reviewing a project, developers should be able to remove every BorrowMap artifact from the checkout in one command. Ordinary `clean` and `--low-storage` clear scratch but leave reports that can contain source code, lock files and undo data.

**Command** · `cargo borrowmap clean --all` for the current workspace. Keep ordinary `clean` unchanged.

- Preview with `cargo borrowmap clean --all --dry-run`. Show the workspace, total size and what will be lost. Require explicit confirmation before discarding undo history. Applied source changes stay in place.
- Remove verified BorrowMap scratch, reports, HTML exports, recovery files, markers and locks. Leave no `target/borrowmap/` directory. Remove an empty `target/` only if BorrowMap can prove it created it.
- Preserve user files, ordinary Cargo builds, other workspaces and settings outside the checkout. Never invoke `cargo clean`. Refuse unsafe paths or concurrent runs. Identify any leftovers and exit unsuccessfully if cleanup is incomplete.

### Acceptance checks

- [x] Compare the full project tree, including ignored files, before and after a check, audit, HTML export and cleanup. Cover fresh and existing build directories, multi-crate workspaces and interrupted runs.
- [x] Verify dry-run and cancellation change nothing, undo loss requires consent, unknown files survive, and a second cleanup creates nothing and reports zero bytes.

## BM-013 · Remember recurring confirmations across the terminal UI

**Implemented for private testing · Medium** · Shift+Y remembers only the current action for this workspace and build scope. Use `R` or the command palette to reset. [Terminal replay](cli/tests/tui.py) · [Confirmation receipts](cli/src/apply/consent.rs).

**User impact.** Developers repeating the same action in a trusted workspace should be able to skip its confirmation next time. Use one consistent shortcut across eligible prompts, including switching to Check or Audit and starting Watch.

- Keep the footer short. Offer `y Yes once`, `Shift+Y Yes, remember for this workspace` and `Esc Cancel`. Explain the action and its risks on first use.
- Remember each action separately in user settings outside the checkout. Skip only that prompt when the user explicitly repeats the action in the same workspace. Ask again if the workspace identity or execution scope changes.
- Let users review and reset individual choices or clear them all from `Ctrl+P` → `Remembered confirmations`.
- Always confirm test execution, applying or undoing edits, and destructive cleanup. Keep scripted CLI behavior unchanged. (Since BM-021 the full-screen review runs tests by default, so a remembered switch runs with the current tests setting.)

### Acceptance checks

- [x] Verify the shortcut across multiple prompts and after restart. Remembering Watch leaves Audit and other workspaces unaffected. Choosing `y` or `Esc` saves nothing.
- [x] Verify reset and changed scope bring the prompt back, protected actions still require consent, and no preference files appear in the project.

## BM-014 · Distinguish pane numbers from result counts

**Implemented for private testing · Medium** · Pane titles now use names. Findings count issues. The Inspector shows a position for multiple choices and a separate apply number or review ID.

**Original issue.** When the selected finding has one suggestion, `2 Fixes · 1 review only` makes it look as though a second fix is missing.

In Check and Audit, keep counts after the title, as in `Findings · 1 of 2`. If a pane has a numeric shortcut, put it in brackets, as in `[1] Findings · 1 of 2`. Follow the two-pane layout in BM-020. Keep the distinction visible without color or extra instructions.

### Acceptance checks

- [x] Switch between findings with zero, one and several fixes. Any pane shortcuts stay fixed while counts reflect the selection and active filters.
- [x] Verify titles remain unambiguous in narrow terminals and with color disabled.

## BM-015 · Make each finding look like one selectable item

**Implemented for private testing · Medium** · One highlight covers the entire finding, even when the title, function and file need separate lines. Audit names the proposed change.

**Original issue.** Highlighting only the file location makes the description look like a separate, disabled row. Two findings can look like four choices.

- In Audit, lead with the concrete change, such as `Replace &mut self with &self`. In Check, lead with the diagnostic. Put the function name and source location on the second line.
- Highlight both lines together. Give each finding one selection marker, indent its details and keep unselected findings readable.

### Acceptance checks

- [x] With two findings, one arrow press moves the entire highlight to the other finding. The counter, source, fixes and patch follow the selection. `Enter` opens the Inspector for that finding.
- [x] Verify grouping stays clear with color disabled, long paths and narrow terminals.

## BM-016 · Make terminal actions accessible across keyboard layouts

**Implemented for private testing · Medium** · Use `l` for split view, `n` and `N` to move, `F` to type a filter, `f` for the picker, `L` for keys and `H` for the manual. Existing aliases remain available. [Keyboard and text-entry tests](cli/src/tui/tests.rs) cover terminal events. Physical layout checks remain open.

**Original issue.** The Patch footer offered `|` for side-by-side view. Some layouts require Option or AltGr to type it, and the terminal may send a modified key. The command palette offered `Split or unified diff`, but searching for “side by side” missed it.

- Review shortcuts across all panes, dialogs and the guide. Give actions bound to symbols such as `|`, `[`, `]`, `/` and `?` a simple letter or navigation key alternative. Keep existing shortcuts as aliases where possible.
- Show one accessible shortcut per action in the footer. List aliases in help and make palette actions searchable by the words users see on screen.
- Keep text entry and modifier handling intact. Typing symbols in filters or search must never trigger commands.

### Acceptance checks

- [ ] With US and Spanish layouts, verify split view, change navigation, filtering and help without typing punctuation. Include VS Code on macOS and an AltGr layout on Windows or Linux.
- [x] Verify both “side by side” and “split” find the same command. Check that the selected patch stays visible when switching views.

## BM-017 · Audit filter behavior and make selection clear

**Implemented for private testing · Medium** · [Filter walkthrough](docs/Terminal.md#work-through-a-larger-report). Move through fields and values with arrows and Enter. The picker previews matches. In the query editor, Enter accepts suggestions, Esc restores and Ctrl+U clears.

**Original issue.** In `/` → **Filter findings**, a highlighted field looks selected. Pressing Enter with an empty query closes the dialog and leaves every finding visible. Users can reasonably conclude that filters only work when they type.

- Reproduce this in Check and Audit. Compare the query editor (`/`) with the field and value picker (`f`). Trace what the arrows highlight, what Tab inserts, what Enter applies and what Esc restores.
- Make the no-typing path easy to find. Use short hints to distinguish suggestions from active filters and show how many findings match. Investigate any mismatch between the preview, applied results and selected patch.

### Acceptance checks

- [x] Start with two findings in different files. Without typing, select a path and narrow the list to one finding. Verify the equivalent typed query and Tab completion produce the same result.
- [x] Check Enter on an empty query with a highlighted suggestion, incomplete input, zero matches and combined filters. Verify cancel restores the previous selection and clearing filters brings back all findings.

## BM-018 · Show when a patch needs manual review before offering Apply

**Implemented for private testing · Medium** · Manual review shows a short reason and offers evidence or copy. An unavailable Apply leaves the patch open. Marked edits have their own preview and targets. [Examples](docs/Terminal.md#read-a-review-only-suggestion).

**Original issue.** In Audit, select a review-only signature change and focus Patch. The footer offers `a apply…`, then pressing it opens “Cannot apply” and repeats the warning. Users can mistake a deliberate safeguard for a failed edit.

- Use the same eligibility decision for the footer, command palette and action handler in Check and Audit. Offer Apply only for eligible targets. Keep marked batches distinct from the current patch.
- Replace repeated warnings with one short, specific reason beside the diff. For example, “Manual review · Changing this signature can change which method runs.” Offer useful actions such as `e Why` and `y Copy…`. Put technical detail in Evidence or the guide.
- If someone presses `a` on a review-only suggestion, keep the patch in view and point to the reason inline. Preserve all write safeguards. Passing tests alone cannot unlock a signature audit.
- Reduce clutter across the review flow. Remove redundant labels and irrelevant shortcuts before adding hints. Keep risks and the way back visible.

### Acceptance checks

- [x] Switch between review-only, applicable, blocked and marked changes. Verify the advertised action matches its actual target, and a blocked shortcut starts no write or verification job.
- [x] Compare narrow and wide terminal captures. A user can see why a change needs review and what to do next without dismissing a dialog or reading the same warning twice.

## BM-019 · Show progress in the existing terminal footer

**Implemented for private testing · Medium** · [Stage progress](cli/src/runner/stage.rs) counts completed work. Only comparable, stable trials get a remaining-time estimate. Unknown totals use activity and elapsed time.

**Original issue.** Elapsed time alone gives little sense of how much work remains during a long audit.

- Reuse the current status line. For a stage with a known total, show a compact bar and completed work, for example `Audit  ━━━━━━────  12/20 checks  ~8s left`. Estimate time only when comparable work has run at a consistent pace. Scope the estimate to the displayed stage.
- When the total is unknown, show a small activity indicator, stage and elapsed time. Never invent a percentage or countdown. Preserve cancellation and disk warnings, and remove the indicator when work ends.

### Acceptance checks

- [x] Exercise known and unknown totals, uneven trials, stage changes and cancellation. Verify a new run starts fresh and the footer stays readable in a narrow terminal without adding rows.

## BM-020 · Declutter review with Findings and one Inspector

**Implemented for private testing · High** · [Before and after](docs/Production-Readiness-Review.md) · [Try the Inspector](docs/Terminal.md). Findings and Inspector share the terminal. Check starts with the source and Audit with the proposed change. Narrow terminals show one view at a time.

**Original issue.** One Audit suggestion can repeat the same function and change in four panes. Users have to work out which copy to select. Give the code the most space and make the next action clear.

- Default to two panes on wide screens. Findings on the left shows one selectable entry per issue. The Inspector on the right combines source, patch and the selected change’s status. On narrow screens, open the Inspector in place and use Esc to return to the same finding.
- **Check** opens at the annotated cause. Let users inspect a proposed diff and return to the exact source location. **Audit** opens on the diff with expandable context. Keep related spans, cross-file navigation, original diagnostics and side-by-side comparison available on demand.
- **Zero alternatives** show the cause and a useful next step. **One** show it directly. **Several** show a compact selector inside the Inspector. Switching alternatives updates the diff, evidence, warnings and action target together. Retain access to review-only and rejected candidates.
- Show the path, eligibility, material risk and verification state once where needed. Keep details in Evidence and help. Use one contextual footer line at rest. During work, reuse it for progress and cancellation. Avoid redundant titles, repeated warnings and empty panes.
- Keep focus visible. Tab visits visible panes, Enter inspects and Esc steps back. Preserve selection, filters, scroll position and patch identity across resize, comparison and return. Never redirect an action to another patch.

### Acceptance checks

- [x] Capture the same Audit finding with a single review-only change and the same Check diagnostic with multiple alternatives before and after. Verify reduced repetition, more visible code and no unavailable Apply hint.
- [x] Exercise no fix, a multi-file patch, filtered results, marked edits and narrow terminals using only the keyboard. Verify evidence, comparison, preview, undo and navigation back remain reachable. Test that changing alternatives or filtering cannot apply the wrong patch.

## BM-021 · Make the default review as easy as 1 2 3

**Implemented for private testing · High** · [Three steps](cli/README.md#review-in-the-terminal) · [Which tests can run](cli/README.md#decide-which-tests-can-run) · [What runs](SECURITY.md#what-runs). Enter is the one way forward, tests run on each fix by default and each fix has one plain explanation.

**Original issue.** The owner and a beta tester could not follow the review. The Evidence window on `e` listed fields without saying what to do next. With the unit-only switch left on, the header read `No tests ran` right after a test run and `T` listed `0 passed · 0 failed · 0 ignored`. Tests were a separate step behind a dense prompt, and each new run asked a question first.

**Before and after.** [The explanation on `e`](docs/review/easy-explain.png) · [`No tests ran`](docs/review/easy-no-tests-ran.png) · [the test list](docs/review/easy-test-list.png). Captured on `serde_json`.

- **One way forward.** Enter walks from a finding to its cause, to the fix, to the apply preview. Esc goes back one step. After an apply or undo the review checks again by itself.
- **Tests by default in the full-screen review.** A fix is tested once the project builds with it. `--no-tests` and `t` opt out. Text, JSON and HTML keep the explicit `--verify-tests`, and a feature matrix stays explicit everywhere. For the review only, this replaces the explicit request in BM-004 and the test confirmation in BM-013.
- **No test run that cannot say anything.** A clean check runs no baseline. A fix that leaves other errors reads `not tested yet` and stays as applicable as it is without tests. No joint patch is formed only because tests are on.
- **One explanation, one place for tests.** `e` answers what the fix is, whether it is safe and what to do. `m` adds the recorded detail. `t` says what ran, lists every test, holds the switch and keeps scope and unit-only behind `o`.
- **Fewer questions.** `r` and `x` start at once unless findings, marks or a saved report would be dropped. Typing a number remains for Read first, several fixes at once and marks hidden by a filter. Replacing an earlier undo record needs `y` under a visible note.

**Trade-off to review before release.** The review now executes project tests without a separate question. [Local data and trust](SECURITY.md) and the guide say so, and workspace policy can exclude packages and targets. Decide before a public release whether the first run in a workspace should ask once.

### Acceptance checks

- [x] From a failing project, reach an applied fix and a clean result with Enter, Enter and `y`. Take it back with `u` and `y`.
- [x] With two errors and one test, each first fix stays applicable and reads `not tested yet`. After the first apply, the fix for the last error shows the passing test.
- [x] `--no-tests` and `t` keep tests off. Plain text and JSON run no tests without `--verify-tests`. A check started by Watch never runs tests.
- [ ] Watch three developers who have not seen BorrowMap finish the first exercise without opening the guide.
