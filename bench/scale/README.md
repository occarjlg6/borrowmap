# Paired performance checks

Use a POSIX host with stable Rust, Python 3 and a writable temporary directory. Start with an idle machine. From the repository root, run

```sh
cargo build --release --locked --manifest-path cli/Cargo.toml
cargo fetch --locked --manifest-path bench/scale/json-syn/Cargo.toml
cargo fetch --locked --manifest-path bench/scale/tokio-serde/Cargo.toml
mkdir -p bench/.cache
python3 bench/scale/run.py cli/target/release/cargo-borrowmap --repeats 20 --output bench/.cache/scale.json
```

The two fetch steps can use the network. The paired checks use `--offline`, work in a fresh temporary directory and never edit the checked-in projects. `--cases W1 W4` selects rows. The runner defaults to five repeats for quick investigation. Use 20 or more for the nearest-rank p95. With five samples the reported p95 is simply the maximum.

| Row | Workload | Target in the live evaluation |
| --- | --- | --- |
| W1 | [Two-crate inventory fixture](../../cli/fixtures/store-workspace) | Below 0.70 s warm, at most six compiler calls |
| W2 | Six separate moves into `black_box` and a type mismatch | Exercise grouped verification and JSON output |
| W3 | Twelve members, including ten generated consumers of the store library | Below 2.4 s warm, at most 17 compiler calls and evidence for all 12 packages on a library edit |
| W4 | [JSON parsing and a Rust syntax tree](json-syn) with locked registry dependencies | Below 0.30 s clean with no scratch. On the first broken run, first output below 0.35 s, total below 1.8 s, retained scratch below 10 MB |
| W5 | [Tokio producer and consumer](tokio-serde) with a separate Serde payload crate, registry dependencies, package-manager link and unrelated dangling link | Below 2 s warm and unrelated links absent in scratch |
| All | Preview the first fix with `show 1` | Below 50 ms median and zero rustc calls |

The wrapper counts invocations of rustc including Cargo queries that pass through `RUSTC_WRAPPER`. Cargo version, CPU availability, filesystem, cached artifacts and enabled targets all affect the result. W3 is a generated workload. W4 and W5 exercise real dependencies in small controlled programs. These samples do not predict performance on a specific large production repository.

W2 changed in 0.4. Earlier versions consumed each string with `drop(s)`. Preserving an explicit release now leaves that input without an applicable edit, so the preview step would have no fix to measure. The new input still induces six moves. Do not compare it directly with historical W2 times. The [release regression tests](../../cli/tests/verification.rs) exercise a real lock guard, a second acquisition and a checked scalar read.

## Reading the numbers

- `first-broken` starts with warm Cargo dependencies and no prior repair trials. For W4 and W5, the script first measures a clean run, then introduces the move error. The first diagnostic time is wall time to the first `error[…]` line, excluding the scope announcement. It is measured once per workload.
- Each warm pair touches the failing file before Cargo and again before machine-mode BorrowMap. This avoids comparing a cached build against a changed file. Timings include process startup. `show` reads the saved report immediately afterwards.
- `medians` and `latency` summarize repetitions. `runs` preserves all observations. Do not mix the first run into the warm p95. The [evaluation reader](../evaluate.py) checks all 20 warm pairs in order, recalculates the medians and the nearest-rank 95th percentile and rejects even one compiler invocation during a preview. A 20-run p95 describes this run only. Repeat on the deployment hardware before setting a service objective.
- `scratch_mb` measures logical file lengths **after** the process exits, in decimal MB. `extra_warm_disk_run` separately samples temporary and retained file lengths about every 10 ms plus walk time. Its peak is a lower bound and can exceed the retained-space target. It does not measure allocated filesystem blocks. Registry seeds are temporary independent copies to prevent writes through to the user’s build products.
- The [native tests](../../cli/tests/native.py) verify that dependency reuse leaves the original artifact bytes intact and that an ordinary check still works. When no eligible cache is available, Cargo rebuilds in scratch.

A failed compiler trial can leave a partial dependency graph in its private incremental cache. [Cleanup](../../cli/src/cache.rs) acquires both Cargo locks and the session lock without waiting before removing just that unfinished file. Already completed caches remain warm. The [space comparison](../../docs/Results.md#paired-performance) measures the retained size after the first trial separately from the final size and sampled peak.

## Optional published package

W6 uses the [published tokio-util 0.7.20 package](https://crates.io/crates/tokio-util/0.7.20) with its normalized manifest, lockfile, tests and original source tree. No upstream files are committed to this repository. [Preparation](published.py) verifies the archive’s SHA-256 and populates the host’s registry cache. Run the measurement offline after preparation. In a trusted disposable environment, run

```sh
python3 bench/scale/published.py
python3 bench/scale/run.py cli/target/release/cargo-borrowmap --repeats 20 --cases W6 --output bench/.cache/published.json
```

The runner uses `--locked --features rt`. It checks the unmodified crate, then deliberately removes one `Sender::clone` in [PollSender::new](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/sync/mpsc.rs#L114) in a disposable copy. It requires `E0382`, measures the same warm pairs, verifies that inspection preserved all input bytes, applies choice 1 and reruns the original check. To pass, hashes of **all files outside `target`** must match the published archive again. The package is real. The diagnostic is induced, and cloning a sender handle is appropriate in this particular case. This test measures scalability and round-trip integrity. It contributes no credit to the repair novelty panel.

The regular gate stays offline after preparing the two small projects. W6 is separately invoked because it needs the external archive and its own dependency set.

## Verify the published test suite

The optional [test comparison](verify_published.py) checks more than compilation. It executes code from the pinned third-party package and dependencies in a temporary directory, including tests using local network sockets. Use a trusted disposable host with recent stable Rust and Python 3.12+. An offline Cargo flag controls fetching. It cannot stop code from accessing your machine or network.

Build the CLI as above. Reuse the W6 preparation if available, or run the first command once to fetch the archive and dependencies. The second command uses the local copies.

```sh
python3 -B bench/scale/published.py
CARGO_PROFILE_TEST_DEBUG=0 python3 -B bench/scale/verify_published.py cli/target/release/cargo-borrowmap
```

1. Run plain `cargo test --locked --offline --features full` on a fresh unpacking. Independently collect the count of passing and ignored cases for each unit, integration and documentation target. Confirm that the same package cannot build its tests with only `--features rt`. The package's own `tests/_require_full.rs` specifies this requirement.
2. Remove the same sender clone as in W6. Inspect it with `--features full --verify-tests`. The broken crate cannot supply a baseline. Require the tests for choice 1 to match the pristine control by kind and source file. Apply the pinned edit and compare every input hash. Run ordinary Cargo again and compare every target. Undo must restore the exact induced error.
3. Inspect the same input with `--features rt --verify-tests`. The library edit still compiles, but its tests cannot. Require a review-only diff with the same patch, an error in `show` and a refusal to apply it. Cargo can report a different missing import first on different runs.

The recorded Linux run on Rust 1.100.1 matched 32 targets with 10 unit, 307 integration and 104 documentation tests passing. Four documentation cases were ignored. The test target inventory belongs to the pinned release. Exact case counts can vary by platform. The driver compares them to plain Cargo on the same host. This extra control leaves W6 and the original evaluation thresholds unchanged.
