# Production scenarios

These are independent test programs authored from the two review descriptions. They exercise real Cargo builds, tests, patch application and undo. They use no customer repositories, production credentials or network services. They cannot establish how the command will behave in an arbitrary production workspace.

Build once from the repository root with `cargo build --release --locked --manifest-path cli/Cargo.toml`. Use Python 3.10+ and a recent stable Rust compiler. Add `.exe` to the executable name on Windows. The verification scripts use temporary copies. The optional generator keeps the new directory you name. A system Cargo configuration and compiler wrapper can still influence a build.

## Dependency-free cross-crate check

```sh
python3 -B bench/production/verify.py cli/target/release/cargo-borrowmap --repeats 3
```

[The generator](workspace.py) produces 12 crates and 62 Rust files. It includes a workspace procedural macro, layered re-exports, an independent consumer of a public API, a library with a binary and a feature-gated second binary, real integration test binaries, an external fixture file, duplicated test names, an ignored test, a panic test, and Rust 2024 merged, ignored, `no_run` and `compile_fail` doctests.

[The check](verify.py) starts with a working project and counts ordinary Cargo test summaries independently. It associates each summary with a member, kind and file. A single deleted `.to_owned()` in `hub_orders/labels` creates `E0502`. The original borrowing contract means a restock must happen after reading the old label. The observed selection matters.

| Scenario | Required result |
| --- | --- |
| `--profile ci` | 568 passed and 3 ignored across 48 targets. Before the fix, skip `hub_orders` and `hub_cli`. Check the unaffected totals against Cargo. |
| Own the old label | Applies, all contract tests pass, independent `cargo test` agrees, undo restores the input. |
| Loosen the upstream lifetime | A downstream `compile_fail` doctest starts compiling. Withhold the edit, name the doctest, preserve its diff as `r1`. |
| Move the restock earlier | Withhold after 18 unit, two integration and two doctest failures. Keep both integration tests named `test_roundtrip` separate. |
| `--workspace -F hub_orders/labels --test-scope affected` | Two packages for the local repair. A library change also tests its selected dependents. Compare against a separately run seven-package Cargo selection. |
| `-p hub_orders -F labels` | The upstream change edits a member outside test scope. Withhold it even when the selected tests pass. |
| `--profile ci --test-scope affected` | A transitive package loses `hub_routing/express` during the smaller test selection. Withhold the patch and show the missing feature. |
| `--workspace --all-features` with `-- --tests` or `-- --all-targets` | 569 passed and 3 ignored after the working change. Include the gated binary and require the extra doctest pass to detect the same public contract failure. |

Each invocation prints elapsed milliseconds and sizes. The warm median excludes the first run. Full verification executes the baseline and three trials. The reduced comparison uses the union of affected members. These are different jobs from a single plain `cargo test`. Compare on an idle host, keep toolchain and flags fixed and repeat before drawing conclusions. Absolute timings are observations and do not determine test correctness.

## Catch a regression in one of two builds

```sh
python3 -B bench/production/matrix.py cli/target/release/cargo-borrowmap
```

[The matrix check](matrix.py) adds a custom `Clone` implementation to the same workspace. It changes the serial number only with `hub_cli/admin`. Removing the call compiles in both builds. The ordinary build still passes, while the admin build must name the failing unit test.

The script checks that planning leaves the project untouched, then independently runs Cargo for each build. It compares 569 passing tests across 48 targets and 570 across 49 targets, including ignored counts, package names and test kinds. Both versions of the patch must remain available for review with no apply number.

A second run adds a known failure and a test that writes a local marker if it runs. The marker must stay absent both when tests are off and when the package is excluded. The check distinguishes targets with zero tests, existing failures and new failures for each build. Finally it checks that cleanup leaves Cargo's own builds, source and lockfile intact.

## Triage 20 independent failures

The [triage generator](triage.py) combines twenty small [guide examples](../../cli/README.md) into one Cargo workspace. Each member is a binary with one intentional ownership error. From the repository root, with the subcommand installed, try the interactive route.

```sh
python3 -B bench/production/triage.py ../borrowmap-triage
cd ../borrowmap-triage
cargo borrowmap --workspace --offline --summary --verify-tests --test-scope affected --open
```

An exit status of 1 is expected. In the viewer, choose **New test failures**. Search for `remembers_old_status`. Use `show` with the current review ID to read the failed change to `order`. Clear the filters. Compare the first choices for `order` and `greeting`. Use both current numbers with the same `apply` command and report ID. The other eighteen members remain intentionally broken. Run each selected binary with `cargo run --offline -p greeting` or `cargo run --offline -p order`. Inspect `cargo borrowmap undo --dry-run` and restore both edits with `cargo borrowmap undo`.

For an automated check from the repository root, run `python3 -B bench/production/triage.py --check cli/target/release/cargo-borrowmap`. It compares all primary locations and error codes against `cargo check --keep-going`. It checks refusal of the rejected reorder, applies two independent fixes, verifies both outputs and restores all twenty source files. This is a separate navigation and recovery exercise. It does not measure comprehension or replace the test inventory of the twelve-member project.

## Tokio and SQLite

Fetch the fixture’s pinned dependencies once if necessary. Only that step may need registry access. SQLite is bundled and needs a C toolchain.

```sh
cargo fetch --locked --manifest-path bench/production/ledger-sync/Cargo.toml
python3 -B bench/production/ledger.py cli/target/release/cargo-borrowmap
```

[Ledger sync](ledger-sync/src/lib.rs) uses a generated SQL schema, an in-memory transaction, Tokio channels, a spawned task, serialization, an executable and a dependent reporter. [The integration tests](ledger-sync/tests/retry_rollback.rs) require commit after one failed attempt, rollback after exhausting retries and no charge when the retry budget is zero. They verify the exact attempt payloads, database row and receipt bytes. A successful command prints `{"id":7,"attempts":2,"committed":true}`.

[The driver](ledger.py) starts with a working control. It then introduces two independent moves in the retry loop, one inline in `tokio::spawn` and one in a helper call. For each, the compiler must issue `E0382`. The suggested per-attempt clone is intentional here. A new task needs its own payload and another attempt can still need the original. The driver requires five passing tests, applies the first change, runs ordinary Cargo with defaults and all features, checks binary output and undoes the patch byte for byte.

A second set of controls moves Tokio mutex, read and write guards into a generic helper. A subsequent non-blocking acquisition must succeed. With and without `--verify-tests`, the only numbered change saves the scalar before the transfer. The verified run must execute the five existing tests and the added release contract. Each variant checks apply, plain Cargo and undo.

Tests never contact a live service. The fixture cannot test HTTP delivery, crash recovery, idempotency, multi-connection database contention or migrations. A private source copy provides no execution sandbox for your project. Read the [trust and recovery policy](../../SECURITY.md) before running tests against external systems.

## Try the async repair by hand

Use the repository root in a POSIX shell and choose a new destination. The snippet copies the locked fixture and introduces just the spawned-task ownership error from [the automated exercise](ledger.py). It leaves the original source untouched. Python 3.10+ and a C toolchain for the SQLite build are needed.

```sh
python3 -B - <<'PY'
from pathlib import Path
import shutil
import sys

sys.path.insert(0, "bench/production")
from ledger import FIXTURE, variants

dest = Path("../ledger-retry")
shutil.copytree(FIXTURE, dest, ignore=shutil.ignore_patterns("target"))
src = dest / "src/lib.rs"
src.write_text(dict(variants(src.read_text(encoding="utf-8")))["spawn"],
               encoding="utf-8", newline="\n")
PY
cd ../ledger-retry
cargo fetch --locked
cargo borrowmap --profile ci --verify-tests
cargo borrowmap show 1
```

Run each command separately. Fetching the pinned crates may need network access. The `ci` profile requests an offline check of both members with all features. Expect status 1 from the analysis. The first attempt moves the transfer into a Tokio task. The next iteration needs it again. Look for an owned copy for each attempt, then review the tests for exhausted retries and a zero-attempt request. Both the library and its reporting consumer lack a working baseline. The checked edit passes one unit test, three integration tests and a doctest in the recorded build.

Copy the pinned apply command from your own report after inspecting the change. Verify both schema configurations and the receipt before reversing the edit.

```sh
cargo test --workspace --locked --offline
cargo test --workspace --locked --offline --all-features
cargo run --locked --offline --quiet -p ledger_sync
cargo borrowmap undo --dry-run
cargo borrowmap undo
```

Expect `{"id":7,"attempts":2,"committed":true}`. The mock rejects the first request. The second succeeds and commits one row. The exhaustion test independently checks that SQLite rolls back when the service keeps refusing.

## Measure cache retention

Use an idle machine with a release binary. The first command builds a small crate and a two-crate workspace with a build script, a binary, unit tests, an integration target and a doctest. The second takes a **trusted** local copy of `serde_json` with an existing lockfile and cached dependencies. It copies sources into a temporary directory, skipping Git data and target directories. No original project or original target is cleaned.

```sh
python3 -B bench/production/storage.py cli/target/release/cargo-borrowmap
python3 -B bench/production/storage.py cli/target/release/cargo-borrowmap --serde-json ../json
python3 -B bench/production/storage.py cli/target/release/cargo-borrowmap --compare-matrix
```

The script runs a check, tests, an audit and an audit of up to three configurations. For each job it clears the disposable cache, measures a cold and warm run, then starts low-storage mode from a clean cache. It uses `--offline`, a 900-second matrix budget and a counting `RUSTC_WRAPPER`. The wrapper counts compiler invocations with Rust inputs, including repeated trials. Each line of JSON reports seconds, compiler calls, sampled peak scratch bytes, final scratch bytes, findings and the baseline test summary when requested. Use `--budget N` to try another retention limit.

The harness samples unique logical file bytes roughly every 50 ms and checks the final count against the report. Sampling can miss transient peaks. These numbers exclude normal builds, Cargo’s registry, filesystem metadata and BorrowMap’s reports. The harness requires equal diagnostic titles, fix permissions, compiler outcomes, audit counts, test summaries and matrix statuses across the three profiles. A first run can still use dependencies already cached by the toolchain.

The third command compares two separate verified audits against one two-build matrix on the generated workspace. It records cold and warm timings, compiler invocations, test commands and disk usage. It checks the active features, patches, compiler and test results against the separate audits. The combined report keeps all changes review-only.

### Interrupt output without filling a disk

On Linux, run this check separately. It creates a temporary copy of the tutorial projects and changes the file-size limit only in each child under test.

```sh
python3 -B bench/production/short_writes.py cli/target/release/cargo-borrowmap
```

The child must report the kernel's `EFBIG` error and exit with status 2. The test compares every file in the disposable tree after a failed HTML export, two failed applies and a failed undo. It then verifies recovery with the normal limit and runs full cleanup.

For a real `ENOSPC` test, use Linux with bubblewrap and unprivileged user namespaces enabled.

```sh
python3 -B bench/production/short_writes.py cli/target/release/cargo-borrowmap --full-volume
```

This creates an empty 16 MiB tmpfs inside a private mount namespace. The host checkout is read-only. The child verifies the filesystem type, mount and size before allocating space. It leaves zero, one or two free blocks for the different operations, checks that each refusal preserves all files and tries again with space available. The mount disappears when the process exits. If bubblewrap is unavailable, the test stops. Never fill a system disk to reproduce this.

## Press Tab through Cargo

This optional check needs both Bash and Zsh on a POSIX host. Each shell loads the generated adapter in a temporary home. The test then replaces Cargo with an argument printer inside the child shell so accepting a completion cannot run Undo or cleanup.

```sh
python3 -B bench/production/completions.py cli/target/release/cargo-borrowmap
```

It presses Tab and checks the actual accepted words for all five [documented examples](../../cli/README.md#shell-completion), full cleanup, the recovery flag and the matrix configuration limit.

## Navigate while Watch checks large files

Run these separately with a release binary. The first requires a POSIX terminal driver and Python 3.10+. It generates 500 borrow conflicts offline, narrows candidate search to family zero, and confirms that this fixture produces no fixes.

```sh
python3 -B bench/production/watch.py cli/target/release/cargo-borrowmap
cargo test --release --locked --offline --manifest-path cli/Cargo.toml --bin cargo-borrowmap review_latency -- --ignored --nocapture
```

The Watch benchmark waits for a changed identifier on a real pseudo-terminal after each of 16 keys. It replaces the source 16 times, verifies that every resulting location belongs to the last save, cancels a recheck, and compares the previous snapshot byte for byte. It also checks that automatic runs skip tests and that cleanup removes the private project's newly created target directory. On Linux it prints peak resident memory for the UI process. Key timings end when the terminal bytes arrive. A desktop terminal's painting time and Cargo child memory are outside these measurements.

Add `--baseline /path/to/previous/cargo-borrowmap` to the Watch command to compare plain JSON runs. It alternates the binaries, measures a cold run and three warm runs apiece, and checks all 500 findings for equality.

The second benchmark uses Ratatui's test backend. It measures indexing and rendering synthetic reports with 5,000 and 10,000 findings, 40 packages and 1,200 targets. Compare results from matching toolchains, builds and machine loads. Neither command needs a production checkout, network or credentials.
