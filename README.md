# BorrowMap

Find a lower-cost change for an ownership error, see the diff, and check what the Rust compiler accepts in your Cargo workspace.

**Private preview.** Run it locally on trusted code. No service, account, model download or telemetry is involved in analysis. Cargo can execute build scripts and procedural macros. An explicit `--tests` can also execute your tests.

## Try it

With a recent stable Rust toolchain and access to this repository, run

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
cargo install --locked --path cli
cd cli/fixtures/store-workspace
cargo borrowmap
```

The fixture intentionally fails with `E0502`. The command exits with status `1` because it found an ownership error. Check the three proposed changes with `cargo borrowmap --open`. An alternative for a terminal session is `cargo borrowmap --format short`.

In the sample, `shelf_label` reads the catalog but the answer comes entirely from the SKU. Its signature ties the result to both. The first proposed change removes one lifetime from the catalog argument. Moving the restock call can change which label gets printed. Owning the label can allocate. All three pass the compiler check. Only the developer can decide which behavior to preserve.

## Use it in your project

Run it where your usual check fails. For example, if you run `cargo check -p app --features metrics`, use `cargo borrowmap -- -p app --features metrics`. Check the printed proof and costs and read the complete diff before applying a change.

```sh
cargo borrowmap --open
cargo borrowmap apply 1
git diff
cargo check
```

Repeat your original flags when rechecking a real change. Each run replaces the local report. A number belongs only to that workspace’s latest report. Apply refuses stale edited files, and a successful apply consumes the report’s authorization. A plain run never applies edits.

A successful trial means the reported error disappeared without new observed errors in the checked scope. Other errors may remain. A batch checks distinct functions together. Treat every diff as a proposal, especially changes in effects, public contracts, copying and concurrency.

## Project guide

- [Command reference and safety limits](cli/README.md)
- [How the engine decides, including the JSON contract](docs/Protocol.md)
- [Recorded evidence, remaining risks and reproduction](docs/Results.md)
- [Private field study and release decisions](docs/Field-study.md)
- [Everyday benchmark](bench/everyday/README.md) · [Hard benchmark](bench/hard/README.md) · [Field log](bench/field/README.md)

The [browser demo](https://github.com/occarjlg6/iamjose/pull/152) is frozen and uses a separate model. This command runs the local Rust compiler. It does not import the demo or its research engine. The [old editor prototype](archive/README.md) is archived. This package has publishing disabled.
