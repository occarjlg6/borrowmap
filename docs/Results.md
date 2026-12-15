# BorrowMap 0.3.0 evaluation

For the current private build, see [the 0.4 measurements and review decisions](Review-0.4.md#checks-on-the-submitted-build) and [the reproducible archive](../bench/results/0.4.0/README.md). The results below are the original 0.3 evaluation.

**Decision for the owner, 14–15 December 2026.** Try the private command on normal work. The strongest improvement was choosing a change that preserved the expected result. On 40 small compiler-derived examples with executable contracts, **37 first choices passed**, up from 18. On 20 separate examples derived from project changes, **18 passed**, up from 12. Neither set is a measure of success on a randomly chosen production workspace.

**Keep public distribution on hold.** The full evaluation met 21 of 23 technical targets and exited with status `1`. The first choice was different from rustc’s structured edits, passed the contract and met the reference cost on only **7 of 20** project-change examples. The review’s 45% target would require 9. The hard holdout also fell short at **4 of 12** against a minimum of 5. We kept the scoring thresholds and report the misses. [Field evidence](Field-study.md), including voluntary return and understanding of what the checks cover, is outstanding.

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

**Why 18 working choices count as seven on the project panel.** Of 20 cases, two had no offer. Six successful choices matched rustc exactly, four differed but the independent estimator could not assign them a cost, and one cost more than its reference. Seven were different, passed and met the cost criterion. One of the four unrated edits was byte-for-byte identical to the reference. It still receives no cost credit under the fixed scoring rule. A developer can have a good outcome without the tool demonstrating a new or cheaper repair.

On the 40 compiler-derived examples, 18 met all three criteria. Of 37 working edits, 10 exactly match a compiler suggestion and 27 differ. Nine of the 37 introduce a detected explicit copy. The new build fixed more cases, including cases that require a copy to preserve the observed value. This is **not evidence of fewer copies in developers’ code**. A token comparison cannot measure runtime allocation or prove semantics. Unrated changes receive no credit for being cheap.

The [collection method](../bench/real/README.md) balances diagnostic families. Half of each full panel consists of E0502 and E0499. The first 40 and the initial ten project analogues were used during development. The [second ten](../bench/real/replication.rs) were committed before scoring, after freezing repair selection, with the same author and test format. They are smaller reproductions of decisions in public changes. Some motivating changes refactored working code. We have no basis to generalize the results to all historical failures in those repositories.

### Compiler and editor comparisons

- On **unmodified upstream Rust examples**, the first offer passed a separate metadata-only compile on [19/40](../bench/results/v4/upstream.json), up from [13/40](../bench/results/v4/original-upstream.json). Thirteen of the new build’s results differ from every structured compiler hint. These sources correspond to the same 40 patterns as the behavioral reductions. They supply no additional executable behavior evidence.
- [rust-analyzer 1.100.1](../bench/results/v4/analyzer.json) matched all 40 reduced diagnostics. Twelve had an inline quick fix. Ten first choices matched an editor result byte-for-byte. All 18 results meeting the stricter cost and behavior comparison differed from the editor’s inline edits.
- On [55 reconstructed source scenarios](../bench/results/v4/review-actions.json), four language-server runs matched all diagnostics and returned inline quick fixes on 18, 18, 19 and 18 examples (latest run first). C13 received an extra action in one pass. C40 received one in that pass only. We [credit every observed edit](../bench/real/README.md#repeated-editor-observations) on identical inputs with the same server. This gives the editor 19 cases with actions. BorrowMap offered a choice in 47. Eight first choices matched an editor edit byte-for-byte. The latest run waited for indexing and active compiler checks to finish. All four runs include related locations. This measures inline single-document quick fixes only. Different bytes need not imply different ideas.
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

**Where there was no edit to copy.** In 23 of the 39 programs, rustc suggested no replacement and none of the four editor runs produced an inline quick fix. The previous build preserved the expected output on 10 of those 23. The new build did so on 23. The [comparison](../bench/real/overlap.py) matches input hashes and checks the actual file after applying each current edit against the independently replayed patch. This subset excludes C40 because one editor run returned a suggestion. The count measures a gap in available edits, without evaluating prose advice or establishing that a person would have needed the tool.

Four of these 23 cases show why the first choice matters. The table reports the observable output checked in each fixture. It does not assert that all inputs behave the same way.

| Program | What the developer needs | 0.2 first choice | 0.3 first choice |
| --- | --- | --- | --- |
| [C08](../bench/safety/cases/C08.rs) | Print a counter before and after an update | Moved the print above the write, producing `before=10 after=10` | Saves the integer before the update and prints `before=10 after=20` |
| [C21](../bench/safety/cases/C21.rs) | Remove keys while traversing a map | No offer | Uses `retain` and leaves the one expected value, `7` |
| [C23](../bench/safety/cases/C23.rs) | Mutate a slice suffix while reading its prefix | No offer | Splits the slice at the common boundary. The middle and both endpoints give the expected final `[1, 2, 4, 6]` |
| [C51](../bench/safety/cases/C51.rs) | Keep a log tag from before a state change | Read the new tag, producing `started-as:v0!` | Saves the old tag and produces `started-as:v0`. Owning the result may allocate |

[C01](../bench/safety/cases/C01.rs) is a separate case with a compiler suggestion. The earlier first choice printed `done` before `logging`. The new build changes the private helper to borrow a `&str`.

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

The [new grouped sample](../bench/results/v4/everyday.json) and [individual runs](../bench/results/v4/single.json) agree on the quality counts. [Independent replay](../bench/results/v4/everyday-verified.json) left another error in one multi-error case. Across 224 individual checks, the median additional wait over Cargo was **1.936 s** on this shared machine. That leaves just 64 ms of margin against the two-second median target. Editor comparisons ran alongside the grouped checks. We let them finish before timing the 224 individual checks. Other host activity can still affect these observations. The [old grouped reports](../bench/results/v4/original-everyday.json) were rescored from the prior binary’s matching cache and [rechecked](../bench/results/v4/original-everyday-verified.json). The everyday panel heavily favors deleted copies. The [sampling notes](../bench/everyday/README.md) explain its limited relevance to ordinary overlapping borrows.

On the [12 held-out hard errors](../bench/results/v4/hard.json), both builds offered 7 and met cost on 4 under the same external estimate. The old headline of 6 used the tool’s own cost class. [Replaying 0.2](../bench/results/v4/original-hard-holdout.json) distinguishes a scoring change from a loss of two working repairs. Two first choices in 0.3 were unrated. None added a detected extra copy against a reference without one. The floor remains 40% of all 12 errors, so a passing run needs at least five. These are repeated regression checks, with no claim of a new blind study.

The [complete hard panel](../bench/results/v4/hard-all.json) covers 34 diagnostics across 30 packages, including the protected subset. Offers rose from [19](../bench/results/v4/original-hard-all.json) to 27 against a target of 24. The new build found the same 27 alone and together. Every gap had guidance. First repairs within estimated cost increased from 13 to 16, including 9 that differed from compiler hints. Eight were unrated. One first choice added an explicit copy where the reference did not. A developer seeking the lowest-cost repair still needs to compare alternatives.

## Paired performance

[W1–W5](../bench/results/v4/scale.json) and [W6](../bench/results/v4/published.json) ran on Linux x86-64 with four CPUs and 16 GiB available to the container. Each row has one first analysis with warm Cargo dependencies, then 20 warm pairs. The first, median and nearest-rank p95 values below are elapsed seconds. The last column is the median time to show a saved patch in milliseconds.

| Project | First | First output | Cargo median | BorrowMap median | BorrowMap p95 | Warm rustc calls | Show ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| W1 · Store and app | 0.660 | 0.084 | 0.058 | 0.467 | 0.509 | 6 | 2.7 |
| W2 · Six moves and a type error | 0.581 | 0.114 | 0.085 | 0.484 | 0.543 | 5 | 3.3 |
| W3 · 12 related crates | 0.959 | 0.119 | 0.063 | 0.637 | 0.753 | 16 | 3.8 |
| W4 · JSON and syntax parsing | 1.122 | 0.204 | 0.103 | 0.826 | 0.978 | 6 | 2.8 |
| W5 · Tokio and Serde | 1.196 | 0.132 | 0.099 | 0.774 | 0.848 | 6 | 2.7 |
| W6 · Published tokio-util 0.7.20 | 1.560 | 0.348 | 0.202 | 0.790 | 1.069 | 3 | 7.6 |

The W3 library trial required evidence for all 12 packages. No `show` command invoked rustc. A separate [PATH-isolation test](../cli/tests/apply.rs) runs the executable with no Cargo available. W6 checks the 97 files from the published package before and after removing a required sender-handle clone in a temporary checkout. Applying the first fix restored the exact original files and the package passed `cargo check --locked --features rt`. That induced error provides a check on round-trip integrity only.

**Disk trade-off.** W4 took 87.5 ms on a warm clean build, created no scratch directory and retained 0.33 MB after its first failing run. The target of under 10 MB concerns that first retained size only. The last column measures the retained cache after 20 warm pairs and one additional check. The preceding column gives the [earlier build’s result before cleanup](https://github.com/occarjlg6/borrowmap/blob/714a2570e1bd2b5afa73b3c33f7f0520716c3e6d/docs/Results.md#paired-performance) on the same workloads.

| Dependency workload | Copied registry units | Sampled temporary peak | Retained before cleanup | Retained now |
| --- | ---: | ---: | ---: | ---: |
| W4 | 19 | 33.66 MB | 17.64 MB | 0.33 MB |
| W5 | 17 | 47.77 MB | 13.80 MB | 0.56 MB |
| W6 | 17 | 50.86 MB | 40.44 MB | 5.09 MB |

The [sampler](../bench/scale/README.md) sums logical file lengths approximately every 10 ms. It can miss brief peaks and cannot distinguish shared filesystem blocks. Copies keep the developer’s own registry artifacts separate from writable trial files. Cargo also retains incremental build products. Capacity planning must account for both. Older Cargo layouts may fall back to a cold build. No general speedup factor follows from this machine.

### Reading a large offline report

The [browser test](../cli/tests/view.cjs) generated a 2,500-line Rust file with three independent errors. In headless Chromium, the first two sets of six loads reached 448 ms under competing load and 336 ms on a quieter run. Both missed the 250 ms target. After simplifying the system font choices and using standard weights, the six loads took **131, 159, 175, 166, 126 and 151 ms** in light and dark mode at 1,440, 900 and 600 pixels respectively. Interaction tests passed at eight widths from 320 through 1,920 pixels.

Run `BORROWMAP_PERF=1 node cli/tests/view.cjs` with Playwright and Chromium installed. This measures `setContent` through the first layout of the generated page in an existing browser. It excludes compilation, browser launch and filesystem access. The timings describe this host and can vary with load, fonts and hardware.

## Reproduction and limits

The comparison uses the reviewed [0.2 source](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7/cli) and [0.3 executable source](https://github.com/occarjlg6/borrowmap/tree/6cac64d925bc2f5031331be953c4c0e459075dc6/cli). Repair selection was [frozen at 2cdeaa2](https://github.com/occarjlg6/borrowmap/tree/2cdeaa26ed7f6bedd3b335d66feec77262a2efa6/cli) before measuring the second ten project examples. Subsequent CLI changes isolated incompatible saved reports, cleaned up partial compiler data and simplified font selection for the offline report. The Rust compiler and Cargo were both 1.100.1. Python was 3.12.14. [Native CI](https://github.com/occarjlg6/borrowmap/actions/runs/49421401888) exercised Linux, macOS and Windows, covering CLI commands, filesystem behavior, the schema and the safety matrix. The Linux job also checked the minimum supported Rust version, 1.89. The [terminal tests](../cli/tests/progress.py) verify slow progress, quiet machine output and 80×24 and 120×40 layouts.

Use `python3 bench/evaluate.py` to verify the [saved measurements](../bench/results/v4) without running Cargo. The reader checks digests, versions, counts, paired input identities and the regression criteria. It recomputes the cost decision for every passing example, and checks every recorded timing pair against the medians and 95th percentiles. A single compiler call during a saved preview invalidates that performance result. Only the output paths and binary arguments of recorded shell commands were made portable. No project source from users is in the archive.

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

The [published-package run](../bench/scale/README.md#optional-published-package), [unmodified source and language-server comparisons](../bench/real/README.md) and [cross-version output replay](../bench/safety/README.md#replay-across-versions) have separate commands. Supply the older executable to the same scripts with `--binary` or the documented positional argument. The archive combines measurements for one compiler and executable per version. No participant or field performance is inferred from these tests.
