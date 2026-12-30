# Maintaining the BorrowMap guide

[The user guide](../cli/README.md) is the single source for the crate README, Rustdoc landing page and 44 practice projects. [Cargo.toml](../cli/Cargo.toml) selects it with `readme`, and [the library](../cli/src/lib.rs) includes it verbatim. Keep the guide usable in isolation. Registry readers may have neither a repository checkout nor access to repository links.

## Try the documentation from source

Run these commands from the repository root. Start in a trusted working copy. You need Python 3.10+ and Git for the complete replay. The individual projects have no third-party dependencies.

```sh
cargo build --locked --release --manifest-path cli/Cargo.toml
cargo doc --locked --no-deps --manifest-path cli/Cargo.toml
cargo test --locked --doc --manifest-path cli/Cargo.toml
python3 -B cli/tests/guide.py cli/target/release/cargo-borrowmap
```

Open `cli/target/doc/cargo_borrowmap/index.html` or add `--open` to `cargo doc`. On Windows append `.exe` to the executable path and use your Python launcher. The [manual verification workflow](../.github/workflows/verify.yml) runs the practice projects on Linux, macOS and Windows. The Linux job also builds the package and treats Rustdoc warnings as errors.

For a personal set of projects run `python3 cli/tutorial.py ../borrowmap-practice` from the repository root. The [extractor](../cli/tutorial.py) requires a new destination. It writes the examples, the guide and the JSON reader. It never runs project code. Each ordinary project has a standalone manifest. The journal and stockroom workspaces supply all their manifests.

## Keep in-app help synchronized

`H` in Ratatui uses the [same Markdown](../cli/README.md) and the [actual CLI help pages](../cli/src/args/help.rs) bundled at compile time. The [reader](../cli/src/guide.rs) also generates the optional script-free browser file. It has no project data input. After changing headings, review the [context mapping](../cli/src/tui/guide.rs) and check every topic has useful opening text. Put copyable commands on their own lines.

Use `python3 -B cli/tests/tui.py cli/target/release/cargo-borrowmap` to exercise the installed interface outside the checkout. The PTY test substitutes a Cargo marker and a failing browser launcher. The first part covers the three steps and the rest covers the Inspector. On a real terminal, open the Inspector with `--inspector` and verify `?` → `H` → `Tab`, `/` search, `b` browser fallback and `Esc` back to the original selection. In a disposable project try `K` → `c`, then `Esc` to cancel or `y` to clean. Check the [storage benchmark](../bench/production/README.md#measure-cache-retention) before changing retention.

## Keep examples honest

- Introduce the intended behavior before asking the reader to choose. Describe the risk of at least one plausible alternative. A compiler check is evidence for one configuration.
- Name each source or manifest block using a bold inline-code path such as **`greeting/src/main.rs`**, a blank line and a fenced block. The first path component is the project name. Use `rust,compile_fail,E0382` for an intentionally broken standalone example with a stable diagnostic. Omit the code when rustc only supplies a title. Use `rust,test_harness` when the snippet itself contains a passing test.
- The consumer, checkout and worker snippets use `rust,ignore` in Rustdoc because they need a sibling crate. The [guide replay](../cli/tests/guide.py) builds both workspaces, checks the selected feature, compares test coverage, applies the public lifetime change, verifies the joint repair and checks undo. Do not mark standalone examples ignored to work around failures.
- Update the replay when adding projects. It checks every generated directory, verifies that previews leave source unchanged, exercises accepted and refused edits and runs the repaired programs. Tests for the two manual decisions require a human-specified edit. Check the actual command output again when updating rustc.
- Keep one Python code block for `inspect_report.py`. The replay exercises it against two errors sharing a single edit and verifies that the old report ID is refused after the analysis.
- Do not paste a real user report. Use synthetic data and omit local paths, private code and valid apply receipts.

## Build the optional offline handbook

The [reader builder](handbook/build.py) makes a standalone HTML file and a practice ZIP from the same Markdown. The CLI, registry page and Rustdoc do not depend on these extra tools. Use a trusted build machine with Pandoc 3 on `PATH` and a Python environment with `lxml` and `Pygments`. The browser check uses the repository’s Playwright and Chromium setup.

Run from the root after building the release executable. Give the builder a **new output directory**. It refuses to overwrite an existing one.

```sh
python3 -B docs/handbook/build.py cli/target/release/cargo-borrowmap target/handbook
node docs/handbook/test.cjs target/handbook
```

- `BorrowMap-Handbook.html` opens locally. Search by error, project or topic with `/`. Choose **Open report** to explore a recorded case, then **Back to guide** to return. The reader uses preview commands in place of the real report’s apply commands. It never runs Cargo in the browser.
- `borrowmap-practice.zip` contains untouched starting projects, this edition of the guide and the example JSON consumer. Extract into a fresh directory, enter `borrowmap-practice/greeting` and start the tutorial. Individual project downloads have their own manifests. Use the complete kit for the shared Python script.
- The builder runs the CLI against new temporary projects, records compiler results and runs all three first-example fixes separately. It creates the archives before running Cargo. It does not import user reports. Review generated files for local paths and sensitive information before distributing any edition.
- The browser check runs offline. It verifies all sample reports, checks coverage against the command’s repair categories, tests keyboard search and comparison, checks for broken links and exercises downloads. Run it after changes to the report template, command output, tutorial headings or examples. Keep generated files out of the crate.

## Inspect the distributable package

Use a clean checkout after committing changes. Cargo omits nested packages, including the two-crate checkout fixture. Native tests include a disposable equivalent. The repository checks the original fixture in [the protocol test](../cli/tests/protocol.py). The archive explicitly includes the guide, generator, practice replay, Rust tests, command sources and report assets.

```sh
cargo package --locked --manifest-path cli/Cargo.toml --list
cargo package --locked --manifest-path cli/Cargo.toml
cd cli/target/package/cargo-borrowmap-0.5.0
cargo test --locked
cargo build --locked --release
python3 -B tests/guide.py target/release/cargo-borrowmap
```

Adjust the directory for a new version or a custom target directory. Confirm that the extracted README matches the guide and that its section links work in Rustdoc. A successful package build checks compilation. It does not publish anything.

**Release status.** This is a preview, licensed under `MIT OR Apache-2.0`. Publishing to a registry is disabled in `cli/Cargo.toml`. The two license files in `cli/` are copies of those in the repository root, because a package can't include files from outside its folder. Before a registry release the owner must verify registry ownership and public links, and review the [evaluation](Results.md), [field evidence](Field-study.md) and [security policy](../SECURITY.md). Keep the source installation instructions usable independently of the registry.

## Repository development checks

```sh
cargo fmt --manifest-path cli/Cargo.toml --check
cargo clippy --locked --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path cli/Cargo.toml
cargo build --locked --release --manifest-path cli/Cargo.toml
python3 cli/tests/protocol.py cli/target/release/cargo-borrowmap
python3 cli/tests/native.py cli/target/release/cargo-borrowmap
python3 cli/tests/progress.py cli/target/release/cargo-borrowmap
python3 -B cli/tests/tui.py cli/target/release/cargo-borrowmap --panic-probe
cargo +1.89.0 check --locked --manifest-path cli/Cargo.toml --all-targets
node cli/tests/view.cjs
```

The protocol test needs Python’s `jsonschema` package. The terminal test uses POSIX pseudo-terminals. The optional `--panic-probe` runs an isolated Rust unit test with a deliberate panic and verifies restoration. No test trigger is available in the installed executable. See [measuring interactive performance](Review-0.5.md#terminal-measurements) for a separate release benchmark. On real macOS and Windows systems verify keyboard handling, cursor and raw mode restoration independently. The browser test needs Node, Playwright and Chromium. Set `BORROWMAP_PERF=1` on an idle host to enforce a 250 ms budget for six large-report renders. The optional [compiler-corpus check](Results.md) uses upstream sources. See the [workflow](../.github/workflows/verify.yml) for exact dependency versions.

For larger projects use the [production scenarios](../bench/production/README.md). These exercise individual Cargo targets, a real procedural macro, generated SQL, feature combinations, SQLite transactions, Tokio retries and interrupted test boundaries. Keep performance measurements separate from other builds.

## Make a private test archive

Use a clean checkout of the intended commit with a current stable host toolchain and a default target directory. Fetch dependencies first if needed. Build the native release executable, then use the packaging check with an empty output directory.

```sh
cargo build --manifest-path cli/Cargo.toml --locked --release
python3 -B .github/scripts/preview.py ../borrowmap-native-check
```

The [packaging check](../.github/scripts/preview.py) uses Cargo metadata and local dependency license files, makes a host-specific ZIP, hashes the archive and exercises a temporary install outside the source checkout. On Windows the test path omits folders containing `dlltool.exe`. The project being analyzed still needs its ordinary toolchain. Keep native installation evidence separate from cross-target type checks. Follow [the installation instructions](Private-preview.md) to verify the archive as a user. Keep binaries in the private preview.
