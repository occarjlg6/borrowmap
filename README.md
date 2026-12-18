# BorrowMap

**Find out why a Rust borrow lasts and compare fixes before you edit.** Run `cargo borrowmap` where you run `cargo check`. Choose a finding and keep pressing `Enter`. BorrowMap shows the cause, a fix it already checked and a preview of the edit. Your tests run on each fix that builds. Apply with `y`, and undo with `u`, from the terminal.

**0.5.0 private preview** · Rust 1.89+ to build · no account or telemetry. Work only in a trusted checkout. Cargo can run build scripts and procedural macros. The full-screen review runs your tests by default, and tests can change data and contact services. Add `--no-tests` to leave them out.

[Five-minute exercise](cli/README.md#repair-a-moved-string) · [Terminal controls](cli/README.md#review-in-the-terminal) · [Filters and views](cli/README.md#search-filters-and-saved-views) · [All 44 projects](cli/README.md) · [Limitations](cli/README.md#limits-and-local-data)

![BorrowMap in a terminal. The selected finding in checkout opens a proposed change in stock. The Inspector warns that the public signature could affect external callers.](docs/workspace-primary.png)

In the [three-crate example](cli/README.md#follow-a-borrow-across-crates), two choices compile. One copies a string. The other changes a library contract. A third reorders the work and fails a test. Press `d` to [compare them](docs/Terminal.md#compare-the-costs).

## Try the private preview

Clone with an account that has repository access. Install once per user. No project dependency is required.

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
cargo install --locked --path cli
cargo borrowmap --version
```

This installs the default branch. To test a pull request, add `--branch` and its branch name after `git clone`. In an existing clean clone, switch to the branch you want, run `git pull --ff-only` and repeat the install. The version number can be the same on two preview branches.

Coming from 0.4, review any pending undo and run a new analysis. Old reports cannot authorize edits in 0.5. See [installation and troubleshooting](cli/README.md#install) for macOS and Windows. [Private binary instructions](docs/Private-preview.md) cover verified archives when available.

From the repository root, Python 3.10+ can write the exercise projects to a new directory. The installed CLI itself does not need Python.

```sh
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/greeting
cargo borrowmap --offline
```

The first error is deliberate. The Inspector starts at the cause. Press `Enter` to read the first fix and `Enter` again to preview the edit. `y` would write it and `Esc` goes back a step. Use the arrows in the choice selector to reach the third proposal. It changes the order of two messages. Press `e` and BorrowMap says what the fix does, whether it is safe and what to do. `q` quits. A preview never writes your source. See the [illustrated walkthrough](docs/Terminal.md). For an example without Python, run `cargo borrowmap --offline` in `cli/fixtures/store-workspace`.

| Goal | Command |
| --- | --- |
| Resume without invoking Cargo checks | `cargo borrowmap show` |
| Inspect an existing patch in scrollback | `cargo borrowmap show 1` |
| Use ordinary text | `cargo borrowmap --plain` or set `BORROWMAP_UI=plain` |
| Open the latest local snapshot in a browser | `cargo borrowmap report` |
| Review working code | `cargo borrowmap audit` |
| Plan a [feature comparison](cli/README.md#compare-feature-builds) | `cargo borrowmap audit --matrix --plan` |
| Look up a key or read the manual | `L` or `?` for keys, `H` for the searchable offline guide, `cargo help borrowmap` in a shell |
| Inspect or free [scratch space](cli/README.md#manage-disk-use) | `K` in the terminal or `cargo borrowmap clean --dry-run` to preview |

To leave the checkout free of BorrowMap files, preview `cargo borrowmap clean --all --dry-run` and then run `cargo borrowmap clean --all`. It keeps source edits and refuses to discard pending undo without explicit consent. [Understand what gets removed](cli/README.md#remove-borrowmap-files-from-the-project).

Supported interactive terminals use Ratatui. CI, pipes, redirection and explicit machine output keep their usual text or JSON. [Offline HTML](cli/README.md#read-the-report) is optional. Use `--html` to export after a new check or `--open` to also launch the browser.

## Use it on your code

Save the files and match the options you normally pass to Cargo.

```sh
cargo borrowmap -p app --features metrics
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

The first command checks the whole build and, in the full-screen review, runs your tests on the fixes. The second runs tests before and after candidate edits in any output and opens an offline comparison. Only run it when you trust the workspace and the services its tests can reach. [Exclude live targets](cli/README.md#decide-which-tests-can-run) or select a smaller set deliberately. `--test-scope affected` can reduce work on large projects. Look for skipped packages and omitted features before acting.

To shorten the second command to `cargo bm-check`, use a [Cargo alias](cli/README.md#save-a-workspace-selection) in a trusted workspace. The profile selects the build. The alias explicitly requests tests and the viewer.

A numbered choice passed the requested checks within their recorded scope. A label such as `r1` means review only. Use `cargo borrowmap show r1` to see the diff and why it was withheld.

**A successful compiler trial is limited evidence.** Other errors can remain. A batch checks several functions together. New test failures and incomplete test comparisons block application. A numbered change still needs your judgment about API compatibility, cost, effects and missing tests.

## Project guide

- [CLI reference and troubleshooting](cli/README.md) · [Local data and security](SECURITY.md)
- [Production readiness, screenshots and verification](docs/Production-Readiness-Review.md) · [Private installer kit](distribution/README.md)
- [Terminal and storage review](docs/Review-terminal-storage.md) · [Storage measurements](bench/production/README.md#measure-cache-retention)
- [0.5 decisions, validation and remaining gates](docs/Review-0.5.md) · [Build the offline handbook](docs/Documentation.md#build-the-optional-offline-handbook)
- [Maintaining the guide and checking the crate](docs/Documentation.md)
- [Verification model and JSON schema 4](docs/Protocol.md)
- [0.4 review decisions and measurements](docs/Review-0.4.md) · [Replay the 21 of 23 result](bench/results/0.4.0/README.md)
- [0.3 review decisions](docs/Gemini-review.md) · [Results and reproduction](docs/Results.md)
- [Executable safety checks](bench/safety/README.md) · [Compiler and behavior cases](bench/real/README.md) · [Performance](bench/scale/README.md)
- [12-crate workspace](bench/production/README.md) · [20 simultaneous errors](bench/production/README.md#triage-20-independent-failures) · [Try a Tokio and SQLite repair](bench/production/README.md#try-the-async-repair-by-hand)
- [Everyday benchmark](bench/everyday/README.md) · [Hard benchmark](bench/hard/README.md) · [Field study](docs/Field-study.md)

This command uses the installed Rust compiler. The [earlier browser demo](https://github.com/occarjlg6/iamjose/pull/152) uses a separate research model. The [old extension](archive/README.md) is archived. Publishing is disabled.
