# BorrowMap release backlog

**Current stage · Private preview (0.4.0)**
Use this file to track proposed improvements before a public release. Keep each item's ID stable as the idea evolves. Record the user impact, evidence, recommended severity, proposed change and how to verify it.

| Severity | Recommendation |
| --- | --- |
| Critical | Block public release until resolved. |
| High | Address before public release. A workaround exists but creates substantial friction or risk. |
| Medium | Schedule for the preview if practical. A reasonable workaround exists. |
| Low | Revisit after launch or when demand grows. |

## BM-001 · Install BorrowMap without compiling it from source

**Open · High · Recommended before public release**

**What happened.** A Windows user ran `cargo install --locked --path ./cli` and hit `error calling dlltool 'dlltool.exe': program not found` while compiling Windows dependencies. This is consistent with a GNU target missing a required tool on `PATH`. The active target was never confirmed.

**Why High.** The user could not reach the first report. Asking developers to change a working Rust setup just to try BorrowMap risks losing them at installation. A source build with the required tools is a workaround. We have one report so far and no estimate of how often this occurs.

**Proposed change.** Start with Windows x64, then cover macOS and Linux. Use GitHub Actions to build versioned binaries from the locked dependencies. During private preview, test them as private workflow artifacts. Once a release is approved, distribute the verified archives and SHA-256 checksums through GitHub Releases. Keep [installation from source](cli/README.md#install) available.

Prebuilt binaries remove the need to compile BorrowMap itself. Analyzing a project still requires Cargo, Rust and any build tools that project needs.

### Acceptance checks

- [ ] Document supported OS and CPU combinations. Package `cargo-borrowmap.exe` on Windows and `cargo-borrowmap` on macOS and Linux.
- [ ] Document download, checksum verification, user-level installation, upgrade and removal. Include Git Bash and PowerShell commands and guidance for the Windows `dlltool.exe` error.
- [ ] On Windows with Cargo available and `dlltool.exe` absent from `PATH`, install the archive and run `cargo borrowmap --version` and `cargo help borrowmap` without changing the default Rust toolchain.
- [ ] On each supported platform, verify the downloaded archive and run it outside the source checkout. In a working Rust environment, reproduce `E0382` in [greeting](cli/README.md#repair-a-moved-string), apply the borrowing fix, run the program and undo the edit.

## BM-002 · Offer package manager installs

**Proposed · Low · Revisit after BM-001**

Once the archives and update process are reliable, assess demand for WinGet, Scoop and Homebrew. Verified downloads would cover the immediate installation need. Each additional channel needs ongoing maintenance.

- [ ] For each adopted channel, verify that install, upgrade and removal work on a clean machine and that Cargo finds the expected version.

## BM-003 · Make terminal warnings clear without opening the guide

**Open · Medium** — Keep results easy to scan. When a fix needs review, use one short line to explain what could change. Put details in `show` and define the status labels in CLI help.

- [ ] In [greeting](cli/README.md#repair-a-moved-string), a user can tell from the terminal alone that fix 3 compiles but prints “done” before “logging”.

## BM-004 · Make terminal review interactive

**Open · High · Recommended before public release**

Build BorrowMap’s optional interactive terminal interface in Rust **using [Ratatui](https://ratatui.rs/)**. Use Lazygit solely as a design reference for keyboard navigation, coordinated panes and contextual shortcuts. Do not copy its code, embed it, invoke its executable or depend on it. BorrowMap must work without Lazygit installed.

Use the same interactions across compiler diagnostics, audit findings and saved reports, from a single crate to a multi-package workspace. Drive every pane and action from the current report and BorrowMap’s existing checks. Never assume a particular project, filename, diagnostic, fix number or number of alternatives.

### Acceptance checks

- [ ] Navigate findings, source locations and alternatives entirely by keyboard. Show the focused pane, available actions and shortcuts. Pressing `Esc` returns to the previous view with the selection, filters and scroll position intact.
- [ ] Search and filter across crates and files. Selecting a finding or fix updates the relevant source, diff, risks and verification results together. On narrow terminals, let users switch panes without losing their place.
- [ ] Compare alternatives and explain relevant trade-offs such as changed execution order, possible allocations or public API impact. Explain why a change is review-only and what to do when no verified fix exists.
- [ ] Show the scope of compiler and test checks. Distinguish tests not requested, zero tests run, passing tests, pre-existing failures, new failures and incomplete verification.
- [ ] Verify the same workflows on unrelated single-crate and multi-crate projects, including clean reports, many findings and edits spanning files. Run with Lazygit absent. Preserve plain text, JSON and exit codes for scripts and CI.

## BM-005 · Open the saved report in the default browser

**Open · Medium**

In VS Code, Cmd-clicking the HTML path can open the report as source. Make `cargo borrowmap report` open the latest saved report directly in the system default browser. Keep `--open` for fresh analysis.

- [ ] From VS Code and Terminal, reopen the same report without rerunning checks or tests. If opening fails, print the path. If no report exists, suggest `cargo borrowmap --open`.
- [ ] For a misplaced `--report`, explain how to open the report and how to pin a fix with `--report ID`. Never suggest the rejected argument back to the user.

## BM-006 · Set up borrowmap.sh on Cloudflare

**Open · High · Recommended before public release**

`borrowmap.sh` is registered with Cloudflare. Give users one place to install BorrowMap without compiling it locally. Keep preview builds private until release.

- [ ] Configure hosting, DNS and HTTPS. Verify that `https://borrowmap.sh` loads and `www` redirects to it.
- [ ] Publish installation instructions at `/install` with links to the docs, Cargo instructions and verified binary downloads from BM-001.
- [ ] Serve inspectable `/install.sh` and `/install.ps1` scripts. Detect the OS and architecture, verify each download before installing, and test `cargo borrowmap --version` on clean macOS, Linux and Windows machines.

## BM-007 · Evaluate `clap` for the CLI

**Proposed · Medium**

BorrowMap defines argument parsing and help separately, which makes it easy for them to drift as commands grow. Explore using `clap` for parsing, validation and help, and `clap_complete` for Tab suggestions. Shell integration is still needed for `cargo borrowmap un` to complete to `undo`.

- [ ] Weigh clearer errors and simpler maintenance against build time and binary size. Preserve existing commands, Cargo flag forwarding after `--`, exit codes and scripts.

## BM-008 · Allow verified signature edits from `audit`

**Proposed · High · Recommended before public release**

In `serde_json`, changing the private method `f64_from_parts` from `&mut self` to `&self` compiled and 244 tests passed before and after the edit. BorrowMap still showed “Review only · r1” and “0 applicable”, leaving the developer to reproduce the patch manually.

- [ ] For private signatures, offer a numbered fix with a “Read first” warning when compilation and test verification pass. Support dry run, apply and undo. Require explicit confirmation for public API changes and warn about downstream callers outside the workspace.
- [ ] Block application on new test failures. Keep incomplete verification review-only. In the CLI and HTML report, explain the reason and the next step. Offer **Copy apply command** when eligible.
- [ ] Test a feature-gated method like `f64_from_parts` with and without `float_roundtrip`. Show which configurations were checked.

## BM-009 · Audit multiple Cargo configurations and rank findings by usefulness

**Proposed · High · Recommended before public release**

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

- [ ] A crate with complementary feature gates exposes both implementations across rows. An all-features run alone misses the negative branch. A third, unconditional finding appears once with evidence from both rows.
- [ ] Two unrelated methods with the same name stay separate. A pair of conditional implementations where only one permits shared access produces no unsafe combined recommendation.
- [ ] A mixed workspace exercises optional dependency forwarding, identical feature names in different members, a feature-gated binary, excluded packages and downstream callers. A failing consumer blocks the affected patch.
- [ ] A defaults-disabled library, incompatible feature pair, unavailable cross target and unresolved custom condition yield distinct, actionable results. Other valid rows finish.
- [ ] Two edits that pass separately but fail together never receive a combined apply command. A regression in a single configuration remains visible even when all other rows pass.
- [ ] A workspace with hundreds of unit, integration and documentation tests preserves per-row counts, exclusions, zero-test cases and existing failures. Without verification no project tests execute. With verification, a timeout or missing runner cannot appear as a pass.
- [ ] A no-op helper ranks below an actionable change. Moving a conversion into a callee produces no unsupported performance claim. Both findings remain inspectable.
- [ ] Repeating the same inputs produces the same plan and ordering. Enforce limits on a large feature graph, show omitted rows and prove that cancellation and stale reports cannot overwrite user work. Record cold and warm timings, compiler invocations, test passes and peak disk use against manual runs.
- [ ] Terminal, HTML and JSON agree on evidence, counts and eligibility. Cover `--plan`, mixed success, partial coverage and zero findings in CLI help, the guide and automated regression tests.
