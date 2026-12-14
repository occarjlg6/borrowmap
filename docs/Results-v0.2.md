# BorrowMap evaluation · 14 December 2026

> Historical record from [the reviewed 0.2.0 revision](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7). Use that revision for the commands below. The [current report](Results.md) separates compiler evidence, observed behavior and external scoring.

**Decision for the owner:** try the private Cargo command during normal work. The strongest evidence is in difficult cases where a compiler hint alone did not help. It is still a repair search with limited coverage. The [field gates](Field-study.md) are open.

## What changes in practice

In the [Store sample](../cli/fixtures/store-workspace), `catalog` is read by a different crate, then mutated, then the returned label is printed. The callee’s signature appears in the report alongside the caller. Removing its unnecessary lifetime tie preserves the order of the read and write. Moving the write above the call can change which SKU text is printed for a previously unknown item. An owned copy may allocate. The command displays that choice without requiring a source upload.

After `cargo install --locked --path cli`, run `cd cli/fixtures/store-workspace && time cargo borrowmap --offline`. The installed command produced three accepted proposals in 0.57 seconds on a warm Linux run. The initial exit status was 1 as expected. In a disposable copy, `cargo borrowmap apply 1` followed by `cargo check --workspace --locked --offline` passed. The fixture also contains an unrelated failing price test. `cargo borrowmap --tests --offline` records it separately. The [integration test](../cli/tests/lab.rs) checks that the proposals introduce no additional test failures.

## Reproduce the numbers

From this checkout, `python3 bench/evaluate.py` checks the stored aggregate files and prints a scorecard. `python3 bench/evaluate.py --gate` exits unsuccessfully if a technical target is missed or unknown. Neither command starts a compiler, reads the protected source fixtures or counts as user evidence.

For a new measurement, use a disposable Linux environment with a recent Rust toolchain, Python 3.12+, network access for dependency preparation and no credentials. Third-party dependencies can execute code. Run `python3 bench/evaluate.py --repeat` for development. An independent evaluator at a phase boundary can run `python3 bench/evaluate.py --repeat --holdout --singletons --gate` to build the command, prepare the pinned sources, check compiler suggestions, measure both corpora, replay the grouped recommendations and time every protected mutation individually. This is a long run. New summaries go under the ignored `bench/.cache/`. The source archives and build cache live under `bench/everyday/.cache/`. Use a fresh checkout for a new compiler.

The original blind run used [d4e1cb0](https://github.com/occarjlg6/borrowmap/tree/d4e1cb0/cli). A second run of [1dcfa52](https://github.com/occarjlg6/borrowmap/tree/1dcfa52/cli) checked the fixes to Cargo feature selection, incomplete build streams, conditional sites and diff size. The recorded compiler was Rust 1.100.1 on Linux x86-64. Exact compiler identities, binary hashes and commands are in the linked score files. Separate evaluator agents selected and ran the protected cases. A repeat on these cases is a regression check. Use a fresh split for another blind development cycle.

## Everyday code

The [collection command](../bench/everyday/README.md) is `python3 bench/everyday/run.py --collect --floor`. Its [ledger](../bench/everyday/results/baseline.jsonl) records 661 qualifying edits across 10 pinned packages, yielding 726 isolated ownership errors. Each accepted mutation broke compiling published code. Four multi-member workspaces were assembled for the benchmark and four targets use asynchronous Rust. This is synthetic breakage, with 437 reference clones. Rates on real work may be quite different.

The denominators matter. Read counts individual diagnostics. The remaining everyday measures count mutations because one edit can produce multiple diagnostics. A tool can resolve a target error and leave another error in the same mutation.

| Installed build | Read | Offered | At or below reference cost | Extra copy | New | Median added wait |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Grouped](../bench/everyday/results/holdout-final.json) | 246/246 | 211/224 | 211/224 | 0 | 30 | 6.191 s per invocation |
| [One mutation at a time](../bench/everyday/results/holdout-singletons.json) | 246/246 | 211/224 | 211/224 | 0 | 30 | 1.660 s per invocation |

The [full isolated run](../bench/everyday/README.md#full-isolated-holdout) used `python3 bench/everyday/run.py --split holdout --batch 1 --workers 1 --binary bench/everyday/.cache/install/bin/cargo-borrowmap --out bench/everyday/results/holdout-singletons.json`. All 224 warm check pairs were measured. The median for `just` was 1.711 seconds. Tokio was the only target with a median above two seconds, at 2.741 seconds. Use `python3 bench/evaluate.py --gate` to check the stored targets. This does not measure a cold first build.

The [isolated replay](../bench/everyday/results/holdout-final-verified.json) ran with `python3 bench/everyday/confirm.py --report bench/everyday/results/holdout-final.json`. Out of 224 mutations, 210 first recommendations restored a compiling package at or below reference cost. The compiler-only projection achieved 183. One accepted proposal left a sibling diagnostic. Exact restoration, cost parity and a clean check are distinct measurements.

The first blind [grouped run](../bench/everyday/results/holdout.json) produced the same quality counts with a 9.926 second median over 18 grouped checks under load. The [development run](../bench/everyday/results/dev.json) offered repairs on 408 of 437 edits. [The timing panels](../bench/everyday/README.md) measured 1.740 seconds added across 20 development edits and 1.778 seconds across five `just` edits. Those small samples do not establish tail latency. Grouped invocations ask for many more proposed repairs. Concurrent build load differed across measurements.

## Difficult cases

The [hard evaluator](../bench/hard/README.md) uses 30 hand-written cases with 34 compiler errors, including 18 original reductions of reported Rust problems. Every reference repair must compile. Each proposed successful patch is replayed independently. From `bench/hard` with `BINARY` set to the installed executable, run `python3 run.py --binary "$BINARY" --split holdout --gate --output holdout-final.json`.

| [Installed check](../bench/hard/holdout-final.json) | Read | Offered | At or below reference cost | Extra copy | New | Added wait |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Independent libraries | 12/12 | 7/12 | 6/12 | 0 | 4 | 0.2123 s median |
| One workspace | 12/12 | 7/12 | 6/12 | 0 | 4 | 1.5024 s total |

The two modes offered repairs for the same diagnostics. Nine accepted alternatives survived independent replay. Five errors received guidance only. The sample is small. A single additional success or miss materially changes the rate.

The [old tool](../bench/hard/legacy.json) offered 2 of 14 repairs individually and zero together on the reconstructed seed. The [first frozen build](../bench/hard/seed-scores.json) offered 10 of 14 in both modes. See the [old and new commands](../bench/hard/README.md) and [measured development ladder](../bench/hard/ladder-frozen.json). The everyday family comparisons are projections from recorded candidates. The hard development ladder runs the cumulative family levels through the CLI.

## What remains unproven

- The second review’s companion scripts and input archive were unavailable. The [reconstructed first five mutation kinds](../bench/everyday/README.md) on `just` gave 79 edits, 87 errors and 57 exact compiler restorations. Fable reported 83, 92 and 66 on Rust 1.97.0. This misses the requested two-case replication tolerance. The reconstructed seed exercises the reported patterns independently. It is not the original benchmark.
- Cost class comes from the tool’s own diff classifier. It estimates design tradeoffs. Exact-text novelty can count formatting differences. Compilation does not prove equal output, memory use, allocation count, latency, thread scheduling or compatibility with callers outside the selection. No productivity multiplier has been measured.
- Production use on real projects, Windows and macOS, very large workspaces, generated code and custom test runners need more evidence. No VS Code release, paired assistant trial, external sessions or package publication has taken place in this phase.

## Other checks

| Command | Observed |
| --- | --- |
| `cargo fmt --manifest-path cli/Cargo.toml --check` and `cargo clippy --locked --manifest-path cli/Cargo.toml --all-targets -- -D warnings` | Passed |
| `cargo test --locked --manifest-path cli/Cargo.toml` | 41 tests passed. The optional compiler-source corpus was run separately. |
| `cd cli && node tests/rustc-ui.mjs /path/to/rust stable beta` | 871 compiler programs per toolchain. The reader test passed on both. Use rust-lang/rust at `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, directories `tests/ui/borrowck` and `tests/ui/nll`. This samples diagnostics and does not run Rust’s full test harness. |
| `node cli/tests/view.cjs` | Offline Chromium passed six widths, both color schemes, keyboard, clipboard, diagnostics and untrusted input. |
| `python3 -B -m unittest discover -s bench/everyday` and `python3 -B -m unittest discover -s bench/field` | Six evaluator tests and four synthetic study-log tests passed. |
| `python3 cli/tests/protocol.py` | Validated the installed CLI against the JSON schema on the sample, a clean build, unrelated errors, test results and a clean-code audit. |
