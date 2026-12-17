# Terminal, storage and security review

Private preview · December 2026 · [Terminal walkthrough](Terminal.md) · [Local data and security](../SECURITY.md)

## Product decision

Keep the [compact Ratatui changes in PR #1](https://github.com/occarjlg6/borrowmap/pull/1). A clean check leads to **Audit working code**. On a failure, one selection drives the explanation, evidence and patch. The footer follows the focused pane. No additional panels stay open for documentation or cache policy.

| Need | First key | Next step |
| --- | --- | --- |
| Remember the keys | `?` | `Esc` returns to the review |
| Understand a decision | `H` | Read the matching topic or search with `/` |
| Inspect local disk use | `K` | `c` previews removal, `y` confirms, `Esc` cancels |

### What changed after review

Severity here reflects the consequence of a misleading decision or loss of local data.

| Priority | Finding | Correction and regression evidence |
| --- | --- | --- |
| High | A compiler pass with failing, incomplete or empty test evidence could look like a fully successful result. A partial audit could hide missing builds. | Put the limitation in the heading, exit summary and first relevant action. Test results or builds come before the next audit. [Result tests](../cli/src/tui/tests.rs) |
| High | Layout markers in a diff could turn real source text into a column boundary. A clipboard operation could transfer control characters that appeared escaped in the review. | Separate layout from content. Escape terminal and direction controls and check clipboard payloads in both viewers. Keep genuine patch line breaks and tabs. [Renderer](../cli/src/tui/draw.rs) · [Clipboard](../cli/src/tui/menu.rs) · [HTML tests](../cli/tests/view.cjs) |
| High | A private copy is easy to mistake for isolation from side effects. Long paths, saved scroll offsets and short terminals could move important warnings out of view. | Put the risk first. Keep the scope visible when changing test settings. Warn about combined checks and replacement of the undo record before listing files. Preserve explicit confirmation and exact IDs for higher-risk selections. [Prompt](../cli/src/tui/detail.rs) · [Apply](../cli/src/tui/job.rs) |
| High | Explicit Cargo configuration could override environment-only trial output paths. A reusable directory or stale inventory alone is insufficient authority for deletion. | Pin both Cargo output directories for trials. Verify the fixed scratch tree and lock before cleanup. Revalidate the inventory for a pending confirmation. [Storage tests](../cli/tests/storage.rs) |
| Medium | A review-only signature can compile and pass tests while another caller still depends on it. A disabled-looking action gives no route forward. | Keep the finding selectable. Show the inspection path and the trade-off in `H`. A review ID such as `r1` stays read-only. [Reader and return-state tests](../cli/src/tui/tests.rs) |
| Medium | Opening a guide could depend on an installation checkout, a running Cargo process or a browser. | Embed the crate guide and actual help pages. Keep the reader offline. Only `b` requests a script-free local page. [Guide](../cli/src/guide.rs) · [Installed terminal tests](../cli/tests/tui.py) |

![The guide explains why r1 is review only and gives the equivalent show command.](guide-review.png)

## Disk use in an existing project

An ordinary repeat check reused its build. Test artifacts accounted for most of the persistent growth on this project. The default **256 MiB per workspace** kept the dependencies in this run and left room to recompile test programs as needed. A project with a larger dependency set can use `--cache-mib 512` or a larger budget. For disposable work, `--low-storage` clears existing trials first, disables incremental trial builds and retains no scratch after a successful cleanup.

![The storage view measures 240 MiB of reclaimable scratch. The normal build, reports and undo are preserved.](cache-preview.png)

### Before and after

A release build of `05cd589` and the reviewed build ran in the same disposable checkout of `serde_json` 1.0.157 with its lockfile and cached dependencies. Each sequence began with an empty private cache. We also ran the new binary directly against the previous version’s retained tree before clearing it for the second sequence. The upgrade recognized the prior local receipt and brought the retained directory down to 235.0 MiB on its first check.

| Operation in order | Old directory (MiB) | New directory (MiB) | Old peak scratch (MiB) | New peak scratch (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Check | 28.7 | 28.7 | 27.8 | 27.8 |
| Repeat check | 28.7 | 28.7 | 27.8 | 27.8 |
| Verify tests | 454.4 | 235.0 | 449.5 | 449.5 |
| Repeat verification | 454.4 | 235.0 | 449.5 | 424.2 |
| Audit | 454.6 | 243.3 | 653.9 | 417.8 |
| Return to check | 454.5 | 243.2 | 455.4 | 246.3 |

Directory sizes use `du -sk target/borrowmap`, including the report and filesystem overhead. Peak samples cover unique logical file bytes inside scratch only. These measures differ. Short peaks can fall between samples. Each verification recorded 244 passed, zero failed and one ignored. Each audit found two items. After the last check, `clean --dry-run` and `clean` both reported 251,662,081 bytes. A second cleanup reported zero. The manifest, lockfile and latest JSON were byte-identical and `show` reopened the result. Repeating verification took 10.0 seconds before and 12.3 seconds after in this run. Rebuilding some artifacts costs time. These numbers come from one shared Linux host and do not predict performance on another machine.

### What the limit covers

- Only `target/borrowmap/scratch` is eligible. Reports, browser exports, views, receipts, the undo record, the ordinary build and Cargo’s shared registry are outside this budget. A machine with many workspaces can retain one cache per workspace.
- The limit applies between runs. A cold verification can temporarily need the same space as before. Below 512 MiB free, the tool warns when the filesystem reports capacity. It cannot reserve space or guarantee that a build will fit.
- Remove whole rebuildable incremental and secondary trial directories first, then recognized, self-contained test units. If necessary, discard the entire verified mirror. Never split an unknown compiler unit or share writable files with the user’s build.
- The TUI and CLI use the same inventory under the workspace lock. A stale confirmation fails. Unknown ownership, links outside the tree, reparse points, special files, detected mounts or busy locks stop cleanup. Old caches need a matching local report receipt. A moved or interrupted checkout can require manual inspection.
- A cooperating cancellation still runs retention. Forced termination, permission errors, concurrent changes and insufficient space can leave scratch behind. Reinspect with `K` or `cargo borrowmap cache status`. The [JSON contract](Protocol.md) distinguishes zero retained bytes from an unavailable measurement.

## Reproducible storage measurements

The [harness](../bench/production/README.md#measure-cache-retention) ran checks, tests, audits and sampled feature comparisons on a small library, a two-crate workspace and the real-world crate above. Each cell below follows **cold / warm / low storage** order. The first two share one private cache. Low storage starts empty. Compiler calls count actual rustc invocations with Rust inputs. Times include Cargo, compiler, trials and the sampling process. Timings are illustrative and can include competing work on the host.

| Project and job | Peak MiB | Kept MiB | Compiler calls | Seconds |
| --- | ---: | ---: | ---: | ---: |
| Library · check | 4.4 / 4.4 / 4.3 | 4.4 / 4.4 / 0 | 2 / 1 / 2 | 0.91 / 0.18 / 0.33 |
| Library · tests | 12.1 / 12.2 / 11.3 | 12.1 / 12.1 / 0 | 4 / 3 / 4 | 0.72 / 0.46 / 0.98 |
| Library · audit | 5.0 / 5.0 / 4.3 | 4.4 / 4.4 / 0 | 4 / 3 / 4 | 0.48 / 0.34 / 0.50 |
| Library · matrix | 9.4 / 9.4 / 8.6 | 8.8 / 8.8 / 0 | 9 / 7 / 9 | 1.49 / 0.69 / 0.79 |
| Workspace · check | 4.5 / 4.5 / 4.3 | 4.5 / 4.5 / 0 | 3 / 0 / 3 | 0.48 / 0.33 / 0.31 |
| Workspace · tests | 31.3 / 31.3 / 29.3 | 31.3 / 31.3 / 0 | 8 / 0 / 8 | 0.76 / 0.33 / 1.06 |
| Workspace · audit | 5.1 / 5.1 / 4.3 | 4.5 / 4.5 / 0 | 8 / 7 / 8 | 0.65 / 0.59 / 0.73 |
| Workspace · matrix | 9.6 / 9.6 / 8.6 | 9.0 / 9.0 / 0 | 23 / 21 / 23 | 3.81 / 5.36 / 4.29 |
| `serde_json` · check | 27.8 / 27.8 / 19.0 | 27.8 / 27.8 / 0 | 8 / 0 / 8 | 2.92 / 0.13 / 4.40 |
| `serde_json` · tests | 449.5 / 424.2 / 366.3 | 231.8 / 231.8 / 0 | 71 / 8 / 71 | 42.97 / 19.04 / 37.59 |
| `serde_json` · audit | 217.6 / 235.2 / 19.1 | 27.8 / 27.8 / 0 | 84 / 77 / 84 | 36.25 / 26.52 / 61.59 |
| `serde_json` · matrix | 322.0 / 334.3 / 38.9 | 69.1 / 69.1 / 0 | 302 / 287 / 302 | 111.20 / 120.96 / 302.04 |

The harness checked the observed findings, permissions, verification summaries and matrix statuses across profiles. It compared retained bytes to a separate filesystem walk. Low storage kept zero scratch in all twelve scenarios. Audit trials can repeat many compilations. The large feature comparison used a 900-second budget. A slower machine or a shorter budget can yield partial evidence.

## Security scope and release gates

The review covered the redesign, terminal input, clipboard export, local browser launch, evidence and risk labels, scratch ownership, trial output paths, cleanup, saved snapshots, apply and undo. The [threat model](../SECURITY.md) still requires trusted workspaces and operating-system tools. Cargo build scripts, procedural macros and tests can run with your account’s privileges. Copies protect the source being tried. They do not confine arbitrary code. An account with write access can also forge local state or race filesystem checks.

The reader never interpolates project content, a path, a report ID or a search query into the browser guide. Its static links point only to local sections. The OS launcher receives one absolute file path. Failure leaves the terminal usable. Exporting an analysis report is separate and can include private project data.

| Check | Evidence |
| --- | --- |
| Locked build | Formatting and Clippy passed with warnings denied. Rustdoc built with warnings denied. All targets compiled on Rust 1.89.0 and the Linux stable toolchain. The five storage tests and three guide tests also ran on 1.89.0. |
| Regression suite | 221 tests passed in the checkout and again from the extracted Cargo package, including 44 Rustdoc examples. The installed-binary replay exercised 44 guide cases, including the multi-crate examples omitted from standalone Rustdoc tests. |
| Compiler input | Ran the separate diagnostic reader check against 871 programs in the Rust `borrowck` and `nll` corpus, on stable and beta. This samples emitted diagnostics. It does not execute the programs. |
| Terminal | Real Linux pseudo-terminals covered input, paste, selection, scrolled panes, filters, marks, stale receipts, cancellations and restoration after a deliberate render panic. A separate 10,000-finding benchmark exercised navigation, search and sorting. |
| Integrated terminal | In Code OSS 1.151.0 on Linux via code-server, selected the shared-access suggestion in the audit exercise, opened `H`, searched for `--low-storage`, returned with `Esc`, opened `K`, previewed cleanup and canceled back to the same selection. |
| Local help | Ran an installed binary outside the source checkout. A stub detected any attempt to run Cargo. Browser launch failure left the guide usable. Chromium loaded all 94 topics from the offline page without network requests at six widths in both themes. |
| HTML report | Offline Chromium passed eight widths in both themes, keyboard navigation, clipboard checks and untrusted-text cases. |
| Realistic work | All 63 safety cases passed. A 12-crate workspace matched Cargo’s 48 test targets. A separate 20-diagnostic fixture rejected a failing reorder and exercised two edits and undo. The Tokio and SQLite fixture covered retries, rollback and recovery. |
| Dependencies | `cargo audit` checked 126 locked packages against 1,659 RustSec advisories at `79da0be` on 17 December 2026. No known advisory matched. This is a point-in-time database check. |

### Still to verify before public rollout

- The Windows GNU, Windows MSVC and Apple Silicon macOS builds passed cross-compilation checks. Run the [native verification workflow](../.github/workflows/verify.yml) and test desktop VS Code and standalone terminals on those systems. Check OS browser handoff, shortcuts, links, cancellation and Windows junctions.
- Low-space thresholds and the warning path were exercised with simulated capacity readings. Validate a real near-full disposable volume and interruption during disk exhaustion. Check artifact layouts on each supported toolchain.
- Keep the private preview gate. Observe developers choosing a fix, recognizing review-only evidence and finding help without hints. Automated input tests cannot establish human comprehension or a productivity multiplier.
