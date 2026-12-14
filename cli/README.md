# Using cargo-borrowmap

Run `cargo install --locked --path cli` from the repository root. Check `cargo borrowmap --version`. The tested build uses stable Rust on Linux. See [measurements](../docs/Results.md) for the recorded toolchain. This private preview has no crates.io release.

## Choose a scope

| Command | Result |
| --- | --- |
| `cargo borrowmap` | Report the cause and ranked changes in the terminal. |
| `cargo borrowmap -- -p api --features tls --all-targets` | Check a package with its normal Cargo options. |
| `cargo borrowmap --manifest-path path/to/Cargo.toml` | Start at that manifest’s directory. |
| `cargo borrowmap -- --workspace --locked --offline` | Select the workspace and prevent Cargo downloads and dependency resolution changes. |
| `cargo borrowmap --format short` | One line per finding with the first available apply command. |
| `cargo borrowmap --json` | Print the [schema 3](../docs/Protocol.md) report on stdout. |
| `cargo borrowmap --html` | Print the local report path. Use `--open` to also launch the system browser. |
| `cargo borrowmap --tests` | Compare per-package tests before and after each accepted change. |
| `cargo borrowmap apply 1` | Write the numbered patch after checking its report receipt and original file hashes. |

The separator forwards check flags. BorrowMap controls the JSON stream and build directory, handles the manifest path itself and adds `--keep-going` to collect failures across targets. It does not force lock, offline, feature or all-target settings. The command does not read unsaved editor buffers. If the project needs a particular toolchain, select it as usual.

**Exit status** is `0` when no ownership error was found, `1` when ownership errors were found and `2` for a tool or invocation failure. A non-ownership compiler error is still printed. For automation that requires a successful build, check `ok` in the report or run Cargo itself. Applying a change has its own success or failure status.

## Read the result

A successful change made the target diagnostic disappear without a new diagnostic in that check. `resolved` can coexist with unrelated errors. A partial fix exposed another problem in the same function. A rejected one left the problem or introduced another error elsewhere. A site that could not be confirmed active is unverified. Only a numbered proposal can be applied. No local fix means the attempted changes did not produce an accepted answer. It is not a claim that no solution exists.

`--tests` skips packages already failing to compile on the baseline, reports skipped packages, preserves pre-existing failure names and withholds apply numbers when the test run is incomplete or detects new failures. The harness expects normal Cargo test output and exact workspace member names. Custom runners, flaky tests and integration environments need a separate check. Tests can have external side effects. Run your full suite after applying.

## Experimental clean-build audit

```sh
cargo borrowmap audit --diff HEAD --tests -- --offline
cargo borrowmap audit --public
```

A clean baseline is required. `--diff REV` considers edited lines in tracked files relative to the revision. Untracked files are excluded in this mode. Copy removals may have a patch. Private signature findings are suggestions for review. Public signature findings are hidden unless `--public` is set and are always API decisions. Removing a custom `Clone` can change behavior even if a check succeeds. This optional command is separate from the normal repair flow. Whether it belongs in the product remains an owner decision.

## Local files and trust

- The workspace root holds `target/borrowmap/{scratch,index.html,latest.json}`. The mirror and compiler artifacts are reused. It omits `target` and `.git` directories, rejects links and special files, and limits mirrored files to 512 MiB total. Edited files must be ordinary workspace Rust files no larger than 2 MiB. Absolute paths, dependencies outside the workspace, generated code and build scripts relying on a particular checkout layout can prevent faithful reproduction.
- The HTML and JSON can contain file paths, source excerpts, compiler output and patches. The scratch tree can contain ignored local files. Keep this directory private. Removing `target/borrowmap` while no command is running clears the report and cache. This does not undo an applied edit.
- The receipt is a SHA-256 digest under the user’s state directory, normally `$XDG_STATE_HOME/borrowmap` or `$HOME/.local/state/borrowmap` on Unix. A copied or manually changed report cannot authorize an edit. Without a usable state directory the command can still show results.
- Source files are replaced individually using staged writes. On a reported error the tool attempts rollback. A crash can interrupt a multi-file change. Use version control. The digest guards the edited files only. Recheck if the build configuration or another package changes.
- A scratch tree isolates source edits. Cargo, tools and tests retain your operating-system permissions, including access to the network. `--offline` controls Cargo dependency downloads. Never run this on an untrusted repository.

## Development

From this repository root run

```sh
cargo fmt --manifest-path cli/Cargo.toml --check
cargo clippy --locked --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path cli/Cargo.toml
node cli/tests/view.cjs
```

The last command needs Playwright and Chromium. To test the report contract, install Python’s jsonschema package and run `python3 cli/tests/protocol.py` after installing the CLI. An optional compiler-corpus check uses `cd cli && node tests/rustc-ui.mjs /path/to/rust stable beta` with the compiler sources and both toolchains. See [benchmark reproduction](../docs/Results.md) before touching a protected split.
