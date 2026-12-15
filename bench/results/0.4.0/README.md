# Recheck the BorrowMap 0.4.0 measurements

These are regression results for the [private CLI at 25cbf57](https://github.com/occarjlg6/borrowmap/tree/25cbf57c393d4a20d2d313728fe699e5667d0038). Read [the review](../../../docs/Review-0.4.md) for what changed, how the checks work and which targets remain open. The [scorecard](scorecard.json) includes the command-line build, the three native jobs and the separate paired workspace comparison. That comparison used the revisions named in its own row.

## Verify the archived scores without building Rust

Run the following from the repository root with Python 3.10 or later. This invokes the existing scorer on the recorded aggregates, checks the counts, binary identity, cost classifications and timing pairs, and confirms that the results agree with the recorded verdict. A successful replay means the file agrees with its inputs. The command prints every missed target.

```sh
python3 -B bench/results/0.4.0/replay.py
```

Running `python3 -B bench/evaluate.py` without flags still replays the [historical 0.3.0 archive](../v4). Adding this archive leaves the evaluation scripts, thresholds and earlier measurements intact.

## What the inputs measure

| Files | Evidence |
| --- | --- |
| `everyday.json`, `everyday-verified.json` and `single.json` | A grouped analysis of induced ownership errors, a separate isolated compiler replay of the first grouped offers, and the same changes run one at a time for latency. The three counts overlap. |
| `dev-0.3.0*.json` and `dev-0.4.0*.json` | The two independent development runs on 437 changes that triggered 480 ownership diagnostics. The `-verified` files contain the separate compiler replay. The recorded development timing uses grouped analyses outside the protected latency comparison. |
| `upstream.json` | A separate compile-only control on 40 unmodified upstream examples. These correspond to the 40 executable reductions. |
| `hard.json` and `hard-all.json` | The protected sample and the full panel, each compared in single projects and in a workspace. The smaller panel is part of the larger one. |
| `safety.json` | Outcomes of fixed behavioral and workflow checks. |
| `real.json`, `changes.json` and `replication.json` | Forty controlled behavioral reductions and two groups of ten project-change analogues. The harder target requires behavior, cost and a different edit from the compiler suggestion on the same case. |
| `guard-observations.json` | Behavioral checks on lock and dynamic borrow transfers. Nine before and after comparisons plus eight further controls. An empty list means no numbered edit. A null before field means that version was not tested on the additional case. |
| `paired-trials.json` | Timings and command counts for 15 paired development cases, including all numbered patch IDs, kinds and tiers in presentation order. The early revisions are identified inside the file. |
| `scale.json` and `published.json` | Six [latency and integrity workloads](../../scale/README.md), each with 20 timed warm pairs. The published package round trip earns no repair-quality credit. |

The scorecard also includes [the native run](https://github.com/occarjlg6/borrowmap/actions/runs/49593693658) with version and test counts from the job logs. Its `platform_measurements` and `local_workspace` fields retain individual times and medians for the generated workspace, including the reduced Cargo selection. The hosted jobs ran on Apple Silicon macOS and x86-64 Ubuntu for that exercise. All three jobs exercised the CLI, guide, protocol, native checks, safety suite and twenty simultaneous errors. The SQLite and Chromium checks ran on Linux. The `unit_only_comparison` shows the speed and coverage of an explicit unit-only policy on the same faulty program, followed by a separate check of the negative doctest. The `selected_target_timing` entries retain the phase times for the individual `--tests` and `--all-targets` trials. The `paired_workspace` comparison uses earlier commits as labelled. The 23 evaluation criteria and the reviewers’ additional performance proposals are separate.

The archive retains summary statistics, test identities and timing pairs. It excludes the source copies, developers’ workspaces, individual protected mutations and build caches. Archived command paths use repository-relative paths or paths relative to `bench/hard` for `run.py`. Paths in the commands are the only fields normalized during export. The `dev-0.3.0` command refers to an executable from a separate checkout named `borrowmap-0.3.0` alongside this one.

The release observations check the value and a second non-blocking acquisition independently of BorrowMap. The [automated Rust regressions](../../../cli/tests/lab.rs) and [Tokio variants](../../production/ledger.py) exercise the underlying contracts. The labels `old` and `new` in the timing file compare two intermediate 0.4 builds on an identical set of inputs. For `syn` take six evenly spaced rows of the development split. For Tower, Tokio and regex-automata filter to rows containing `E0507` or `E0382` and take three each. For sample index `i` out of `n` use row `floor(length × i / n)`. Warm the workspace and alternate the order of the builds. The `wall` field is elapsed seconds. The `cargo` field is the command count in the trace. Neither of these additional panels changes the technical thresholds.

## Run the experiments again

Run the commands below from the repository root on a trusted machine. Cargo can execute project build scripts and the behavioral checks can run tests. See [the full evaluation procedure](../../../docs/Results.md#reproduction-and-limits), [package preparation](../../everyday/README.md) and [the published-package instructions](../../scale/README.md#optional-published-package). With the inputs and packages cached, run these two commands separately on an idle host.

```sh
CARGO_NET_OFFLINE=true python3 -B bench/evaluate.py --repeat --holdout --singletons --gate
CARGO_NET_OFFLINE=true python3 -B bench/scale/run.py cli/target/release/cargo-borrowmap --repeats 20 --cases W6 --output bench/.cache/published.json
```

A missed technical target makes the first command exit with status `1` after printing the scorecard. It writes working data under ignored cache paths. The original measurements in this folder remain unchanged. The review reran the same protected panels used for earlier measurements. It supplies regression evidence. A public release decision still needs an independent operator, real use and a decision about licensing.
