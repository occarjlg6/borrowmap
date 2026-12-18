# BorrowMap 0.5 · Production readiness review

**Decision · Continue the private preview.** The two-pane terminal is ready for hands-on use. The public release still needs desktop usability checks, distribution clearance and signed builds. No public installer, registry release or domain change is part of this work.

[Try it](Terminal.md) · [CLI reference](../cli/README.md) · [Backlog and acceptance checks](../todo.md) · [Safety boundaries](../SECURITY.md)

## What changed for a Rust developer

In **Check**, start with the compiler's explanation. In **Audit**, start with the proposed change. Choose one item in Findings, then press Enter to inspect it. The Inspector switches between source and patch without opening a second copy of either. Esc takes you back. Shortcuts and the full manual are available with `L` and `H`.

The captures below use the same 108 × 28 terminal size, program and feature selection in each pair. They replay terminal output from the installed program in xterm.js. The baseline is [873201c](https://github.com/occarjlg6/borrowmap/commit/873201cad71c9262af495256838bfec5db348390). This is a comparison of rendered states. It does not measure how quickly people learn the interface.

### Audit · One private signature

| Before | After |
| --- | --- |
| [![The earlier layout repeats the method across three panes.](review/before-audit.png)](review/before-audit.png) | [![One selection names the exact change. The Inspector shows a manual review reason and a diff.](review/after-audit.png)](review/after-audit.png) |

The name `f64_from_parts` appears twice, down from four occurrences. One is the finding and the other is actual code. Pane numbers no longer look like issue counts. The footer offers evidence and copy for this suggestion. Pressing `a` keeps the patch open and writes nothing.

### Check · Several alternatives

| Before | After |
| --- | --- |
| [![A separate list of fixes, a finding and a patch compete for the same space.](review/before-check.png)](review/before-check.png) | [![The selected choice stays above the annotated source.](review/after-check.png)](review/after-check.png) |

The cause, move and failing use are visible together. **Choice 1/4** is a position. **#1** identifies a numbered change. A rejected candidate remains inspectable. Switching choices updates the code, trade-off, evidence and action target together. Compare two alternatives with `d`.

| 44 × 11 · one pane | 97 × 22 · no color |
| --- | --- |
| [![The changed lines, reason and way back fit at minimum size.](review/ui-short-audit.png)](review/ui-short-audit.png) | [![A conversion in a long expression is visible without horizontal scrolling.](review/ui-nocolor.png)](review/ui-nocolor.png) |

At 78 columns and above, Findings and Inspector can share the screen. At smaller sizes only the focused view appears. Below 44 × 11 the program offers plain mode. During review, both versions of a long expression initially ended at the same ellipsis. Source and diff now wrap by default. Jumping between changes counts wrapped rows, and horizontal scrolling remains available.

### Starting another audit

| Choose once or remember this action | Follow live progress |
| --- | --- |
| [![Press y once or Shift+Y to remember Audit here.](review/ui-remember.png)](review/ui-remember.png) | [![The previous result stays visible as 32 of 120 patches finish. Ctrl+C cancels.](review/ui-progress.png)](review/ui-progress.png) |

Both captures use the same generated project at 94 × 20. The header identifies the last result while a new job runs. The footer reports completed work and elapsed time. This run grouped trials, so a time estimate would be unreliable.

## Scope and decisions

| Item | Outcome in this preview | Evidence |
| --- | --- | --- |
| BM-001 | Verify a native ZIP and install it outside the checkout. Keep source installs available. | [Packaging check](../.github/scripts/preview.py) · [User instructions](Private-preview.md) |
| BM-002 | Evaluated WinGet, Scoop and Homebrew. Defer adoption until immutable public artifacts exist. Use separate version directories for local upgrades and rollback. | [Channel criteria](../distribution/README.md) |
| BM-003 | Separate permission, compiler proof and test status. Give the immediate consequence in one short warning. | [Shared action rules](../cli/src/actions.rs) |
| BM-004 | Ratatui remains the primary interactive client. Plain, JSON and optional offline HTML remain available. | [Terminal workflow](Terminal.md) · [Real PTY tests](../cli/tests/tui.py) |
| BM-005 | Reopen a saved report in the desktop browser, fall back to its path and keep explicit HTML export. | [Export and opener tests](../cli/tests/tui.py) |
| BM-006 | Stage Pages files and local installers. Require a pinned archive, revision and binary digest. Public mode rejects private archives. | [Generator](../distribution/prepare.py) · [Tests](../distribution/test_prepare.py) |
| BM-007 | Keep one command vocabulary and Cargo-aware Bash and Zsh completions. A parser switch alone cannot install a shell hook. | [Command table](../cli/src/args/spec.rs) · [Real Tab events](../bench/production/completions.py) · [Earlier evaluation](Review-0.5.md) |
| BM-008 | Keep signature audit patches available to preview and copy. Withhold apply numbers because successful compilation and tests can miss a behavior change. | [Executable counterexample](../cli/tests/audit.rs) |
| BM-009 | Estimate test costs before building, distinguish sites from attempts, rank usefulness separately, and keep individual build outcomes. Multi-build reports stay read-only. | [Plan and limits](../cli/tests/matrix.rs) · [Cross-crate check](../bench/production/matrix.py) |
| BM-010 | Reuse eligible existing builds, keep fresh checks private and retain the configurable scratch budget. | [Storage guide](../cli/README.md#manage-disk-use) · [Measurements](../bench/production/storage.py) |
| BM-011 | Keep the offline contextual manual, including Cargo help, one key away. | [Guide](../cli/src/tui/guide.rs) |
| BM-012 | Preview and remove verified BorrowMap files from the checkout. Preserve source, unrelated files and ordinary builds. Explicitly protect undo. | [Ownership checks](../cli/src/workspace/scratch/purge.rs) · [Tests](../cli/tests/storage.rs) |
| BM-013 | Shift+Y remembers a single live action in its workspace and build scope. `R` resets it. | [Scope](../cli/src/tui/consent.rs) · [Storage](../cli/src/apply/consent.rs) |
| BM-014 | Titles name panes. Counts, choice positions, apply numbers and review IDs have separate meanings. | [Inspector](../cli/src/tui/draw/review.rs) |
| BM-015 | Select the whole finding. Name the exact change, such as `Replace &mut self with &self`. | [Layout tests](../cli/src/tui/tests.rs) |
| BM-016 | Add letter alternatives for punctuation, including split view, jump, search and help. Keep the earlier shortcuts. | [Input](../cli/src/tui/input.rs) |
| BM-017 | Use `f` for fields and values with counts, `F` for a query, and Esc to restore. Match all fix conditions against one candidate. | [Filters](../cli/src/filter.rs) · [Walkthrough](Terminal.md#work-through-a-larger-report) |
| BM-018 | Use the same eligibility decision for hints and actions. Keep a manual suggestion inspectable without a blocking error dialog. Show the scope of marked changes. | [Review state](../cli/src/tui/state.rs) |
| BM-019 | Reuse the footer for progress. Count completed work when possible. Show elapsed time when a projection would mislead. | [Stage tracking](../cli/src/runner/stage.rs) · [Display](../cli/src/tui/draw/progress.rs) |
| BM-020 | Combine source, choices and patch in one Inspector. Keep context, compare, split, zoom and the original diagnostic on demand. | [Rendering](../cli/src/tui/draw/review.rs) · [Session tests](../cli/tests/tui.py) |
| BM-021 | Enter is the one way forward. The full-screen review tests each fix by default, with `--no-tests` and `t` to opt out, and explains each fix in plain words. Text, JSON and HTML keep `--verify-tests`. | [Session tests](../cli/tests/tui.py) · [Screen tests](../cli/src/tui/tests.rs) |

## Findings that affected correctness or safety

| Priority | Finding | Change and verification |
| --- | --- | --- |
| High | After a terminal disconnect, the old process kept running and ignored termination in a Linux replay. On macOS a closed terminal can still answer `isatty`. | [The input loop](../cli/src/tui.rs) checks for a hangup while the input reader waits. Workers cancel and join. [Terminal tests](../cli/tests/tui.py) close the master, check exit 130 and check exact settings after normal exit, termination and a simulated panic. |
| High | A remembered choice could be mistaken for approval to run tests, edit files or run another project's code. | Bind the choice to one action, directory identity, command and build inputs. Prompt again when scope changes. Saved reports, writes, undo and cleanup stay outside the mechanism. Check, Audit and Watch are independent. Since [BM-021](../todo.md) the full-screen review runs tests by default, so a remembered switch starts with the tests setting shown in the header. `--no-tests` or `t` turns them off, and a check started by Watch never runs them. |
| High | Treating everything under a familiar directory name as disposable can discard user files or the last undo. | Verify the lock, local receipt, file hashes, directory identity and private scratch inventory. Refuse unknown or altered output, links and unsafe storage. `clean --all` stops on pending undo. `--forget-undo` is a separate decision. Tests compare checkout contents before and after cleanup. |
| High | One passing feature selection can conceal a failing consumer. Passing tests alone can also miss a different method being called. | Keep per-build evidence, baseline and new failures separate. [Changing the receiver can change the result from 1 to 2](Review-0.5.md#why-signature-audits-stay-read-only). Signature audits and matrix suggestions have no apply command. |
| High | A refresh, a filter or another terminal can change what a visible number refers to. | Revalidate patch identity at preview and commitment. Exercise hidden marks, snapshot replacement, overlapping edits, stale reports and a save during cancellation of the second build. |
| Medium | Two separate benchmark workspaces pinned dependencies with RustSec advisories. These crates are outside the CLI build. | [Update both fixtures](https://github.com/occarjlg6/borrowmap/commit/c63c7fcfb5f4a6476bdc34178c9b9ecf2d5976d0) to Tokio 1.54.2. Use rusqlite 0.44.0 and libsqlite3-sys 0.41.0 for bundled SQLite. Recheck the async and database scenarios and all lockfiles. |
| Medium | Several checks could repeat expensive parsing on the same large file. | [Cache two immutable inputs per investigation](../cli/src/lab/syntax.rs), up to 512 KiB each, and [skip unrelated blocks](../cli/src/lab/local.rs). Compare the entire diagnostic array with the baseline. |
| Medium | The footer could offer an unavailable action or repeat a warning. Counts could look like commands. | Render the actual action and a single concise reason. For progress, estimate only a patch stage with four comparable individual durations. Suppress the estimate after a batch or a stall. |

**Trust boundary.** BorrowMap is a local development tool. A private trial directory protects the normal edit workflow. Cargo still runs with your account's permissions. A build script, procedural macro or test may write elsewhere or contact a service. Use a trusted project. Treat full reports, cached source, recovery records and copied patches as private. See [security and local data](../SECURITY.md).

The cleanup guarantee covers verified BorrowMap outputs inside the checkout. Existing Cargo builds, Cargo's registry, user preferences, external directories and arbitrary files made by a project's own code are outside it. Use `cargo borrowmap clean --all --dry-run` first. A concurrent hostile process with the same account can still race filesystem operations.

## Verification evidence

Measurements below are local samples on Linux x86-64 with Rust 1.100.1, a release executable and cached dependencies. Workload, compiler, machine load and filesystem affect timings. The [reproduction guide](../bench/production/README.md) contains the commands. No remote service or production database was used.

### Workspace and feature coverage

- In the 12-crate, 62-file [workspace check](../bench/production/verify.py), the intended repair passed 568 tests with three ignored across 48 targets. A different patch invalidated a downstream `compile_fail` doctest. Reordering work broke 18 unit tests, two integration tests and two doctests. The check also exercises an affected-package selection, a feature mismatch, application and undo.
- [Two independent Cargo runs](../bench/production/matrix.py) agreed with the matrix on 569 passing tests across 48 targets and 570 across 49. An edit that compiled in both failed a unit test only in the second build. After excluding a package, both rows preserved one pre-existing failure, with 517 and 518 passes respectively. The excluded test never created its marker. Targets with zero tests stayed visible.
- A 300-feature test checked the run cap and bounded omitted-row preview. Tests cover inactive and mutually exclusive variants, forwarded dependency features, unknown conditions, unavailable targets, missing runners and timeouts. Plans are provisional. A comparison samples configurations and cannot establish that every possible combination works.
- The [Tokio and SQLite exercise](../bench/production/ledger.py) uses a local mock service. It verifies a failed first attempt, successful retry, database commit, rollback on exhaustion and exact undo. The [triage exercise](../bench/production/triage.py) checks 20 diagnostics in one workspace.

### Comparing separate audits with a matrix

These are paired runs of the small generated workspace in `storage.py --compare-matrix`. The script compares active features, patches, compiler results and test summaries. Each measurement ran four test commands. The benefit here is one comparison with evidence for both builds. There was no measured speed advantage.

| Execution | Cold | Warm | Compiler calls, cold / warm | Sampled peak MiB, cold / warm |
| --- | ---: | ---: | ---: | ---: |
| Two separate verified audits | 2.935 s | 2.599 s | 36 / 34 | 63.4 / 67.7 |
| One two-build matrix | 3.252 s | 2.716 s | 36 / 34 | 67.7 / 67.7 |


### Responsiveness

The [Watch benchmark](../bench/production/watch.py) alternated the baseline and the new release build on separate, identical checkouts. One source file produced 500 E0502 diagnostics. `--max-family 0 --offline` isolates collecting and explaining errors by disabling repair trials. Every parsed `cases` array matched across all eight runs.

| Executable | First check | Three warm checks | Warm median |
| --- | ---: | --- | ---: |
| `873201c` | 9.984 s | 8.667, 8.914, 8.546 s | 8.667 s |
| `e56b9de` | 0.500 s | 0.522, 0.669, 0.490 s | 0.522 s |

In a separate interactive run, the 1,264,954-byte report first appeared after 0.526 s. During a refresh, the slowest of 16 key-to-terminal-output samples took 3.81 ms. That excludes the terminal emulator's display time. After 16 rapid saves, the complete latest result appeared within 1.122 s. Cancellation took 21 ms and preserved the previous report byte for byte. Peak resident memory for the observed process was 69,504 KiB. Cargo's child processes have separate memory costs.

The release-mode `review_latency` test used the same synthetic 40,602,727-byte report with 10,000 findings, 40 packages and 1,200 targets. The table shows the 95th percentile per interaction, in milliseconds.

| Executable | Move | Filter | Compare | Sort |
| --- | ---: | ---: | ---: | ---: |
| `873201c` | 0.383 | 6.387 | 0.814 | 24.814 |
| `e56b9de` | 0.299 | 3.883 | 0.416 | 18.287 |

The first review frame took 0.378 ms after parsing and indexing. Peak resident memory for the benchmark process was 300,116 KiB, compared with 300,296 KiB before. The Linux release executable grew from 11,063,032 to 11,358,984 bytes (2.7%). These observations cover repeated diagnostics and a large saved result. A full project audit often spends most of its time building candidate changes.

### Cost of checking alternatives

The [paired benchmark](../bench/scale/README.md) touched the failing source before each command. Each row uses 20 warm pairs on the Git-installed executable. Cargo checks the broken input once. BorrowMap also checks proposed changes and saves the evidence. Previewing a saved choice with `show 1` made zero compiler calls in all 120 trials.

| Workload | Cargo median | BorrowMap median | BorrowMap p95 | Preview median |
| --- | ---: | ---: | ---: | ---: |
| Two-crate store | 51 ms | 405 ms | 644 ms | 2.30 ms |
| Six moves and a type error | 67 ms | 252 ms | 342 ms | 2.60 ms |
| Store with ten more consumers | 51 ms | 539 ms | 627 ms | 3.60 ms |
| JSON and syntax tree | 76 ms | 547 ms | 745 ms | 2.30 ms |
| Tokio and Serde | 81 ms | 603 ms | 779 ms | 2.55 ms |
| Published `tokio-util` 0.7.20 | 269 ms | 1,046 ms | 1,258 ms | 7.65 ms |

The last exercise verifies the package archive checksum and introduces one move error in a disposable copy. Applying the first numbered repair restored the original package inputs and a subsequent Cargo check passed. It establishes that one specific repair worked on a real crate. It cannot predict the repair rate on other projects.

### Retained storage

The [storage harness](../bench/production/storage.py) ran offline in a fresh copy of `serde_json` 1.0.157. Each cell lists **cold / warm / low storage**. Cold and warm had a 256 MiB retention budget. Each low-storage run started from an empty scratch directory. A compiler call is one Rust input through a counting wrapper. An audit can compile the same crate many times.

| Job | Elapsed seconds | Compiler calls | Peak scratch MiB | Retained scratch MiB |
| --- | ---: | ---: | ---: | ---: |
| Check | 3.373 / 0.129 / 3.810 | 8 / 0 / 8 | 27.8 / 27.8 / 19.0 | 27.8 / 27.8 / 0 |
| Check with tests | 23.629 / 8.750 / 20.854 | 71 / 8 / 71 | 449.5 / 424.2 / 340.2 | 231.8 / 231.8 / 0 |
| Audit | 24.961 / 22.292 / 48.162 | 84 / 77 / 84 | 251.0 / 259.6 / 19.1 | 27.8 / 27.8 / 0 |
| Audit with up to three builds | 97.429 / 89.677 / 197.249 | 302 / 287 / 302 | 335.2 / 346.5 / 38.9 | 69.1 / 69.1 / 0 |

**Use the normal cache for repeat reviews.** The warm check needed no compiler calls. Low storage freed all scratch after each job, at a substantial time cost for both audits. Each profile agreed on the results, including 244 tests passed, one ignored, two findings in Audit and five across the sampled configurations.

Peak size samples unique logical file bytes about every 50 ms. Short spikes can be missed. The numbers exclude ordinary Cargo outputs, the Cargo registry, reports, undo data and filesystem overhead. A retention budget does not bound active disk use. Results also agreed on the generated library and two-crate workspace across 24 runs.

The [short-write test](../bench/production/short_writes.py) exercised two Linux failure modes. First, the kernel enforced a file-size limit on individual children (`EFBIG`). Then a private 16 MiB tmpfs ran out of space (`ENOSPC`). HTML replacement had one block free, Apply had zero or two and Undo had zero or one. Every refusal returned status 2 and left all file contents byte-identical. Apply, Undo and full cleanup succeeded once space was available. The memory filesystem does not model every failure mode of physical storage.

### Verification checklist

- **Rust** · The locked offline suite on Linux passed 251 tests, including 44 doctests. A nested subprocess is counted once. Of six ignored cases, three are examples left out of ordinary doctests. The panic probe, interactive benchmark and external compiler corpus ran separately. Formatting, Clippy with warnings denied, Rustdoc with warnings denied, a Rust 1.89 all-target check and the packaged crate build passed. Package verification still warns about the absent license. Publishing remains disabled.
- **Command and report behavior** · All 44 [guide examples](../cli/tests/guide.py) and 63 [safety cases](../bench/safety/run.py) passed. JSON schema checks covered repairs, recovery, unrelated errors, coverage, audit and matrix reports. The [browser suite](../cli/tests/view.cjs) exercised eight widths, both themes, keyboard use, clipboard handling and untrusted report content. The managed local browser used in-memory HTML.
- **Terminal** · Fourteen [pseudo-terminal scenarios](../cli/tests/tui.py) covered review, resizing, filters, stale reports, guide access, cache cleanup, coalesced saves, cancellation, interrupted refresh, panic handling, multi-file undo, stored choices and disconnects. Separate tests checked progress reporting and noninteractive output.
- **Compiler reader** · The [reader harness](../cli/tests/rustc-ui.mjs) used 871 borrow-checker and lifetime programs at [Rust revision 20ddd01](https://github.com/rust-lang/rust/tree/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/tests/ui) with stable 1.100.1 and beta 1.101.0-beta.6. On each compiler, 1,351 of 1,555 ownership diagnostics had multiple locations. Another 139 had a separate suggestion span. This gives 95.8% with additional navigation in this sample. It says nothing about whether an edit is available or correct.
- **Dependencies** · With [1,659 advisories at 79da0be](https://github.com/RustSec/advisory-db/commit/79da0be5562ad9d0ef2455b2ec0144c376375db4), cargo-audit 0.23.0 initially flagged [bundled SQLite](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) and [Tokio](https://rustsec.org/advisories/RUSTSEC-2026-0386.html) in the benchmarks. The SQLite example creates an in-memory database. The async examples use channels and locks. The advisory matches alone do not establish that those paths were affected. After the updates, all five tracked lockfiles returned zero vulnerabilities and zero warnings with no ignores. The CLI's 126 locked packages were clear in both scans. Repeat at release time.
- **Updated fixtures** · The ledger workspace passed with its default and full feature sets. The two retry variants and all three lock cases passed their repair and recovery exercises. The ledger and Tokio/Serde workspaces also ran on Rust 1.89.
- **Shell completion** · With the [adapter enabled](../cli/README.md#shell-completion), real Tab keystrokes completed all eight examples in clean Bash and Zsh sessions on Linux. This included `cargo borrowmap un` → `cargo borrowmap undo`. The harness checks the accepted words with a shell function so destructive commands cannot run.

### Installation and platform evidence

The [manual native run](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979) builds [00562ea](https://github.com/occarjlg6/borrowmap/commit/00562ea4df50b6a6032e2221d5e5735769e453db). That revision includes the CLI, installers, bundled guide, archive scripts and benchmark dependency updates. The interactive shell and full-volume checks and this documentation were verified separately. The CLI and packaging inputs stayed unchanged.

A fresh Linux clone of [8ae5b2d](https://github.com/occarjlg6/borrowmap/commit/8ae5b2dcb81580fbae2c268d7950ad3a3b243e8a) installed offline from `cli` with `--locked` and a separate Cargo installation root. From outside the repository, `cargo help borrowmap` worked. In the tutorial's `greeting` project, the borrowing fix preview left the file unchanged. Apply made the program print `logging: Ada` followed by `done: Ada`. Full cleanup refused to discard the pending undo. Undo recovered the original source bytes. Cleanup then removed the BorrowMap directory and preserved the Cargo executable.

The Cargo package contained 93 files. I extracted the `.crate` into a fresh directory, ran its offline tests and built its release executable there. All 251 tests passed with the same six ignored cases as in the checkout. The packaged executable and packaged tutorial also passed all 44 exercises. The [optional handbook](Documentation.md#build-the-optional-offline-handbook) passed browser checks at five widths, including 44 report examples, 45 practice downloads, search and comparison.

All three native jobs passed. Each exercised the 44 practice projects and 63 safety cases. The [packaging check](../.github/scripts/preview.py) used a temporary installation outside the checkout, rejected a changed archive and refused to overwrite an existing binary. The installed command handled version, Cargo help, E0382, preview, apply, program execution, exact undo and cleanup while preserving the normal Cargo build.

| Native job | Additional coverage | Dependency notices | Inner ZIP SHA-256 prefix |
| --- | --- | ---: | --- |
| [Linux x86-64](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081503) | Offline file in Chromium, Rust 1.89, package, pseudo-terminal and SQLite | 98 | `66daa0726522f8f5` |
| [Apple Silicon macOS](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081356) | Terminal restoration, disconnect and multi-crate verification | 101 | `542d4202d82aca95` |
| [Windows x64 MSVC](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081312) | Directory junctions and PowerShell installation with `dlltool.exe` absent from `PATH` | 105 | `5cb418d2cc4c76e6` |

I downloaded the three private artifacts, checked each outer SHA-256 against GitHub's digest and compared the inner ZIP with both the checksum file and the full hash in its build log. I also checked the revision, host, executable hash, guide, security document and notice inventory. Use the [full digest from the intended build](Private-preview.md#using-a-private-native-archive-when-available) when installing. The prefixes here identify the builds only. The workflow retains private downloads for 14 days.

I generated one local installer kit from all three downloads and installed the downloaded Linux archive in another temporary home. The repair and recovery exercise, Bash and Zsh completion checks and Linux full-volume tests passed again. The other two binaries ran on their respective native runners before upload.

The native runs uncovered missing workspace license files for four Apple dependencies and a Windows test that compared in-memory paths before ZIP finalization. The [notice policy](../distribution/README.md) now pins and checks the upstream license. The test reopens the archive and inspects the serialized paths. The Windows result covers installation of the MSVC executable. A user's own GNU-target project still needs its normal build tools.

## Remaining release checks

1. **Desktop use.** Recheck the operating system's default-browser handoff from VS Code and standalone terminals on macOS and Windows. Verify real US, Spanish and AltGr keyboard layouts, narrow splits, no-color use, suspend and restoration. Repeat the full-volume test on disposable Windows and macOS volumes. A passing native command-line job does not exercise a desktop session.
2. **Usability.** Run the [field study](Field-study.md) with Rust developers on unfamiliar projects. Record whether they can select the correct change, explain its scope, recognize absent tests, go back and recover. The screenshots and automated checks are evidence of behavior only.
3. **Edit policy.** Keep signature audits and multi-build suggestions read-only. A future write path needs evidence about method selection, downstream callers, combined edits, failure handling and recovery. Leave unsupported cases inspectable.
4. **Distribution.** Keep `publish = false`. Before any public build, decide the license and distribution terms, review dependency notices and the [Apple SDK caveat](../distribution/README.md), sign the packages, address platform notarization and retest from a clean account. Public releases, Cloudflare, DNS and package managers remain separate owner decisions. The offline installer kit is ready for private testing.
