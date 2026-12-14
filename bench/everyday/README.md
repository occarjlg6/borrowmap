# Everyday ownership errors

This benchmark measures the Rust command on small edits to published code. Every retained edit failed a real compiler check **in isolation** with ownership diagnostics only. The package's original source compiles and supplies a reference fix. These are artificial edits in real code. The frequencies say little about how often developers encounter each problem.

Read the [current evaluation](../../docs/Results.md) first. The tables here preserve the old sampling and compiler results. Of 726 original errors, 503 were `E0507` and fewer than 1% were `E0502` or `E0499`. The [balanced panel](../real/README.md) gives the latter two half the weight.

## Reproduce

Run from the repository root with Python 3.12 or newer and a Rust toolchain. The scripts use the Python standard library. The recorded run used Linux x86-64, rustc and Cargo 1.100.1, and the release build from `d4e1cb0`. Use a fresh checkout for a new compiler or sampling policy. Compilation executes third-party build scripts and procedural macros. Use a disposable environment without credentials.

```sh
cargo build --manifest-path cli/Cargo.toml --release --locked
python3 -m unittest discover -s bench/everyday
python3 bench/everyday/run.py --collect --floor
python3 bench/everyday/run.py --split dev
```

The collection command verifies crates.io archives, prepares lockfiles, checks clean packages, generates mutations and evaluates all structured compiler suggestions. This can take a long time. Rerunning the same command resumes the cached collection. The initial fetch and dependency preparation use the network. Every measurement uses Cargo's `--locked --offline`. Raw reports, source, edits and build caches live under ignored `.cache/`. Only aggregate scores and a source-free baseline ledger belong in the repository.

**For the independent evaluator at a phase boundary**, use the frozen build with the following command. The dev run is the usual choice for engineering work. Avoid inspecting individual holdout records during development.

```sh
python3 bench/everyday/run.py --resume --workers 2 --split holdout --only just syn hyperfine hyper h2 clap_builder regex-syntax regex-automata tokio tower
```

All ordinary runs now write to `.cache/results/`, preserving the historical files in `results/`. Use `--out path.json` to choose a destination. Use `--through 0` for an actual CLI run limited to compiler hints, or `--through N` to include families up to N. The additional `projected` rows filter accepted fixes in the measured report by family, keeping the original order. They do **not** rerun search or measure latency. A separate run may differ due to candidate deduplication and compiler batching.

`--resume` reuses measurements for identical binary hashes, tool versions, families and mutation groups. Omit it for new timings. Each score file gives the full command, binary SHA-256 and tool versions. The runner defaults to two Cargo build jobs and `CARGO_PROFILE_DEV_DEBUG=0` unless already set. Workers operate on separate roots and serialize members of the same workspace.

## Sampling and known limits

* [pins.json](pins.json) fixes the package versions, archive checksums, and feature flags. The standalone targets are just, hyperfine and syn. Four workspaces combine related published packages, preserving their normalized manifests and using [pinned workspace locks](locks/). The pairs are regex-syntax and regex-automata, clap_builder and clap_lex, hyper and h2, and tokio and tower. clap_lex is a companion only. Four measured targets use asynchronous Rust. These are constructed multi-member workspaces. Registry dependencies retain their published resolution. The harness selects one member per check, so these results do not demonstrate cross-member API repair.
* [mutate.py](mutate.py) proposes seven changes in production source. It removes a clone, a loop borrow, an `.as_ref()`, a call argument borrow or a closure's `move`, replaces `.iter()` with `.into_iter()`, or swaps neighboring statements. Restoring a borrow has reference class 0, restoring statement order or moving captures has class 1, and restoring a clone has class 4. Selection uses hashes of package, relative path, byte offset and operation. It never uses the tool's suggestions.
* For just we try up to 45 edits per kind individually. For the other targets [collect.py](collect.py) screens up to six groups per kind, with at most 48 independent function regions per group. It proposes up to 130 edits per clone or iteration kind, 300 for syn clones, and 45 for the remaining kinds. The screen may miss errors, especially outside recognizable function bodies or if another type error suppresses borrow checking. [verify.py](verify.py) then replays each survivor by itself. Only actual, isolated diagnostics enter the results.
* [sample.py](sample.py) records the primary span of every error and tries **every structured replacement**, including multipart suggestions and uncertain applicability. Messages without edits are excluded. An edit that exactly restores the already compiled package reuses that successful result. Repeated identical suggestions for an edit share one compile. Other local edits must pass the entire selected package on their own. External edits are counted separately. The source-free [ledger](results/baseline.jsonl) gives each mutation's stable identifier, split, reference class, errors, and a list of hint tuples containing the zero-based error index, rustc applicability, outcome and exact restoration flag.
* [floor.py](floor.py) sorts each package's eligible cases by SHA-256 of `borrowmap-split-v1:` followed by the mutation identifier. The first third, rounded up per target, is held out. The split is by mutation, so related functions can appear on both sides. Archive pins and the source-free ledger make drift detectable. The split relies on evaluator discipline. It does not enforce access controls.
* [measure.py](measure.py) checks the selected package once with each tool before timing. A batch groups edits in distinct lexical function regions with stable line counts. A plain check must reproduce the exact multiset of isolated primary file, line, column and error code tuples. If it differs, the harness retries smaller groups. A mismatch on a singleton aborts the run. `--batch 1` measures one edit at a time.
* [score.py](score.py) counts **Read** per compiler diagnostic. The other quality metrics use one vote per edit. **Offered** requires an eligible repair. **Cheapest** compares the first offered recommendation in report order across the edit’s diagnostics with the reference. New runs use the [changed-token rubric](../cost.py) and ignore the CLI’s declared class. Unrated changes receive no cost credit. **Worse** counts a newly detected explicit copy when the reference does not copy. **New** counts a Cheapest recommendation whose byte effects differ from every printed suggestion on that edit. **Exact** requires recovery of the original bytes with all other mutations left intact. The CLI judges local progress while other errors remain. Acceptance does not imply every diagnostic of a multi-error edit has disappeared, or that behavior is preserved.
* **Wait** is median wall time added by the full command over a plain JSON Cargo check, paired on the same mutation group. Each invocation gets one vote. No division by group size is performed. A grouped wait measures many simultaneous diagnostics and includes contention from concurrent builds. Use a singleton run on an idle machine to assess interactive latency.

## Historical measurements

The following sections describe earlier builds and their original commands. Use [the previous revision](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7) to reproduce them. Some examples explicitly name tracked output files. Use a disposable checkout. Current and historical cost scores use different rubrics.

## Independent compiler floor

`python3 bench/everyday/run.py --collect --floor` produced [baseline.json](results/baseline.json) and [baseline.jsonl](results/baseline.jsonl). The summaries below are regenerated from the cached records by `python3 bench/everyday/run.py --floor`.

| Split | Mutations | Isolated errors | Hints that compile / total | Mutations with a compiling hint | Exact restorations |
| --- | ---: | ---: | ---: | ---: | ---: |
| Development | 437 | 480 | 436 / 540 | 387 | 309 |
| Held out | 224 | 246 | 215 / 272 | 197 | 170 |
| All | 661 | 726 | 651 / 812 | 584 | 479 |

The same command gives 437 reference clones in 661 edits. This makes the set copy-heavy. Inspect the hard benchmark as well before drawing conclusions about usefulness.

The first five mutation kinds on just 1.48.0 produced 79 failing edits out of 225, 87 errors and 57 exact compiler restorations. The second review (§2.3) reported 83, 92 and 66 on rustc 1.97.0. Its companion scripts and exact sample were unavailable. This independent reconstruction **misses the two-case replication tolerance**. The baseline above is the comparator for this sample.

## Frozen build results

The independent evaluator ran [d4e1cb0](https://github.com/occarjlg6/borrowmap/tree/d4e1cb0282af79c0c7476664ee8d03fca9dbe65f/cli), release binary SHA-256 `f0a8184374f8c6f17790eee139dea21d001b924341946909732919e552b488a8`. Rebuilding in a different path may change the binary hash.

The [development](results/dev.json) and [held-out](results/holdout.json) results used the following commands. The development run reused completed groups from the same binary on separate package roots. Both timing samples include contention from other builds.

```sh
python3 bench/everyday/run.py --resume --workers 1 --split dev --only syn just hyperfine hyper h2 clap_builder regex-syntax regex-automata tokio tower
python3 bench/everyday/run.py --resume --workers 2 --split holdout --only just syn hyperfine hyper h2 clap_builder regex-syntax regex-automata tokio tower
```

| Split | Read | Offered | Cheapest | Worse | New | Exact | Added wait, grouped |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Development | 480/480 | 408/437 | 407/437 | 1/437 | 66/437 | 361/437 | 5.675 s over 35 pairs |
| Held out | 246/246 | 211/224 | 211/224 | 0/224 | 30/224 | 193/224 | 9.926 s over 18 pairs |

Filtering those same held-out reports to compiler hints alone gave 203 offers, 184 at or below reference cost and 19 copies where the reference avoids a copy. Filtering to hints plus family 1 gave 208 offers, all within reference cost. The final result therefore owes most of its gain on this sample to borrowing edits. The `projected` values describe which recommendations survived filtering. Independent timing by family requires separate `--through` runs.

### Does the first offer fix the entire edit?

Run [confirm.py](confirm.py) **after** the grouped runs finish. This second check reconstructs each first recommendation in isolation, undoing byte shifts caused by other mutations. It reuses the known-clean reference or the corresponding isolated compiler-hint result only for identical source bytes. Every other recommendation gets a fresh package check. It keeps both the original local acceptance and this stricter verdict.

```sh
python3 bench/everyday/confirm.py --split dev
python3 bench/everyday/confirm.py --split holdout
```

| Split | First offers | Clean package | Clean and within reference cost | Clean and New | Hints alone, clean and within cost |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Development](results/dev-verified.json) | 408 | 407 | 406 | 66 | 345 |
| [Held out](results/holdout-verified.json) | 211 | 210 | 210 | 30 | 183 |

On each split, one accepted first recommendation left another error from the same mutation. Each of those edits originally caused several diagnostics. All accepted first recommendations for single-diagnostic edits passed the isolated check. A clean check establishes type correctness for the selected package and flags. It cannot certify runtime behavior.

### Timing one mutation

The preselected development panel uses the first two mutations per target in the same split order, and a separate first-five sample on just. Run the following sequentially on an idle machine, with warmed dependencies and a clean source cache.

```sh
python3 bench/everyday/run.py --split dev --limit 2 --batch 1 --out bench/everyday/results/singletons.json
python3 bench/everyday/run.py --split dev --limit 5 --batch 1 --only just --out bench/everyday/results/just-singletons.json
```

The [cross-package panel](results/singletons.json) measured **1.740 s** median added wait over 20 paired runs. The [just panel](results/just-singletons.json) measured **1.778 s** over five. Both meet the two-second target on these warm samples. Four package medians in the broader panel exceeded it, including h2 at 3.640 s. Two samples per target cannot establish tail latency. The just panel repeats its first two mutations from the broader panel and is reported separately.

## Installed CLI regression check

The independent evaluator reused the held-out split on [1dcfa52](https://github.com/occarjlg6/borrowmap/tree/1dcfa52bd8b8ee78860b7521e22acb3031a5b084/cli) after changes to feature selection, incomplete checks and diff context. The installed binary had SHA-256 `34bf3fd561fb508671d737bcb30b84d534884e58e5d05d3daac0f27471dfe720`. This repeat checks for regressions on the same inputs. It does not supply a second independent sample.

From the benchmark checkout, point `HARDENED` at a checkout of that CLI revision. The local install directory is ignored. The initial scores and singleton samples above remain tied to the earlier frozen binary.

```sh
cargo install --locked --path "$HARDENED/cli" --root bench/everyday/.cache/install
python3 bench/everyday/run.py --resume --workers 2 --split holdout --only just syn hyperfine hyper h2 clap_builder regex-syntax regex-automata tokio tower --binary bench/everyday/.cache/install/bin/cargo-borrowmap --out bench/everyday/results/holdout-final.json
python3 bench/everyday/confirm.py --report bench/everyday/results/holdout-final.json
```

The [installed CLI results](results/holdout-final.json) matched the earlier quality counts for every target. Read was 246/246, Offered and Cheapest were 211/224, Worse was zero, New was 30, and Exact was 193. The [independent check](results/holdout-final-verified.json) confirmed 210 first offers cleaned the package, with one multi-error mutation still failing. The median added wait was 6.191 s over 18 grouped pairs. Build contention differed between runs, so the timing difference alone does not establish a speedup.

### Full isolated holdout

This latency measurement runs one mutation per invocation and one package at a time. It uses the same held-out split and installed binary, warms both tools once per target and collects fresh timings without `--resume`.

```sh
python3 bench/everyday/run.py --split holdout --batch 1 --workers 1 --binary bench/everyday/.cache/install/bin/cargo-borrowmap --out bench/everyday/results/holdout-singletons.json
```

The [full isolated run](results/holdout-singletons.json) measured **1.660 s median added wait** across all 224 paired checks. The median for just was 1.711 s. Nine of the ten package medians met the two-second target. Tokio took 2.741 s. For every target, the quality counts matched the grouped installed run above. This measures a warm edit and check cycle. Cold dependency compilation and tail latency remain separate questions.
