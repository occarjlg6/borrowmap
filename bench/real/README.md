# Compiler examples and behavioral checks

A large percentage of successes on deleted `.clone()` calls can conceal poor coverage of conflicting borrows. These panels supplement the [older edits](../everyday/README.md) with a different mix, verifiable origins and separate evidence of behavior.

| Input | Size | What can be established |
| --- | ---: | --- |
| [Unmodified upstream Rust examples](upstream.json) | 40 | Does stable Rust reproduce the recorded error and does the first offered patch compile in isolation? |
| [Behavioral reductions](contracts) | 40 | Does an independently replayed edit satisfy a caller or state assertion on an authored reduction of each upstream pattern? |
| [Project change analogues](changes.rs) | 10 | Does the edit preserve an explicit contract on smaller examples motivated by changes in widely used projects? |
| [Second set of project changes](replication.rs) | 10 | Same procedure on different examples written after the [CLI freeze](https://github.com/occarjlg6/borrowmap/tree/2cdeaa26ed7f6bedd3b335d66feec77262a2efa6/cli) and [committed before scoring](https://github.com/occarjlg6/borrowmap/commit/79c68af). |

Do not sum the 40 upstream programs and their 40 reductions as independent cases. The CLI was developed against the reductions and first ten change analogues. The second ten use new examples but the same author and contract format. No group substitutes for a blinded evaluation of user incidents or entire upstream workspaces.

## Provenance and selection

[upstream.py](upstream.py) samples the Rust compiler’s UI tests at [20ddd017](https://github.com/rust-lang/rust/tree/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/tests/ui). It looks for a companion diagnostic file, excludes unstable features and unsupported harness directives, orders paths by a salted digest and requires exactly one matching diagnostic under the local compiler before accepting a case. The committed index records path, edition, family, error code and source digest. The runner verifies every byte before using the input. It never executes upstream programs. The files are compiled as standalone libraries, which differs from the full Rust UI test harness.

[reductions.py](reductions.py) pairs each upstream source with one small Rust 2021 reduction, a reference implementation, an estimated cost and an executable test body. A separate set of 20 analogues names the motivating repository and commit in each header. They reproduce a decision a developer could face. Some upstream patches refactor **working** code. The reduced failure and the precise diagnostic can therefore differ from the historical change. The static borrow example behind `shell_lifetime` models a dynamic borrow incident. `register_target` takes its pattern from a change that was later reverted.

| Family | Upstream or reductions | Both project-change sets together |
| --- | ---: | ---: |
| E0502 | 12 | 6 |
| E0499 | 8 | 4 |
| E0382 | 8 | 4 |
| E0597, E0515, E0521 | 6 | 3 |
| E0373 and Send | 6 | 3 |

The exact input proportions are chosen for diagnostic coverage. They do not measure error frequency among Rust developers. Half of each complete panel covers overlapping borrows. Evaluate the two smaller panels separately as well as together, since the first and second have different mixes.

## Replay

From the repository root, on a machine with Python 3.12 and the pinned Rust compiler, run

```sh
cargo build --locked --release --manifest-path cli/Cargo.toml
mkdir -p bench/.cache
python3 bench/real/run.py --verify-only --output bench/.cache/references.json
python3 bench/real/run.py --changes --verify-only --output bench/.cache/changes-input.json
python3 bench/real/run.py --replication --verify-only --output bench/.cache/replication-input.json
python3 bench/real/run.py --output bench/.cache/contracts.json
python3 bench/real/run.py --changes --output bench/.cache/changes.json
python3 bench/real/run.py --replication --output bench/.cache/replication.json
```

Pass `--binary PATH` to test another compatible executable. Run only trusted builds. To reproduce the raw panel, obtain the exact compiler checkout. This step requires network access. The following uses sparse Git storage.

```sh
git init bench/.cache/rust
git -C bench/.cache/rust remote add origin https://github.com/rust-lang/rust.git
git -C bench/.cache/rust fetch --filter=blob:none --depth 1 origin 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf
git -C bench/.cache/rust sparse-checkout set tests/ui/borrowck tests/ui/nll tests/ui/async-await tests/ui/closures tests/ui/threads-sendsync tests/ui/reborrow tests/ui/regions
git -C bench/.cache/rust checkout --detach FETCH_HEAD
python3 bench/real/upstream.py bench/.cache/rust > bench/.cache/selection.json
cmp bench/real/upstream.json bench/.cache/selection.json
python3 bench/real/run.py --rust-repo bench/.cache/rust --output bench/.cache/upstream.json
```

The [runner](run.py) verifies the baseline error on each input, tries the compiler’s structured suggestions, runs the private CLI in a clean directory, verifies its source preservation, checks stdout against the saved report, and independently applies the byte edits of the first **numbered** candidate. No alternative gets substituted after a failure. The upstream check uses `rustc --emit metadata`. Only authored examples and their local alternatives are compiled as executable tests. The contract is added **after** the tool makes its choice. A changed caller signature can therefore fail even if the body alone compiles.

## Reading the counters

- `offered` and `compiles` count the first applicable option and the independent compiler result. A missing offer stays in the denominator.
- `same_as_hint` compares resulting file bytes against every structured rustc suggestion, including uncertain suggestions. `novel_compile` counts independently compiling differences. Byte differences can include formatting. The measure cannot establish conceptual originality.
- `behavior_passed` counts passing contracts. `regressions` counts every offered first edit that failed compilation, caller verification or the test, including timeouts.
- `novel_within_cost_and_tested` additionally requires the first edit to differ from every compiler hint and score at or below the authored reference with [the independent rubric](../cost.py). The estimate sees only changed tokens. Unclassified changes receive no credit. Runtime costs and allocation behavior require separate measurement.
- `with_compiling_hint` and `with_passing_hint` give the compiler credit if **any** suggested edit works. BorrowMap only gets one ranked attempt. These denominators do not measure time saved by humans.

For an additional comparison with [rust-analyzer](analyzer.py), install the matching components and run

```sh
rustup component add rust-src rust-analyzer
python3 bench/real/analyzer.py --output bench/.cache/analyzer.json
python3 bench/real/review_actions.py cli/target/release/cargo-borrowmap --output bench/.cache/review-actions.json
```

The LSP client requests quick fixes at the primary and related ranges in each of the 40 saved reductions. It resolves lazy actions and hashes the result of supported inline, single-document edits without writing them or executing server commands. The [archive reader](../evaluate.py) joins the results by corpus digest and case ID. Missing diagnostics and unsupported actions exclude a case from the comparison. A zero-edit result means the server returned no comparable quick fix at the requested ranges. Other assists, multi-file commands, editor integrations and human reasoning remain outside this measurement.

The [second command](review_actions.py) repeats the comparison for 55 reconstructed challenges with errors in editable source. It runs each project independently and stops before applying any proposal. It uses the diagnostic associated with choice 1 or the first diagnostic when there is no choice. A quick fix for one error can leave several others. This panel excludes the generated-source challenge, clean cases, target-selection controls and the two extra regressions. Its denominator differs in composition from the review’s original failing set. [The safety suite](../safety/README.md) separately checks behavior or the expected refusal.

### Repeated editor observations

Indexing can affect which code actions the server returns. The client waits for the rust-analyzer server status to report that indexing is complete, waits for any ongoing compiler checks and requests the actions for each recorded range. If indexing invalidates a query with LSP `ContentModified`, it restarts that query, including deferred resolution, up to three attempts. Other failures, unresolved attempts and a failed server exit stop the run. Use the matching server with `rust-src` installed.

To give the editor credit for every inline quick fix seen across repeated measurements, save each individual run and pass the earlier files with `--include`. For example, run

```sh
python3 bench/real/review_actions.py cli/target/release/cargo-borrowmap --output bench/.cache/first.json
python3 bench/real/review_actions.py cli/target/release/cargo-borrowmap --include bench/.cache/first.json --output bench/.cache/review-actions.json
```

[Aggregation](overlap.py) requires identical case IDs, diagnostic codes, source hashes and server version. The file keeps the raw current observation in `rows` and earlier editor data in `editor_repeats`. Only the current executable provides the proposed edit. Repeated actions count once per unique resulting document. A missing diagnostic or unsupported action excludes that comparison. The archive reader recomputes the union and checks the [behavior replay](../safety/README.md#when-the-usual-tools-offered-no-edit) independently.
