# Production scenarios

These are independent test programs authored from the two review descriptions. They exercise real Cargo builds, tests, patch application and undo. They use no customer repositories, production credentials or network services. They cannot establish how the command will behave in an arbitrary production workspace.

Build once from the repository root with `cargo build --release --locked --manifest-path cli/Cargo.toml`. Use Python 3.10+ and a recent stable Rust compiler. Add `.exe` to the executable name on Windows. The exercises create temporary workspaces and delete them on exit. A system Cargo configuration and compiler wrapper can still influence a build.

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

## Tokio and SQLite

Fetch the fixture’s pinned dependencies once if necessary. Only that step may need registry access. SQLite is bundled and needs a C toolchain.

```sh
cargo fetch --locked --manifest-path bench/production/ledger-sync/Cargo.toml
python3 -B bench/production/ledger.py cli/target/release/cargo-borrowmap
```

[Ledger sync](ledger-sync/src/lib.rs) uses a generated SQL schema, an in-memory transaction, Tokio channels, a spawned task, serialization, an executable and a dependent reporter. [The integration tests](ledger-sync/tests/retry_rollback.rs) require commit after one failed attempt, rollback after exhausting retries and no charge when the retry budget is zero. They verify the exact attempt payloads, database row and receipt bytes. A successful command prints `{"id":7,"attempts":2,"committed":true}`.

[The driver](ledger.py) starts with a working control. It then introduces two independent moves in the retry loop, one inline in `tokio::spawn` and one in a helper call. For each, the compiler must issue `E0382`. The suggested per-attempt clone is intentional here. A new task needs its own payload and another attempt can still need the original. The driver requires five passing tests, applies the first change, runs ordinary Cargo with defaults and all features, checks binary output and undoes the patch byte for byte.

Tests never contact a live service. The fixture cannot test HTTP delivery, crash recovery, idempotency, multi-connection database contention or migrations. A private source copy provides no execution sandbox for your project. Read the [trust and recovery policy](../../SECURITY.md) before running tests against external systems.
