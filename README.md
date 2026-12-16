# BorrowMap

**Compare fixes for a Rust ownership error before editing your code.** Run `cargo borrowmap` where `cargo check` fails. Read the lines that created the conflict, inspect a diff and see which packages the compiler actually checked. Optional tests can rule out a change that compiles but breaks behavior.

Private preview · `cargo-borrowmap 0.4.0` · stable Rust 1.89+ to build · no account or telemetry. Run only on trusted projects. Cargo can run build scripts and procedural macros. Test verification also runs project tests.

In 0.4 you can [undo the last apply](cli/README.md#undo-an-apply), [save a workspace selection](cli/README.md#save-a-workspace-selection) and [compare unit, integration and documentation tests](cli/README.md#test-the-behavior). Run `cargo help borrowmap` for an overview or `cargo borrowmap help tests` for the test policy. Upgrading from 0.3 requires a fresh analysis.

## Learn with a working project

**[Read the complete tutorial](cli/README.md)** or jump straight to [an error code](cli/README.md#find-an-error-code), [comparing fixes](cli/README.md#read-the-report), [a three-crate repair](cli/README.md#follow-a-borrow-across-crates), [a clean-build audit](cli/README.md#audit-a-clean-build) or [limitations](cli/README.md#limits-and-local-data).

The guide includes 43 dependency-free Cargo projects. From the repository root, install the command and use Python 3.10+ to write the examples to a new directory. You can also paste the examples by hand.

```sh
cargo install --locked --path cli
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/greeting
cargo borrowmap -- --offline
```

The first error is intentional. Use `cargo borrowmap show 1 2` to compare borrowing with cloning. In the [first exercise](cli/README.md#repair-a-moved-string), a third choice compiles but prints the log in the wrong order. Read the guide offline with `cargo doc --no-deps --open --manifest-path cli/Cargo.toml` from the repository root. You can also [build the interactive handbook](docs/Documentation.md#build-the-optional-offline-handbook) with searchable examples and recorded reports.

## Quick start

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
cargo install --locked --path cli
cd cli/fixtures/store-workspace
cargo borrowmap
```

The fixture intentionally fails with `E0502` and exits `1`. In `app/src/report.rs` the application needs a label, restocks the catalog, then prints the label. The signature of `store::pricing::shelf_label` ties that label to both the catalog and the SKU, even though its characters come from the SKU alone.

```sh
cargo borrowmap show 1 2
```

| Choice in this fixture | Why it compiles | What to decide |
| --- | --- | --- |
| 1 · Own the result | The label is copied before restocking. | Keeps the public API and observed value. The copy may allocate. |
| 2 · Loosen the signature | The output borrows only from the SKU. | Avoids copying. Review the public contract and downstream callers. |
| 3 · Move the operation first | The label is read after restocking. | A previously unknown SKU may now print a different label. |

See the [report review and screen measurements](docs/report-review/README.md) for the preview. For a visual comparison, run `cargo borrowmap --open` and select **Compare fixes** or press `d`. The two menus change the fixes shown. In this example, the local edit checks `app`. The public signature edit also checks `store`. Neither command has run your tests.

![Side-by-side report for the inventory workspace. One diff adds .to_owned() in the application. The other removes the catalog lifetime from the public function in the library.](docs/compare.png)

Press `Esc` to return to the source. The line references follow the borrow to the signature, conflict and later use. A report cannot edit files. Its commands refer to your local analysis. Always copy them from your own report.

To see the difference between compilation and testing, run `cargo borrowmap --verify-tests`. The sample contains a separate, intentionally failing rounding test. Check which failures were already present. The [three-crate exercise](bench/field/README.md#external-sessions-after-gate-1) also tests the order of inventory operations.

## Use it on your code

Save the files and match the options you normally pass to Cargo.

```sh
cargo borrowmap -- -p app --features metrics
cargo borrowmap show 1
cargo borrowmap apply --dry-run 1
```

If the diff does what you intend, use the `apply` command printed with that report. Keep its `--report` ID so another run cannot change the meaning of your selection. Then inspect `git diff` and run your original check and tests. An apply with several compatible numbers checks the combination in a private copy before writing.

`cargo borrowmap undo --dry-run` previews the reverse edit. `cargo borrowmap undo` restores the last apply when every change can be matched safely. Reanalysis replaces the current choice numbers and keeps the undo record. Another successful apply or removal of `target/borrowmap` replaces or removes that record.

### Check the same workspace each time

In a workspace where all features can be enabled together, add the following to the root `Cargo.toml`.

```toml
[workspace.metadata.borrowmap.profiles.ci]
args = ["--workspace", "--all-features"]
```

```sh
cargo borrowmap --profile ci
cargo borrowmap --profile ci --verify-tests --open
```

The first command checks the whole build. The second runs tests before and after candidate edits and opens an offline comparison. Only run it when you trust the workspace and the services its tests can reach. [Exclude live targets](cli/README.md#decide-which-tests-can-run) or select a smaller set deliberately. `--test-scope affected` can reduce work on large projects. Look for skipped packages and omitted features before acting.

To shorten the second command to `cargo bm-check`, use a [Cargo alias](cli/README.md#save-a-workspace-selection) in a trusted workspace. The profile selects the build. The alias explicitly requests tests and the viewer.

A numbered choice passed the requested checks within their recorded scope. A label such as `r1` means review only. Use `cargo borrowmap show r1` to see the diff and why it was withheld.

**A successful compiler trial is limited evidence.** Other errors can remain. A batch checks several functions together. New test failures and incomplete test comparisons block application. A numbered change still needs your judgment about API compatibility, cost, effects and missing tests.

## Project guide

- [CLI reference and troubleshooting](cli/README.md) · [Local data and security](SECURITY.md)
- [Maintaining the guide and checking the crate](docs/Documentation.md)
- [Verification model and JSON schema 4](docs/Protocol.md)
- [0.4 review decisions and measurements](docs/Review-0.4.md) · [Replay the 21 of 23 result](bench/results/0.4.0/README.md)
- [0.3 review decisions](docs/Gemini-review.md) · [Results and reproduction](docs/Results.md)
- [Executable safety checks](bench/safety/README.md) · [Compiler and behavior cases](bench/real/README.md) · [Performance](bench/scale/README.md)
- [12-crate workspace](bench/production/README.md) · [20 simultaneous errors](bench/production/README.md#triage-20-independent-failures) · [Try a Tokio and SQLite repair](bench/production/README.md#try-the-async-repair-by-hand)
- [Everyday benchmark](bench/everyday/README.md) · [Hard benchmark](bench/hard/README.md) · [Field study](docs/Field-study.md)

This command uses the installed Rust compiler. The [earlier browser demo](https://github.com/occarjlg6/iamjose/pull/152) uses a separate research model. The [old extension](archive/README.md) is archived. Publishing is disabled.
