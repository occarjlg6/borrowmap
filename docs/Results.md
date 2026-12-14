# BorrowMap 0.3.0 evaluation

**Decision for the owner, 14 December 2026.** Try the private command on normal work. The strongest improvement was choosing a change that preserved the expected result. On 40 small compiler-derived examples with executable contracts, **37 first choices passed**, up from 18. On 20 separate examples derived from project changes, **18 passed**, up from 12. Neither set is a measure of success on a randomly chosen production workspace.

**Keep public distribution on hold.** The first choice was different from rustc’s structured edits, passed the contract and met the reference cost on only **7 of 20** project-change examples. The review’s 45% target would require 9. The hard holdout also fell short at **4 of 12** against a minimum of 5. We kept the scoring thresholds and report the misses. [Field evidence](Field-study.md), including voluntary return and understanding of what the checks cover, is outstanding.

[Engineering decisions](Gemini-review.md) · [Measurements](../bench/results/v4) · [Evaluation code](../bench/evaluate.py) · [Historical 0.2 report](Results-v0.2.md)

## What changed in the first choice

The [counter example](../bench/real/contracts/mutable.rs#L40-L61) starts at 18. The function must return the original value and leave the counter at 19. It cannot keep a reference into the counter across a mutable call. The earlier first choice compiled and failed that contract. Reading the integer before the update preserves both facts.

```rust
let snapshot = *counter.count();
counter.bump();
snapshot
```

The [three-crate exercise](../bench/field/tasks.py) illustrates a less obvious decision. Copying a shelf label preserves the observation but may allocate. Relaxing the function’s lifetime removes the copy and changes a public signature. Both passed the application and worker tests. Restocking first also compiled. It returned the wrong label on a new SKU, so `--verify-tests` removed its apply number.

## Evidence about behavior

Each row uses the same compiler, inputs, tests and [independent cost estimator](../bench/cost.py) for both builds. The evaluator replays the first numbered edit. It never substitutes a second option when the first fails. Each version number links to the measurements.

| Inputs | Build | Offered | Compiled | Passed behavior | Failed behavior | Different from hints, passed and within cost |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 40 compiler-derived examples | [0.2](../bench/results/v4/original-reductions.json) | 19 | 19 | 18 | 1 | 4 |
| | [0.3](../bench/results/v4/real.json) | 37 | 37 | 37 | 0 | 18 |
| 10 initial project analogues | [0.2](../bench/results/v4/original-changes.json) | 5 | 5 | 5 | 0 | 2 |
| | [0.3](../bench/results/v4/changes.json) | 10 | 10 | 10 | 0 | 5 |
| 10 further project analogues | [0.2](../bench/results/v4/original-replication.json) | 7 | 7 | 7 | 0 | 1 |
| | [0.3](../bench/results/v4/replication.json) | 8 | 8 | 8 | 0 | 2 |

On the 40 examples, 18 met all three criteria. Of 37 working edits, 10 exactly match a compiler suggestion and 27 differ. Nine of the 37 introduce a detected explicit copy. The new build fixed more cases, including cases that require a copy to preserve the observed value. This is **not evidence of fewer copies in developers’ code**. A token comparison cannot measure runtime allocation or prove semantics. Unrated changes receive no credit for being cheap.

The [collection method](../bench/real/README.md) balances diagnostic families. Half of each full panel consists of E0502 and E0499. The first 40 and the initial ten project analogues were used during development. The [second ten](../bench/real/replication.rs) were committed before scoring, after freezing the CLI, with the same author and test format. They are smaller reproductions of decisions in public changes. Some motivating changes refactored working code. We have no basis to generalize the results to all historical failures in those repositories.

### Compiler and editor comparisons

- On **unmodified upstream Rust examples**, the first offer passed a separate metadata-only compile on [19/40](../bench/results/v4/upstream.json), up from [13/40](../bench/results/v4/original-upstream.json). Thirteen of the new build’s results differ from every structured compiler hint. These sources correspond to the same 40 patterns as the behavioral reductions. They supply no additional executable behavior evidence.
- [rust-analyzer 1.100.1](../bench/results/v4/analyzer.json) matched all 40 reduced diagnostics. Twelve had an inline quick fix. Ten first choices matched an editor result byte-for-byte. All 18 results meeting the stricter cost and behavior comparison differed from the editor’s inline edits.
- On [55 reconstructed source scenarios](../bench/results/v4/review-actions.json), rust-analyzer matched 55, returned comparable edits on 18, and produced identical bytes to BorrowMap’s first choice on 8. BorrowMap offered a choice in 47. The language-server client queried the primary and related locations. It never executed commands. This measures single-document quick fixes only. Different bytes need not imply different ideas.
- The [reader test](../cli/tests/rustc-ui.mjs) inspected 871 programs at [Rust 20ddd017](https://github.com/rust-lang/rust/tree/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/tests/ui) on stable 1.100.1 and 1.101.0-beta.6. The two runs contained 1,764 and 1,769 errors with source spans. Both identified 1,555 ownership diagnostics. 1,351 had at least two evidence locations and 139 more had a separate suggestion location. A location is a navigation aid, not a repair.

## Safety and regression checks

A [separate replay](../bench/safety/history.py) ran the same commands on [0.2](../bench/results/v4/original-history.json) and [0.3](../bench/results/v4/history.json) in fresh projects. In 39 scenarios we applied the first numbered patch without test-assisted ranking and checked observable output. Both versions ran the same fixtures. The current implementation was developed against them.

| Check | 0.2 | 0.3 |
| --- | --- | --- |
| Expected output preserved | 19/39 | 39/39 |
| Different output | 13/39 | 0/39 |
| No numbered offer | 7/39 | 0/39 |
| C06 · other errors reported / observed | 0 / 1 | 1 / 1 |
| C49 · other errors reported / observed | 1 / 6 | 6 / 6 |
| C45d and R14 · public receiver edit breaks the sibling | Offered in both selections | Refused in both selections |
| Unrelated valid and broken symlinks in a clean crate | Exit 2 | Exit 0 |

For example, [C08](../bench/safety/cases/C08.rs) should print `before=10 after=20`. The earlier first choice moved the print above the assignment and produced `before=10 after=10`. The new first choice saves the old integer and leaves the two operations in order. [C01](../bench/safety/cases/C01.rs) used to print `done` before `logging`. It now changes the private helper to borrow a `&str`.

All [63 reconstructed checks](../bench/results/v4/safety.json) passed. The [matrix](../bench/safety/README.md) includes 40 executable output checks, workspace consumers, mixed failures, features, links and cases that must remain clean or receive guidance. In C49 the first edit leaves six compiler errors. Applying five independent edits together leaves one move error and one type error. Reusing the consumed receipt fails. C45d and R14 reject a library edit that would break a worker outside the requested application.

Gemini supplied descriptions and selected examples, without its original harness. These checks establish specific behaviors in the reconstruction. They cannot reproduce the reviewer’s exact success rate or certify all fixes.

| Protected everyday inputs | 0.2 rescored | 0.3 |
| --- | ---: | ---: |
| Ownership diagnostics read | 246/246 | 246/246 |
| Mutations with an offer | 211/224 | 212/224 |
| Replayed first offers leaving the package clean | 210 | 211 |
| First edits within estimated reference cost | 209 | 210 |
| Clean and within cost | 208 | 209 |
| Within cost and different from compiler hints | 28 | 26 |
| Explicit extra copies versus reference | 0 | 0 |

The [new grouped sample](../bench/results/v4/everyday.json) and [individual runs](../bench/results/v4/single.json) agree on the quality counts. [Independent replay](../bench/results/v4/everyday-verified.json) left another error in one multi-error case. Across 224 individual checks, the median additional wait over Cargo was **1.815 s** on this shared machine. Some other checks ran concurrently. This is an observed wait, not a controlled speed comparison. The [old grouped reports](../bench/results/v4/original-everyday.json) were rescored from the prior binary’s matching cache and [rechecked](../bench/results/v4/original-everyday-verified.json). The everyday panel heavily favors deleted copies. The [sampling notes](../bench/everyday/README.md) explain its limited relevance to ordinary overlapping borrows.

On the [12 held-out hard errors](../bench/results/v4/hard.json), both builds offered 7 and met cost on 4 under the same external estimate. The old headline of 6 used the tool’s own cost class. [Replaying 0.2](../bench/results/v4/original-hard-holdout.json) distinguishes a scoring change from a loss of two working repairs. Two first choices in 0.3 were unrated. None added a detected extra copy against a reference without one. The floor remains 40% of all 12 errors. These are repeated regression checks, with no claim of a new blind study.

The [complete hard panel](../bench/results/v4/hard-all.json) covers 34 diagnostics across 30 packages, including the protected subset. Offers rose from [19](../bench/results/v4/original-hard-all.json) to 27 against a target of 24. The new build found the same 27 alone and together. Every gap had guidance. First repairs within estimated cost increased from 13 to 16, including 9 that differed from compiler hints. Eight were unrated. One first choice added an explicit copy where the reference did not. A developer seeking the lowest-cost repair still needs to compare alternatives.

## Paired performance

[W1–W5](../bench/results/v4/scale.json) and [W6](../bench/results/v4/published.json) ran on Linux x86-64 with four CPUs and 16 GiB available to the container. Each row has one first analysis with warm Cargo dependencies, then 20 warm pairs. The first, median and nearest-rank p95 values below are elapsed seconds. The last column is the median time to show a saved patch in milliseconds.

| Project | First | First output | Cargo median | BorrowMap median | BorrowMap p95 | Warm rustc calls | Show ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| W1 · Store and app | 0.657 | 0.086 | 0.054 | 0.428 | 0.486 | 6 | 2.4 |
| W2 · Six moves and a type error | 0.536 | 0.117 | 0.082 | 0.450 | 0.494 | 5 | 3.0 |
| W3 · 12 related crates | 0.851 | 0.089 | 0.063 | 0.598 | 0.647 | 16 | 3.6 |
| W4 · JSON and syntax parsing | 0.737 | 0.133 | 0.107 | 0.768 | 0.897 | 6 | 2.6 |
| W5 · Tokio and Serde | 1.002 | 0.136 | 0.111 | 0.832 | 0.942 | 6 | 3.0 |
| W6 · Published tokio-util 0.7.20 | 1.362 | 0.226 | 0.185 | 0.761 | 0.818 | 3 | 7.5 |

The W3 library trial required evidence for all 12 packages. No `show` command invoked rustc. A separate [PATH-isolation test](../cli/tests/apply.rs) runs the executable with no Cargo available. W6 checks the 97 files from the published package before and after removing a required sender-handle clone in a temporary checkout. Applying the first fix restored the exact original files and the package passed `cargo check --locked --features rt`. That induced error provides a check on round-trip integrity only.

**Disk trade-off.** W4 took 0.082 s on a warm clean build, created no scratch directory and retained 1.78 MB after its first failing run. The target of under 10 MB concerns that first retained size only. In a separate run after the repeated checks, the observed sizes were larger.

| Dependency workload | Copied registry units | Sampled temporary peak | Retained after repeated checks |
| --- | ---: | ---: | ---: |
| W4 | 19 | 49.52 MB | 17.64 MB |
| W5 | 17 | 60.22 MB | 13.80 MB |
| W6 | 17 | 82.99 MB | 40.44 MB |

The [sampler](../bench/scale/README.md) sums logical file lengths approximately every 10 ms. It can miss brief peaks and cannot distinguish shared filesystem blocks. Copies keep the developer’s own registry artifacts separate from writable trial files. Cargo also retains incremental build products. Capacity planning must account for both. Older Cargo layouts may fall back to a cold build. No general speedup factor follows from this machine.

## Reproduction and limits

The comparison uses the reviewed [0.2 source](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7/cli) and [0.3 repair implementation](https://github.com/occarjlg6/borrowmap/tree/2cdeaa26ed7f6bedd3b335d66feec77262a2efa6/cli). The Rust compiler and Cargo were both 1.100.1. Python was 3.12.14. [Native CI](https://github.com/occarjlg6/borrowmap/actions/runs/49413181096) exercised Linux, macOS and Windows, covering CLI commands, filesystem behavior, the schema and the safety matrix. The Linux job also checked the minimum supported Rust version, 1.89. The [terminal tests](../cli/tests/progress.py) verify slow progress, quiet machine output and 80×24 and 120×40 layouts.

Use `python3 bench/evaluate.py` to verify the [saved measurements](../bench/results/v4) without running Cargo. The reader checks digests, versions, counts, paired input identities and the regression criteria. Only the output paths and binary arguments of recorded shell commands were made portable. No project source from users is in the archive.

On a trusted POSIX development host, prepare the dependencies before testing. A Cargo build can run third-party code.

```sh
cargo build --locked --release --manifest-path cli/Cargo.toml
cargo fetch --locked --manifest-path bench/scale/json-syn/Cargo.toml
cargo fetch --locked --manifest-path bench/scale/tokio-serde/Cargo.toml
python3 bench/evaluate.py --gate
```

This shorter command exercises the current checkout, scoring tests, safety matrix, behavioral regressions and W1–W5. Passing it permits no release inference. For the larger protected evaluation on a separate measurement host, use

```sh
python3 bench/evaluate.py --repeat --holdout --singletons --gate
```

That run adds the earlier protected panels and requires the review’s minimum 24 offers on the full 34-error corpus and 45% qualification on the project examples. It exits nonzero when any required target is missed. Use the [everyday instructions](../bench/everyday/README.md) and [hard protocol](../bench/hard/README.md) for dependencies, selection and interpretation. Raw material stays under ignored caches. Keep individual protected cases out of development. An independent, newly selected evaluation is still necessary before claiming generalization.

The [published-package run](../bench/scale/README.md#optional-published-package), [unmodified source and language-server comparisons](../bench/real/README.md) and [cross-version output replay](../bench/safety/README.md#replay-across-versions) have separate commands. Supply the older executable to the same scripts with `--binary` or the documented positional argument. The archive combines measurements for one compiler and executable per version. A local worker restart required resuming the 224 saved timings and completing W3–W6 separately. The rerun preserved the quality counts. No participant or field performance is inferred from these tests.
