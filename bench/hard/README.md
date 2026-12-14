# Hard ownership benchmark

Does the first compiler-checked repair cost more than a developer's reference repair? Does it still appear when unrelated crates fail at the same time?

See [current results](../../docs/Results.md) for the private 0.3.0 build. The tables here preserve the earlier builds and their original scoring. Current replays use [changed tokens](../cost.py) to estimate the first numbered fix independently of the CLI. An unrecognized transformation receives no credit for cost or originality. This strict treatment includes statement swaps with the same token counts.

## Reproduce the compiler baseline

From this directory, with Python 3.10+ and Rust 1.100.1, run

```sh
python3 run.py --split all --verify-only --output last.json
```

[Verification](verification.json) records the toolchain versions, corpus digest and counts. This command checks 30 failing libraries and 30 hand-written repairs, separately and as a workspace. The failing versions give 34 errors. The compiler prints 11 edits, of which 9 resolve their target without adding an error.

- The first twelve cases reconstruct the situations, error codes and multiplicities from Fable's second review, §2.4. The original source and patch files were unavailable. These are independent implementations of those situations.
- The other eighteen are newly written reductions of problems reported to rust-lang/rust. Each `origin` links to the corresponding regression test at a pinned revision. These examples exercise reported mistakes in small, dependency-free crates. They do not measure their frequency in real projects.
- Each entry has a failing `before`, expected `codes`, compiling `after`, a short rationale and the reference cost `rank` from §3.3. In ascending order the classes are borrowing, ending a borrow earlier, narrowing a callee's requirements, extracting a value or splitting access, copying, then changing the design. These rankings are judgments about the chosen reference.

## Keep the evaluation independent

Run the development split while changing the tool. Only the independent evaluator should inspect or run the held-out split at the end of a phase. The `seed` and `all` selections also include held-out inputs. Do not copy any of these crates into tests or generators.

```sh
cargo build --locked --release --manifest-path ../../cli/Cargo.toml
python3 run.py --split dev --details
python3 run.py --split dev --ladder --output last.json
```

The development run reads only `dev.json`. The two strata are the reconstructed seeds and the extra cases. Within each, the lowest third by SHA-256 of `borrowmap:hard:v1:` followed by the case ID belongs to the holdout. The runner checks membership and stores a hash of the selected rows. The separation is procedural, since the repository includes the fixtures. Use fresh private cases for future blind evaluations after inspecting this set.

The [development ladder](ladder.json) starts with compiler edits alone and adds the eight candidate families cumulatively in §4 order. The first ladder was measured before the release freeze on binary `d9e04865` and is a development record. The release scores below use the frozen build. Use `--max-family N` to isolate one level, or `--workspace-only` for a faster exploratory run. The latter cannot measure per-package latency or parity.

## Historical commands and results

Use a disposable checkout of [the original measurement revision](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7) for the following commands. Several name tracked output files explicitly. The current [evaluation driver](../evaluate.py) writes to ignored storage instead.

## Compare with the old laboratory

Build the old CLI in a checkout of [iamjose at 4714be0](https://github.com/occarjlg6/iamjose/tree/4714be019b8fa6dd3b3fd4b95d9c9dab20b91872/tools/borrowmap), then run from this directory.

```sh
cargo build --release --locked --manifest-path "$OLD/tools/borrowmap/cli/Cargo.toml" --target-dir "$OLD/target"
BINARY="$OLD/target/release/cargo-borrowmap"
python3 run.py --split seed --legacy --binary "$BINARY" --output legacy.json
```

The [old laboratory](legacy.json) offered repairs for 2 of 14 diagnostics in isolation and 0 of 14 together. The old CLI omitted machine-readable cost, so the evaluator recognizes the old field, signature and reordering titles, detects explicit copies, and leaves unrecognized fixes above the cost ladder. The current CLI supplies its own class.

## Evaluate a frozen binary

The independent evaluator tested [CLI revision d4e1cb0](https://github.com/occarjlg6/borrowmap/tree/d4e1cb0282af79c0c7476664ee8d03fca9dbe65f/cli). Set `FROZEN` to a checkout of that revision and run from this directory. The tested binary had SHA-256 `f0a8184374f8c6f17790eee139dea21d001b924341946909732919e552b488a8`. Builds at other paths or with different toolchains may have a different digest.

```sh
cargo build --locked --release --manifest-path "$FROZEN/cli/Cargo.toml"
BINARY="$FROZEN/cli/target/release/cargo-borrowmap"
sha256sum "$BINARY"
python3 run.py --binary "$BINARY" --split holdout --gate --output holdout-scores.json
python3 run.py --binary "$BINARY" --split seed --output seed-scores.json
python3 run.py --binary "$BINARY" --split dev --output dev-scores.json
python3 run.py --binary "$BINARY" --split all --output all-scores.json
```

| Split | Read | Offered | Cheapest | Worse | New | Wait alone | Wait together |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Held out](holdout-scores.json) | 12/12 | 7 | 6 | 0 | 4 | 0.5153 s | 4.0478 s |
| [Reconstructed seed](seed-scores.json) | 14/14 | 10 | 10 | 0 | 10 | 0.949 s | 8.5161 s |
| [Development](dev-scores.json) | 22/22 | 12 | 11 | 0 | 6 | 0.3254 s | 4.1836 s |
| [All](all-scores.json) | 34/34 | 19 | 17 | 0 | 10 | 0.2807 s | 5.5154 s |

All counts above are direct measurements. The same errors had offers in both modes. The seed overlaps both the development and held-out splits. Only the held-out row decides the gate.

The held-out run passed. Of 12 errors, 7 had an independently replayed offer and 6 had a first repair in the reference cost class or below. Only 3 first repairs matched the chosen reference text exactly. Four first repairs were cost-competitive and absent from the compiler’s edits. All 5 errors without an offer came with guidance. The gate measures whether guidance exists, without judging its quality.

The gate requires every held-out diagnostic to be read, a repair for at least half, a first repair no more expensive than the reference for at least 40%, guidance for the remainder and a median added wait of at most five seconds. The same diagnostics must have offers in both modes. Scores are written even on a missed threshold. No per-error data is emitted for a set containing a held-out case.

## Which families made a difference?

With the frozen binary selected above, rerun the [development workspace](ladder-frozen.json) at every cumulative level.

```sh
python3 run.py --binary "$BINARY" --split dev --workspace-only --ladder --output ladder-frozen.json
```

| Level | Added family | Offered | Cheapest | New | Accepted candidates |
| --- | --- | ---: | ---: | ---: | ---: |
| 0 | Compiler edits | 6 | 5 | 0 | 6 |
| 1 | Borrow at the use | 6 | 5 | 0 | 7 |
| 2 | Narrow field access | 7 | 6 | 1 | 8 |
| 3 | Narrow a signature | 7 | 6 | 1 | 8 |
| 4 | End a borrow sooner | 8 | 7 | 2 | 11 |
| 5 | Take or snapshot a value | 8 | 7 | 2 | 12 |
| 6 | Entry or disjoint access | 9 | 8 | 3 | 14 |
| 7 | Copy an owned value | 9 | 8 | 3 | 14 |
| 8 | Change the design | 12 | 11 | 6 | 17 |

These are direct runs of the family switches on a single build. They show incremental coverage in this order. A family can find another answer to an error for which an earlier family already found a repair. Counts of accepted candidates include those alternatives.

## Regression check on the hardened CLI

The independent evaluator repeated the held-out gate on the installed [1dcfa52 binary](https://github.com/occarjlg6/borrowmap/tree/1dcfa52bd8b8ee78860b7521e22acb3031a5b084/cli) using the same corpus. This checks for regressions after hardening. The first evaluation above remains the blind result. Set `HARDENED` to a checkout of that revision.

```sh
INSTALL="$(mktemp -d)"
cargo install --locked --path "$HARDENED/cli" --root "$INSTALL"
BINARY="$INSTALL/bin/cargo-borrowmap"
python3 run.py --binary "$BINARY" --split holdout --gate --output holdout-final.json
```

The [installed CLI passed](holdout-final.json). All counts stayed the same in both modes. Of 12 errors, it read 12, offered repairs for 7 and met the reference cost for 6. Four of those first repairs went beyond compiler edits and none added an explicit copy where the reference did not. The median added wait was 0.2123 s alone and the single workspace run added 1.5024 s. The runs used a shared host, so the timing difference alone does not establish a speedup.

## How to read the scores

The denominator is individual compiler errors, including errors without an E-code. A package can contribute several. The runner builds offline Rust 2021 libraries in temporary directories, using `cargo check -p NAME` and `cargo check --workspace --keep-going`. It never executes the examples. The legacy tool has its own workspace defaults.

| Field | Measurement |
| --- | --- |
| Read | A report case matches the compiler error's file, code, primary line, column and message. |
| Offered | At least one candidate marked `ok` passes an independent replay. Partial results do not count. |
| Cheapest | The first accepted candidate's class is at most the reference rank. |
| Worse | The first adds an explicit `clone`, `to_owned`, `to_string` or `to_vec` call where the reference adds none. |
| New | The first qualifies for Cheapest and its edited source differs from every edit printed by the compiler for this error. |
| Wait | Median wall seconds of the CLI minus a preceding plain check with matching flags. The workspace entry times a single invocation over the entire set. |

The runner copies the tested executable once and records its SHA-256. It applies the byte edits of every compiler hint and every accepted repair in a separate workspace, outside the timed interval. The target's multiplicity by code and message must fall, with no increase for any error in the same library. All libraries are independent. If replay contradicts a successful verdict, the run fails. `offered_mismatches` counts the symmetric difference in errors with offers, so equal counts cannot hide different misses.

This comparison cannot prove behavioral equivalence, allocation cost or API compatibility. Historical cost used the tool’s declared class. Current scoring ignores it. The copy detector counts explicit calls and can miss indirect copies. Exact text comparisons can count formatting differences as novel. `matching_first` reports exact reference matches separately. Latency depends on host load, caches and the number of cases. Run the same command repeatedly for performance work.
