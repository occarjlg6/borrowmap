# BorrowMap 0.4 · Independent review and verification

**Decision for the private preview, 15 December 2026.** Use this build to compare plausible edits, particularly when a borrow crosses a function or crate boundary. Require a human decision on API changes, order of effects and resource lifetimes. Keep the tool private. Neither a compiler check nor a green example suite establishes that an edit preserves intent in a production application.

[Try the CLI](../cli/README.md) · [Test selection](../cli/README.md#decide-which-tests-can-run) · [Undo](../cli/README.md#undo-an-apply) · [Reproduce the three workspace scenarios](../bench/production/README.md) · [Protocol](Protocol.md)

## What changed for a developer

In the [stockroom workspace](../cli/README.md#follow-a-borrow-across-crates), a plain check can pass with the broken feature disabled. BorrowMap now shows the selected packages, omitted members and inactive features. The included root manifest names the wider selection `ci`. Run these commands separately in that directory.

```sh
cargo help borrowmap
cargo borrowmap --profile ci --verify-tests --open
cargo borrowmap show 1 2
cargo borrowmap show r1
```

The `stockroom` report distinguishes two easily confused results. Choice 1 names `checkout` as tested only after the edit because the original checkout could not compile. Choice 2 edits `stock`. Cargo ran two passing tests in `checkout` and `worker` and no cases in `stock`. The report names those packages separately. A narrower check that does not select `stock` for testing withholds the signature change.

Read the IDs from the current report. A number identifies a checked alternative. `r1` is a review-only diff. In this example the order change compiles, but it treats a first delivery as a repeat. The function returns `received PEN` instead of `received PEN-04`. Its failing test removes the apply number. Copy the full `apply` command containing `--report` from the report you reviewed. Afterward, `cargo borrowmap undo --dry-run` previews the reverse edit and `cargo borrowmap undo` can restore the files. A second apply replaces the one recovery slot.

The wider test run is explicit. A [Cargo alias](../cli/README.md#save-a-workspace-selection) such as `cargo bm-check` can combine the profile, report and tests. A profile alone cannot execute tests or change source. A Cargo command can still run build scripts and procedural macros. Tests can contact real services on every trial. Read [the local trust policy](../SECURITY.md) before enabling them.

## Checks on the submitted build

[Commit 25cbf57](https://github.com/occarjlg6/borrowmap/commit/25cbf57c393d4a20d2d313728fe699e5667d0038) · [Three-platform workflow](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658) · [Replay the archived scores](../bench/results/0.4.0/README.md) · [Evaluation thresholds](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/bench/evaluate.py)

**21 of 23 technical targets met.** The private build passed the native verification jobs on Linux, macOS and Windows. The separate evaluation measures the quality and cost of recommended edits. The two checks answer different questions.

- **Cost on difficult examples** · On the protected hard examples, the first edit met reference cost for 4 of 12. At least 5 of 12 are needed to meet the 40% threshold.
- **Distinct repairs within cost** · On the 20 project-change examples, 16 passed the behavioral contract. Only 7 also differed from a compiler suggestion and met reference cost. The threshold is 9.

<details>
<summary>See all 23 technical targets and measurements</summary>

| Status | Measurement | Observed | Threshold |
| --- | --- | --- | --- |
| **Missed** | Hard sample within reference cost | 4/12 (33.3%) | At least 40% |
| **Missed** | Passed with a distinct edit within cost | 7/20 | At least 9 of 20 |
| Met | Everyday diagnostics read | 246/246 (100.0%) | All diagnostics |
| Met | Everyday changes with an offer | 212/224 (94.6%) | At least 90% |
| Met | Everyday first edits within reference cost | 210/224 (93.8%) | At least 85% |
| Met | Added a copy where the reference did not | 0/224 (0.0%) | At most 5% |
| Met | Median additional wait | 1.605 s | At most 2 s |
| Met | Hard sample read separately and together | 12 and 12 of 12 | All in both modes |
| Met | Hard sample with an offer | 6/12 (50.0%) | At least 50% |
| Met | No explanation when no edit is available | 0 and 0 | Zero in both modes |
| Met | Hard sample median additional wait | 0.403 s | At most 5 s |
| Met | Hard sample availability mismatches | 0 | Zero |
| Met | W1 · Two crates | 0.4360 s · 6 rustc calls | Under 0.70 s and at most 6 calls |
| Met | W3 · 12 crates | 0.5389 s · 16 rustc calls | Under 2.4 s and at most 17 calls |
| Met | W4 · Clean check | 0.0658 s · 0 MB | Under 0.30 s and no scratch space |
| Met | W4 · First diagnosis and total | 0.1039 s and 0.7274 s | Under 0.35 s and under 1.8 s |
| Met | W4 · Retained scratch space | 0.334 MB | Below 10 MB |
| Met | W5 · Tokio and Serde | 0.6120 s | Under 2 s |
| Met | Slowest median `show` in W1–W5 | 3.50 ms · 0 rustc calls | Under 50 ms and zero calls in each |
| Met | Executable behavior contracts | 37/40 | At least 24 of 40 |
| Met | Project examples, first set | 10/10 | At least 5 of 10 |
| Met | Project examples, second set | 6/10 | At least 5 of 10 |
| Met | Complete hard panel | 34 and 34 read, 26 and 26 offers, 0 mismatches, 0 unexplained | 34 read, at least 24 offers in each mode, no mismatch or unexplained omission |

The cost comparison counts specific ownership operations in the patch. It does not measure bytes allocated at runtime. An unclassified edit gets no credit for meeting the cost target. The two project sets each contain ten examples. The stricter combined score additionally requires a first edit that differs from rustc’s structured edit and meets the reference cost on that very example. W1–W5 are compiler workflows without the optional test suite. User study outcomes and the proposed large-workspace time budgets sit outside these 23 targets.

</details>

The protected regression sample exercised **224 individual changes** in published Rust packages. BorrowMap read 246 of 246 diagnostics. It offered a first repair for 212 changes and met reference cost on 210. Median extra wait was 1.605 s over a paired Cargo check. The separate isolated replay of grouped offers left 211 of 212 offers compiling cleanly. Earlier releases used these same panels. This was an internal regression run. It cannot replace independent evaluation or observation of real developers.

**How the build changed.** The [first candidate](https://github.com/occarjlg6/borrowmap/tree/43aa411e839ded77feb2f989661c9fbb6a36e5cf) met 20 of 23 targets. Median extra wait was 2.100 s while other local work overlapped. The [next candidate](https://github.com/occarjlg6/borrowmap/tree/76deb9dac6ee16ebd9ce3cd4230d55029001075d) met 18 of 23 with 2.123 s of extra wait. The stricter warning policy exposed a case with only withheld choices and no next step, affecting two criteria. I added guidance to the terminal, JSON and offline viewer and tested it with a reduced feature selection. I kept other local builds off the machine for the final timing run. The revisions and system loads differ.

**On this revision.** Of 437 separate development cases, 408 received a numbered edit and 407 compiled after independent replay. The first proposed edits passed 37 of the 40 behavioral reductions, 10 of 10 project examples in the first group and 6 of 10 in the second. In the complete 34-case hard panel, 26 had offers in isolation and 26 in a workspace. In both groups of 10, all the first edits offered passed their behavior tests. Four examples had no offer. The earlier development results below show the change in coverage. Compiler success alone cannot establish that the edited program behaves correctly.

- **Build and tests.** 174 local Rust checks passed, 4 ignored by the default command. Three require sibling packages, covered by the guide replay. The remaining reader test was run separately on 871 compiler inputs per toolchain. Stable and beta both located 1,555 ownership diagnostics. The local Rust 1.89 compatibility check, Clippy, Rustdoc and Cargo package verification passed. License metadata is intentionally unset.
- **Real install.** I installed the source archive into a fresh user directory, ran the Cargo help topics, applied a fix to `greeting`, appended an unrelated comment and verified that undo kept it. In `stockroom` the alias `cargo bm-check` ran the saved profile and tests. I checked the requested HTML path with a stand-in launcher. The browser itself was exercised separately.
- **Offline UI.** The viewer ran at eight widths in both themes. The guide opened 43 recorded reports and verified 44 practice downloads across five widths. The same browser tests checked keyboard navigation, focus, comparison and read-only state. Ten recorded reports and their four embedded source downloads were checked separately with the browser offline.
- **Production scenarios.** The generated workspace compared counts to Cargo. The two [Tokio retries with bundled SQLite](../bench/production/README.md#try-the-async-repair-by-hand) showed how to keep an owned payload across attempts. No production service was contacted.

### Checks on each platform

The Rust suite passed 174 tests on the Apple Silicon Mac, 174 on Ubuntu and 170 on Windows, where four Unix-specific tests do not apply. Each native job also passed the 63 safety cases and the 20-error comparison with real Cargo, two-member apply and undo. The workflow exercised the 12-crate workspace on macOS and Ubuntu. The Windows job has no workspace timing row.

These are warm medians of three trials per host. The Cargo column is a single test run on the working control. Diagnosis starts with an ownership error. Full verification checks the named `ci` profile before edits and after each of three alternatives. Affected verification uses the compatible feature selection `-F hub_orders/labels` and a smaller group of tests for each edit. Neither the work performed nor the coverage is identical across columns.

| Host | Cargo tests | Diagnosis | Full verification | Affected verification |
| --- | ---: | ---: | ---: | ---: |
| [macOS · Apple Silicon](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658/job/152717782626) | 2.117 s | 1.824 s | 12.322 s | 8.331 s |
| [Ubuntu · x86-64](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658/job/152717783203) | 2.167 s | 1.234 s | 14.911 s | 9.480 s |
| Local Linux · x86-64 | 2.910 s | 1.604 s | 15.675 s | 8.516 s |

This is a different workspace from the reviewers’ generators. On each host the suite checked counts for each target, detected the negative documentation contract, distinguished the two integration tests with the same name and caught all 22 failures caused by reordering.

| Host | Full vs. one Cargo run | Cargo subset | Affected vs. one subset run | Scratch vs. normal build |
| --- | ---: | ---: | ---: | ---: |
| [macOS · Apple Silicon](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658/job/152717782626) | 5.82× | 1.406 s | 5.93× | 0.66× |
| [Ubuntu · x86-64](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658/job/152717783203) | 6.88× | 1.390 s | 6.82× | 0.66× |
| Local Linux · x86-64 | 5.39× | 1.734 s | 4.91× | 0.66× |

The reduced comparison uses one Cargo run across the union of seven affected packages as its denominator. The table shows which hosts met each proposed budget on this fixture.

| Additional budget | Hosts meeting it |
| --- | --- |
| Full run within 4.8× Cargo, as proposed by Fable for three trials | none |
| Affected verification within 2.5× the subset run, as proposed by Gemini | none |
| Affected verification under 6 seconds | none |
| Full verification under 6 seconds | none |
| Warm diagnosis under 1.5 seconds | Ubuntu |
| Scratch space below 1.5× the normal build | all three hosts |

**Diagnosis** here measures the complete check-only command. The first visible error can arrive earlier. The six separate timing checks below measure that event directly.

The named profile exercises 48 targets. All features add one binary for a total of 49. In a separate test, narrowing the named profile to affected packages dropped `hub_routing/express`. BorrowMap withheld the local patch even though 106 cases passed. The same issue under all features led to 107 passing cases and the same decision.

### What took the time

The CLI recorded each Cargo invocation. In a separate local check with all features and `-- --tests`, four documentation passes took **9.935 seconds of 16.493 seconds** (60.2%). One caught the public signature regression in `hub_audit`. The same issue was visible under `--all-targets`. These are individual runs. The named profile above uses a different target selection.

| Elapsed time in seconds | `-- --tests` | `--all-targets` |
| --- | ---: | ---: |
| Compiler and location checks | 1.784 | 1.147 |
| Additional default configurations | 1.433 | 1.128 |
| Cargo test commands excluding doctests | 3.180 | 3.221 |
| Dedicated doctest commands | 9.935 | 9.693 |
| Outside the measured commands and rounding | 0.161 | 0.139 |
| **Total** | **16.493** | **15.328** |

**What a faster check misses.** I also ran `cargo borrowmap --workspace --all-features --offline --verify-tests --unit-only`. The median of three warm trials was 2.947 seconds, compared with 0.064 seconds for one ordinary unit run on the working control. The edit that changes the signature received a number. The report disclosed the omitted tests. All 268 unit tests passed and two were ignored. I applied that exact edit in a disposable copy and ran `cargo test --workspace --all-features --offline --doc --no-fail-fast`. The `negative_contract` documentation test failed. Undo restored the source. The reorder showed 18 new failures in this scope and 22 in the complete run. The faster result cannot satisfy the full verification target.

### Six paired timing checks

Each row shows milliseconds. The first diagnosis is the first actual ownership error on a broken build. The warm columns use 20 pairs. The 95th percentile is the 19th sorted observation. The final column measures `show` from a saved report.

| [Workload](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/bench/scale/README.md) | First diagnosis | Cargo median | BorrowMap median | BorrowMap p95 | Show median |
| --- | ---: | ---: | ---: | ---: | ---: |
| W1 · Two crates | 73.7 | 56.3 | 436.0 | 536.6 | 2.3 |
| W2 · Six moves | 105.7 | 85.5 | 291.8 | 410.8 | 2.8 |
| W3 · 12 crates | 113.0 | 55.3 | 538.9 | 729.2 | 3.5 |
| W4 · JSON and syntax | 103.9 | 89.3 | 620.3 | 891.6 | 2.6 |
| W5 · Tokio and Serde | 117.3 | 89.3 | 612.0 | 881.0 | 2.2 |
| W6 · tokio-util | 183.3 | 165.7 | 668.5 | 932.3 | 7.6 |

W6 uses the published `tokio-util` 0.7.20 source. A removed sender clone created a deliberate diagnostic. Applying choice one restored all 97 files outside `target` to the original archive hashes. This round trip checks file integrity. The exercise specifically requires a second sender handle.

### One patch under two real feature selections

The [optional published test comparison](../bench/scale/README.md#verify-the-published-test-suite) runs the crate’s own tests. In a disposable copy of `tokio-util` 0.7.20 I induced the same move error as W6. With `--features full --verify-tests`, BorrowMap correctly reported that the broken crate was tested only after the edit. All 32 target summaries agreed with ordinary Cargo on the pristine package and again after applying the repair. The run passed 10 unit, 307 integration and 104 documentation cases, with four ignored. I compared the hashes of all 97 inputs after apply and again after undo.

With `--features rt --verify-tests` the identical library repair compiled, but the integration tests required more features. The unmodified package also failed to build those tests. BorrowMap reported the compiler error and kept the same diff as `r1`. The number disappeared because verification was incomplete. A developer can rerun with `full` and check the newly issued report. This comparison is separate from the 23 measured targets.

## Method and points of disagreement

Fable 5.2 and Gemini 4 Neon independently reviewed [the same 0.3.0 source](https://github.com/occarjlg6/borrowmap/tree/6fbb0eff42412b421c090b9f18ef29ef96b462c5). The identifiers below refer to their respective Markdown reports. Their findings were hypotheses. I checked the relevant code, replayed minimal cases with the old release binary, built independent fixtures and used ordinary Cargo, applied source bytes and behavioral tests as controls. I did not treat the reviews’ code sketches as patches. Neither reviewer supplied a complete runnable large-workspace corpus. The new fixtures have different package graphs and inventories. The timings are independent measurements.

- **Where both reviews were right.** An apparently successful fix could retain a lock, omit the edited package’s tests or break the default configuration. These failures have higher priority than adding more repair families. Both reviewers also identified a real need for undo and for a readable explanation of why a diff lost its number.
- **Where the evidence differed.** The broken Relay feature build fails with `E0382` before a repair. An independent `cargo test --workspace --features background` exited 101. Requiring three passing tests on that *baseline* would reward testing the wrong feature set. The repaired program must pass those three tests. The default configuration is an additional control.
- **How widespread the problem is.** A failing upstream package can block its consumers. This depends on the selected targets and dependency graph. A dependency by itself does not make every workspace trial invalid. A change that reveals an error downstream is also insufficient evidence that the change caused it.
- **Safety and cost.** Keep `selected` as the default test scope. Making `affected` the default can lose features or skip a contract in an unexpected consumer. `workspace` explicitly broadens execution. A test command gets 300 seconds by default, configurable down to one second. A fixed 60 seconds can reject a legitimate cold build. A timeout ends further test trials in that analysis.
- **Profiles and repetition.** Repeated flags were a direct user complaint. Implement explicit named profiles now, with an echoed effective check and CLI overrides. Avoid automatic widening, unrequested tests, silent replay of the last selection and automatic formatting of user files.
- **Compatibility.** Keep `--tests` before the separator for one deprecation cycle with an execution warning. Prefer `--verify-tests`. Use `-- --tests` for Cargo’s check selector. Keep `show` and `apply --dry-run` distinct. The former can compare competing or read-only patches. The latter validates that the selection can be applied together against the saved inputs. Neither runs Cargo. Real multi-choice and batch application reruns the necessary checks.
- **Scope.** The 0.4 command keeps the real installed compiler, offline HTML and explicit file changes. The three-platform verification workflow remains manual. This pass introduces no background service, automatic workflow trigger, public release, binding to an editor or telemetry. The [field study](Field-study.md) is a protocol, with no claimed participant results.

## Findings and dispositions

Every Fable finding F-001 through F-021 and Gemini finding G-001 through G-013 appears below. Related findings share a row only when the evidence and remedy overlap. Select a finding ID to open a corresponding regression check at the tested commit. The other links lead to the implementation or related coverage.

### Compiler evidence, tests and runtime

| Finding | What failed in 0.3 | Change and control |
| --- | --- | --- |
| [F-001](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L177-L182) | In a narrow `checkout` run, a `stock` signature edit inherited a green label from a different package. | An edited member outside test scope withholds the number. Name selected, run, exercised and missing members separately. A zero-case or ignored-only harness cannot borrow a green label from its neighbor. [Coverage tests](../cli/tests/verification.rs) |
| [F-002](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/lab.rs#L946-L989), [G-001](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/lab.rs#L992-L1054) | Borrowing the argument to `drop` retained a live guard. The original verified run had to be stopped by an external timeout. | Protect explicit `drop` and `forget` including qualified paths and local aliases. Also use the type in the compiler’s move diagnostic to protect known guards and permits passed to other functions. Reject high-signal new lints such as `dropping_references`. Retain the release and save a scalar first where supported. Bound test runs with process groups or job objects. [Guards](../cli/src/lab/guards.rs) · [Runner](../cli/src/runner.rs) |
| [F-003](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L376-L429), [G-005](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L476-L527) | A multipart compiler hint detached an attributed statement. Its selected build succeeded while the default consumer failed with `E0425`. | Reject split attributed statements. Independently check relevant package defaults, comparing a broken default to its own baseline. A failed or inconclusive additional check supplies no number. Verify the alternate site before removing a clone from a complementary feature branch. [Configuration checks](../cli/src/lab/config.rs) |
| [F-004](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L101-L183), [G-003](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L736-L790) | Repeating workspace flags in individual package invocations changed feature unification or failed on siblings. | Use one Cargo selection per ordinary phase. Project feature names only when the package set shrinks. Compare observed compiler and test features. Fail closed on feature loss. Disambiguate generated selectors by version or full Cargo package ID. [Selection](../cli/src/lab/testing/selection.rs) · [Scope](../cli/src/lab/scope.rs) |
| [F-005](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L49-L98), [G-002](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L49-L98) | The baseline skipped a broken library yet tried to compile its blocked consumers. All edits inherited an incomplete baseline. | Skip the transitive closure of blocked members before edits. Execute eligible restored consumers afterward. Preserve real before and after errors. The test with a library, two levels of consumers and an unrelated package goes from one passing case to four. [Verification tests](../cli/tests/verification.rs) |
| [F-006](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L559-L617) | Two independent library errors prevented either individual trial from reaching the binary. | A bounded joint trial can combine body edits in different functions. The complete patch gets one shared number after both errors disappear and consumers compile. No claim that its pieces work independently. [Joint trial](../cli/src/lab/companion.rs) · [Journal exercise](../cli/README.md#repair-a-library-and-check-its-consumer) |
| [G-004](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L186-L239) | Cargo’s `--tests` and `--all-targets` omit doctests. A doctest-only regression looked safe. | Include an explicit `--doc` pass with those broad selectors on eligible libraries. Keep explicitly narrow targets narrow and disclose omissions. Both broad cases reject a change that breaks a downstream `compile_fail` example. [Multi-crate controls](../bench/production/verify.py) |
| [F-013](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L314-L342), [G-006](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L242-L281) | Ordinal labels confused equal test names. A moved doctest looked new. Old failures obscured new ones. A custom harness could appear empty. | Key cases by member, kind, target, file and test. Translate doctest lines through actual edits. Split new, existing and missing evidence. Distinguish an opaque custom process from a zero-test target. Refuse an incomplete process even when another test was already failing. [Target evidence](../cli/src/lab/testing/evidence.rs) · [Comparison](../cli/src/lab/testing.rs) |
| [G-007](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/verification.rs#L620-L663) | A previously hidden downstream compiler error could be blamed on the trial. A broken unrequested example could poison ordinary tests. | A narrow control with original signatures and diverging bodies can independently expose the same error. Mark it newly visible only on a match. Otherwise remain conservative. Where examples exist, separate ordinary tests and docs. Use `--all-targets` to include examples explicitly. [Control](../cli/src/lab/companion.rs) |
| [G-010](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/bench/production/verify.py#L159-L174), [F-021](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/native.py#L98) | Repeated per-member invocations and a cold private dependency build added time and disk usage. | Test leaf edits first. Offer a smaller affected selection and measure its coverage. Reuse eligible local registry outputs in an initial private build with a generator. Keep independent copies, a size cap and cold fallback. Report large scratch directories. Removing only `target/borrowmap/scratch` keeps undo. [Cache](../cli/src/cache/registry.rs) · [Native checks](../cli/tests/native.py) |

### Repairs, interaction and recovery

| Finding | What to keep or change | Evidence and limits |
| --- | --- | --- |
| [F-007](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/lab.rs#L1178-L1230) | Follow the compiler’s parameter note to another file or a method. For an eligible helper, try borrowing at both the definition and its call sites. Supply a location and manual lead if an edit is unjustified. | Resolve the parameter using a deliberate type error in scratch. Check affected members. A public API is a review decision, as external callers cannot be checked here. [Parameter analysis](../cli/src/lab/parameter.rs) |
| [G-012](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/lab.rs#L1142-L1160) | Try a scalar observation before a move, including a supported `async move` or explicit release. Try `&mut *x` in eligible binding cases. Distinguish two kinds of reordering and a conversion behind `?`. | [Repair tests](../cli/tests/lab.rs) and [audit tests](../cli/tests/audit.rs) cover release, transfer, reborrow and conversion cases. A method named `len` can have effects. Earlier reads are visible review decisions. Arbitrary expressions, destructors and trait implementations are outside the guarantee. |
| [F-008](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/apply.rs#L626-L659), [G-008](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/apply.rs#L662-L698) | Save a recovery record and patch in the same transaction. Keep the report readable and mark it applied. Reject repeated application, report mismatches and unauthenticated recovery. | [Apply and undo tests](../cli/tests/apply.rs) include multi-file changes, unrelated edits and conflicts. The preview checks all files. If an exact match is ambiguous or overlaps a later edit, decline the entire operation and show the saved reverse change. Pinned commands are the default suggestion. Bare `apply 1` still means the latest report and identifies the report and files. |
| [F-009](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L110-L157) | Show the check scope even on success. Name omitted members and inactive features. Suggest an explicit command to change the selection. | The clean Relay and stockroom controls disclose `background` and `labels` respectively. Feature names from the manifest describe opportunities to check more. They cannot establish that all features work together. |
| [F-010](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L190-L206), [F-011](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L73-L107), [G-009](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L73-L107) | Explain commands and the two uses of `--tests`, add `help` topics, spelling suggestions and direct Cargo selectors. Use the actual manifest for commands run from outside the workspace. | [CLI dispatch tests](../cli/tests/ergonomics.rs) exercise Cargo help, profiles, summaries, opt-in execution and copied commands including an apostrophe in a Unix path. [Help text](../cli/src/args/help.rs) documents the separate meanings of BorrowMap and Cargo profiles. |
| [F-012](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L210-L269) | Keep the analysis exit status and local path when launching the viewer fails. | A missing or immediately failing launcher is reproducible. Receiving a successful response from an OS launcher cannot establish that a window eventually opened. |
| [F-014](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/progress.py#L101-L125) | Emit progress on stderr for slow terminal and piped runs. Announce the test budget. Preserve the previous report on cancellation or staging failure. | [Progress tests](../cli/tests/progress.py) check non-interactive output, real pseudo-terminal widths and interruption on Unix. A caught interrupt exits 130. The report, HTML and receipt are staged as a set. No assertion of crash atomicity across files or Windows console interruption timing. |
| [F-015](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/progress.py#L82-L99), [F-020](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L160-L187), [G-013](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/apply.rs#L491-L568) | Read the terminal size. Wrap human text without splitting copied commands. Remove empty compiler-source rows. Distinguish alternatives from independent edits and unify risk, cost and batch wording. | Widths 60, 80 and 120 are exercised without `COLUMNS`. Long commands and unbreakable paths can still exceed the width. [Terminal handling](../cli/src/terminal.rs) |
| [F-016](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/src/lab/structural.rs#L1055-L1085) | Improve generated multiline blocks, preserve string bytes and skip a needless final `return` where possible. Record new compiler warnings. | Ran `cargo fmt --check` and strict Clippy after applying the exercised Relay, scores and retry edits. Refuse high-risk new warnings. Ordinary lints vary by repository. No universal lint-clean guarantee and no automatic rewrite of unrelated source. |
| [F-017](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/ergonomics.rs#L203) | Keep exit status tied to the initial compiler check. Document the clean-build, failing-tests case in command help and the guide. | `0` can coexist with failing baseline tests. Check the test fields separately or use `cargo test` as the test gate. Changing the meaning of this exit status would silently break callers. |
| [F-018](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/audit.rs#L93-L150) | Explain audit counts, tracked-only coverage and skipped untracked Rust files. Expose a signature patch without granting write permission. | [Audit](../cli/src/lab/audit.rs) is experimental. A compile-successful copy removal can still change program behavior. Counts of visited sites, findings and inconclusive attempts serve different purposes. |
| [F-019](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/view.cjs#L487-L509), [G-011](https://github.com/occarjlg6/borrowmap/blob/25cbf57c393d4a20d2d313728fe699e5667d0038/cli/tests/view.cjs#L412-L433) | Support review-only `rN` choices, keyboard access to large numbers, filtering, grouped summaries, resumable report links, focus restoration and an applied-state banner. | [Browser checks](../cli/tests/view.cjs) exercise real apply, undo, reload and a large synthetic report. Only reload can show a changed file in an already-open offline tab. Stale commands are checked again by the CLI. |

### How the capability proposals fit together

- **Fable A and Gemini P-4.** Discover the actual selection first. Save a deliberate selection once with `--profile`. An explicit package, feature or target selection replaces the corresponding profile group. A profile cannot request a test run.
- **Fable B and E, Gemini P-1.** Keep tests opt-in. Prefer one Cargo invocation for the selected members per phase. Add a dedicated documentation pass when needed. A timeout is per Cargo command because a single process can own several packages. `--unit-only` and workspace exclusions reduce repeated work. By default excluding one named target excludes its entire member. This can reduce coverage and is reported.
- **Fable C and Gemini P-2.** An authenticated one-step undo is more useful than telling the developer to discard a file in Git. If the recovery record cannot be saved, decline the source edit. Reanalysis does not discard the recovery slot. A newer apply or `cargo clean` can.
- **Fable D and Gemini G-012.** Address the measured read-after-transfer problem without implementing a general effect analysis. The lock and two async exercises demand exactly this kind of repair. A review label and an independent behavioral control are essential.
- **Gemini P-3 and P-5.** Give people access to the actual rejected patch and test evidence. Keep diagnosis and comparison in the existing command and offline viewer. Make bulk triage optional with `--summary`, package and code filters and quick navigation.

The reviewers disagreed on adding profiles, changing defaults, enforcing report IDs and how far to extend the search. These decisions prioritize explicit execution, continuity for existing shell users and evidence a developer can inspect. I retained the two-week owner trial and the original 15-person study protocol, and added tasks for missed scope, lock release, service retries, multi-error triage and undo. The reviewers proposed different sample sizes. Outcomes will need to be recorded by people using the tool. Features without a reproduced use case, including remembered commands, shell completions, generic test-harness arguments and editor integration, stay outside this release.

## What I verified

### Apply a real edit, then try to disprove it

**Resource lifetime.** A `MutexGuard` protects a value. The function increments it, explicitly releases the guard, takes the same lock again and uses the original value. In 0.3 the first choice changed `drop(g)` to `drop(&g)`. The original verified run had to be terminated. The 0.4 candidate saves `*g` before the explicit drop. Its test completes and checks the value. In a separate timeout exercise, the test deliberately stalls. The command withholds the patch and does not start the remaining test trials.

**A release hidden behind another name.** The first defense caught a direct `drop` but still let a borrow replace an ownership transfer in six of nine variations when tests were off. I checked the first choices at [76deb9d](https://github.com/occarjlg6/borrowmap/tree/76deb9d) using `try_lock`, so a held lock produced a failed assertion instead of a hang. I expanded the exercise to 17 cases, including a raw identifier, an alias in another file, a local function binding, a generic consumer and dynamic `RefCell` borrows. After the fix I applied and ran every numbered edit in those examples. All 15 preserved access and the old scalar value. A guard inside a tuple or `Option` had no numbered edit. The [Tokio tests](../bench/production/ledger.py) repeat the contract with an async mutex, a read lock and a write lock, both with and without test verification. The type check depends on the diagnostic and a known class of guard names. Custom resources still deserve individual review.

**Two compiler warnings in the guide.** A sweep across every numbered choice found a reorder in `snapshot` that turned `10 -> 20` into `10 -> 10`. I applied it and ran the program. The assignment moved past the last read. Rust reported `unused_assignments` inside the changed code. In `document` a separate edit preserved the output but bypassed the sole call to `visit`. Rust reported `dead_code` on that method. Both patches are now review-only. `show 1 r1` compares them with the first choice in their respective projects. In the [hits exercise](../cli/README.md#compare-a-field-edit-when-the-helper-still-has-callers), another caller still uses the method. The direct field alternative stays available for review. A separate control verifies that a warning in unrelated code does not veto it. A compiler warning can first appear after a borrow error disappears. The test checks the actual warning site before attributing one to the edit.

**Warning coverage.** On Rust 1.100.1 I inspected all 60 numbered alternatives in the 43 recorded guide reports and 132 numbered instances in 67 reports from the safety suite. No numbered entry in those reports had a newly reported warning. The safety observations cover 58 cases that emit reports through the test callback. The full suite includes five additional cases. The count includes repeats across analyses. The two guide examples above and safety controls C04 and C08 retain their warning and their read-only diff.

**A move across feature branches.** Relay uses a Tokio task, a generated source file, a channel, SQLite and a consumer. An independent build of a numbered 0.3 alternative failed under default features. In the reviewed 0.4 build the first choice stores `body.len()` before the transfer, retains both statement attributes and removes the redundant clone from the other branch only after locating it with the compiler. All three tests pass in the selected workspace. The default compiler check passes independently. The same construction would be inappropriate when a second attempt requires the entire payload.

**A feature switch in the caller alone.** A separate reproducer found another trap after the first configuration fix. Changing a public receiver from `&mut self` to `&self` passed both members’ tests with all features. A downstream default-only function pointer then failed with `E0308`. The edited library had no feature declarations. The [regression test](../cli/tests/verification.rs) now requires the consumer’s default check to catch the break and an unrelated local alternative to remain usable.

**Two independent failures.** The library in the journal exercise moves a line and uses a guard after an explicit release. Its consumer cannot build. The checked repair combines both scalar observations and keeps the release. The same number appears for both diagnostics. The two tests pass after the combined change. This result does not imply general search over arbitrary combinations of edits.

**An indexed read and a helper.** In an adjacent pair such as `let slot = self.slot(rack);` followed by `*slot = self.quotas[rack].min(*slot);`, reading one indexed value before the mutable borrow can keep the helper in place. The vector and array [tests](../cli/tests/lab.rs) check this alternative and cases where the tool should decline, including a conditional read, an index with side effects and an intervening statement. Bounds checks and the read can run earlier, so the developer must check the intended order. No collection copy is necessary.

**A different async contract.** In [the ledger project](../bench/production/ledger-sync), a transfer may need a retry. Here the payload itself has to survive the first attempt. Two separate injections exercise an inline task and a helper. Each first choice retains an owned value for the next attempt. I checked the five tests, the CLI output, the protected apply, both configurations with ordinary Cargo and byte-exact undo. The fixture uses a real in-memory SQLite transaction and a simulated service failure. It exercises no external accounts or production databases.

### Multi-crate accounting

The [independent workspace](../bench/production/workspace.py) has 12 members, 62 Rust files, a local procedural macro, feature gates, re-exports, two binaries in one member and external integration fixtures. The 48 test targets in the named `ci` profile become 49 with all features. They include duplicated test names, expected panics, ignored cases, ordinary doctests, `no_run`, `compile_fail` and 2024 merged doctests. A separate inventory and plain Cargo summaries provide the expected counts by member, kind and file.

| Check | Observed outcome |
| --- | --- |
| Correct control, named `ci` profile | 568 passed, 3 ignored. The admin binary needs an extra feature. |
| Correct control, all workspace features | 569 passed, 3 ignored. Unit 268 passed, integration 265 and documentation 36. |
| Remove the owned label | `E0502`. Broken `hub_orders` and blocked `hub_cli` cannot supply a baseline. The other ten packages give 462 passes and 2 ignored with all features. |
| Preserve the original value | 569 passed, 3 ignored. The copy has a cost. Plain Cargo confirms the applied edit. Undo restores the original broken fixture. |
| Relax the public signature | The downstream `hub_audit` compile-fail contract now compiles. One new doctest failure. Review only. |
| Restock before reading | 18 unit, two integration and two documentation failures. 0.3 found only 21 because `hub_cli` tested its dependency without the requested feature. 0.4 finds all 22. Review only. |
| Ask for `--tests` or `--all-targets` | Both still catch the negative documentation contract. |
| Select only the caller | A signature patch in an unselected dependency is readable but withheld. |
| Ask for affected tests with an indirect dependency feature | The reduced run lost `hub_routing/express`. The command withholds the result even when the edited pair passes all its tests. The named profile runs 106 cases in that pair and all features run 107. When an edit has no number, the report now identifies the reason, the relevant diff and a next step, here `--test-scope selected`. |

**Twenty simultaneous errors.** The [triage workspace](../bench/production/triage.py) combines twenty guide binaries. BorrowMap matched Cargo’s package, file, line, column and error code for all twenty primary locations across eleven different codes. The test `remembers_old_status` disqualified a compiling reorder. I inspected the diff, confirmed that `apply` rejected its review ID, applied separate fixes to `greeting` and `order` in one command, ran both binaries and their tests, then undid both edits. All twenty source files matched their original bytes. Eighteen packages still had deliberate errors during the two-package check.

### Elapsed time and disk

These measurements are local Linux observations with stable Rust 1.100.1. They include subprocesses, compilation and the full comparison. A warm median here excludes an initial run and uses three repetitions. The fixtures are synthetic and different from the reviewers’ workspaces. Do not compare elapsed seconds across these hosts as if they were a controlled speedup.

| Workload | 0.3.0 | 0.4 development build | Interpretation |
| --- | ---: | ---: | --- |
| Same 12-member generator, `--verify-tests --workspace --all-features --offline --json` | 20.72 s | 16.46 s | 47 to 4 Cargo test invocations. Total traced Cargo invocations fell from 52 to 20, including additional compiler controls. |
| Relay, warm ordinary Cargo artifacts but fresh private cache | 11.86 s | 2.17 s | Local registry artifacts reused with a build script. Rehashed the original target after every run. |
| Relay, repeated private build | 0.78 s | 1.53 s | **Slower.** The newer build tries a no-clone repair and verifies alternate configurations. |

The full all-features comparison used [efc5d00](https://github.com/occarjlg6/borrowmap/tree/efc5d00) after the extra consumer check. Warm runs took 16.459, 14.963 and 16.747 seconds. The matching 0.3.0 runs took 20.734, 18.599 and 20.722 seconds. The Relay cache comparison was measured at [1ce603d](https://github.com/occarjlg6/borrowmap/tree/1ce603d).

In a separate run of [the workspace driver](../bench/production/verify.py), median diagnosis with the named profile took 1.59 s. Plain Cargo ran the full working control in 3.31 s. Full verification took 17.63 s for the baseline and three trials. The reduced affected exercise used a compatible feature selection and took 9.13 s. The local edit exercised two members and 106 cases. The full workspace had different coverage. Scratch used 310 MB against 468 MB of ordinary build output in that exercise. Sizes include different build histories.

**Removing a redundant trial.** In a method constructing `Self` from a shared receiver, borrowing the receiver’s owned field for that same field cannot produce the required owned value. I compared [76deb9d](https://github.com/occarjlg6/borrowmap/tree/76deb9d) with [b713fbe](https://github.com/occarjlg6/borrowmap/tree/b713fbe) on 15 paired development cases, alternating run order. Cargo invocations fell from 56 to 49 with identical numbered patch IDs. Median wall time for the six `syn` cases fell from 3.39 to 2.19 seconds. The other nine from Tower, Tokio and regex-automata took 2.17 seconds before and 2.31 after. These small samples support the narrower optimization only.

**The proposed six-second full-verification goal remains unmet here.** One baseline and three genuinely different programs require real executions. Reusing an unrelated package’s green result or skipping documentation tests would make the comparison less trustworthy. The measurements do not establish the proposed two-machine performance budget.

### Regression controls and honest losses

The following development comparison used the original commit and [43aa411](https://github.com/occarjlg6/borrowmap/tree/43aa411) on the same fixtures, without changing evaluation thresholds. It predates the additional warning and resource controls. These panels answer different questions. Do not add them together as a success rate. The benchmark splits and contracts were available during development.

| Panel | Result and interpretation |
| --- | --- |
| [Everyday, development split](../bench/everyday/README.md) | Both builds read 480/480 diagnostics in 437 induced cases. 0.3 offered a first fix in 410 and the independent compiler replay cleared 409. 0.4 offered 408 and cleared 407. One multi-error case still needed another fix. 404 of the 407 cleared cases also met the reference cost. This is compilation evidence. |
| [Behavioral reductions](../bench/real/README.md) | 37/40 first edits passed their contract. Three cases had no offer. |
| [Project-change analogues](../bench/real/README.md) | 10/10 on the first group and 8/10 on the second. No offered first edit failed its authored contract. Small, related examples cannot estimate the rate on arbitrary applications. |
| [Raw compiler UI examples](../bench/real/upstream.json) | 15/40 first edits compiled. These are the inputs underlying the reductions. They were compiled in isolation and never executed. |
| [Hard cases](../bench/hard/README.md) | 34 diagnostics read, 27 offered, 16 met the reference cost and nine additionally differed from available compiler suggestions. This is a regression replay of an existing panel. |
| [Guide](../cli/tests/guide.py) and [safety](../bench/safety/README.md) | Replayed 43 guide projects and 63 safety cases. A green run means the scripted assertions held. It supplies no measurements of human comprehension. |

**Why the lower offer count is intentional.** Both lost offers were in the induced Tower cases in `tower/src/buffer/worker.rs`. The earlier first choices changed `drop(inner)` to `drop(&inner)` or moved `drop(_guard)` across an assignment. The new guard preserves both releases. Three other cases still incur a higher copy cost than the reference. A cheaper reorder can change observable effects. These cases should stay visible in the score.

**Why four offers disappeared on the raw inputs.** I also replayed each of the four differences from 19/40 in 0.3 to 15/40 on the compiler’s own examples. Two of the old edits altered an explicit release or its order. In the other two, a compiler check of the edited file exposed `unused_must_use` on an ignored send result or slice lookup. The warnings may have been hidden by the original compiler error. The tool keeps the compiler evidence available for review and withholds the number. No upstream source was executed.

**A regression found by the comparison itself.** An early 0.4 build offered only 271/437. Internally generated package selectors had lost versions and become ambiguous for common names such as `syn` and `tokio`. The fix preserves version or full Cargo package identity when required. An offline fixture includes a real registry dependency and a same-named member. The corrected build recovered 137 offers. The [paired speed fixture](../bench/scale/README.md) separately documents its changed W2 input. Its old deliberate `drop` no longer qualifies for the preview benchmark.

### Reproduce and inspect

Build, then run the checks below from the repository root. See [the development guide](Documentation.md) for tool versions and the package checks. The production scripts check ordinary Cargo independently. The [manual workflow](../.github/workflows/verify.yml) runs platform-specific checks on Linux, macOS and Windows. The large workspace is exercised on Linux and macOS, the bundled SQLite application and Chromium on Linux. No workflow uploads source reports.

```sh
cargo build --locked --release --manifest-path cli/Cargo.toml
cargo test --locked --manifest-path cli/Cargo.toml
binary=cli/target/release/cargo-borrowmap
python3 -B cli/tests/guide.py "$binary"
python3 -B bench/safety/run.py "$binary"
python3 -B bench/production/verify.py "$binary" --repeats 3
python3 -B bench/production/triage.py --check "$binary"
cargo fetch --locked --manifest-path bench/production/ledger-sync/Cargo.toml
python3 -B bench/production/ledger.py "$binary"
```

Running just the CLI does not collect usage data. Run the independent benchmarks only on a trusted host. The fixtures intentionally produce compiler errors. The test scripts interpret those statuses and check the resulting evidence.

## What remains open

1. **Production evidence.** The previous [0.3 evaluation](Results.md) missed two targets. The 0.4 replay met 21 of 23 technical targets. It does not certify all operating systems or complete the [owner trial and moderated study](Field-study.md). No performance gate, human trial or permission to publish was assumed.
2. **Limited proof.** A new diagnostic may be hidden by an earlier compiler error. A feature outside the tested matrix, a build script, a custom macro, a public caller outside the workspace or a method with effects can change the answer. Preserve unsupported and inconclusive results. Source marked `@generated` calls for changing the generator. A file without such a marker can also be generated.
3. **Runtime evidence.** Cargo’s human test stream is partly a text protocol. Opaque processes have no trusted case count. Platform runners, unusual output, nested processes and flaky tests can yield incomplete or unstable evidence. Tests can change a database even if the operation later times out. Test policy narrows execution and does not sandbox a project.
4. **Recovery.** Save editor buffers. Keep a Git diff. One undo slot cannot serve as version history, recover after a clean or promise power-loss recovery. The backup, diffs, local HTML and JSON can contain sensitive source. Follow [the storage guidance](../SECURITY.md).
5. **Compatibility.** Re-run analysis after upgrading. The report remains schema 4 with additive fields. Older apply receipts do not authorize a new write. This private source preview has publishing disabled and no selected license.
