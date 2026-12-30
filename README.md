# BorrowMap

**Rust says that you can't use a value any more. BorrowMap shows you why and fixes it with you.** It works on your own Cargo project, with the Rust compiler that you already have.

![One problem on screen. The variable user is gone after line 7, but line 8 needs it. Below it is the recommended fix, and Enter saves it.](docs/step-choose.png)

1. **Check.** Run `cargo borrowmap`. Your compiler finds what is wrong, and BorrowMap tries fixes on a private copy.
2. **Choose.** You see one problem at a time. Press `Enter` to take the fix, `→` for another one or `S` to skip the problem.
3. **Save.** Your choices are checked together and your tests run. Then your files change. `U` takes it back.

Nothing in your files changes before step 3. If nothing is broken, BorrowMap looks for copies and write access that your code doesn't need.

**0.5.0 preview** · Rust 1.89+ to build · no account or telemetry. Use it only on code you trust. Cargo runs the build scripts of a project, and tests can change data or contact services. `--no-tests` leaves them out.

## Install and try it

You need Git and Rust 1.89 or newer. `rustc --version` shows yours, and `rustup update stable` updates it. Install once per user. Your projects need no new dependency.

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
cargo install --locked --path cli
```

The practice projects need Python 3.10 or newer. The tool itself doesn't.

```sh
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/greeting
cargo borrowmap
```

This program is broken on purpose. Press `Enter` and it is repaired. Press `U` to bring the error back and try another fix with `→`. The [five-minute exercise](cli/README.md#repair-a-moved-string) explains what you see, and the [illustrated walkthrough](docs/Terminal.md) shows what happens when a test fails.

To test a pull request, add `--branch` and its branch name after `git clone`. In an existing clean clone, switch to the branch, run `git pull --ff-only` and install again. Two preview branches can have the same version number. See [installation and troubleshooting](cli/README.md#install) for macOS, Windows and upgrades.

## Use it on your code

Save your files and add the options that you normally pass to `cargo check`.

| Goal | Command |
| --- | --- |
| Check and fix | `cargo borrowmap` |
| Check one package with a feature | `cargo borrowmap -p app --features metrics` |
| Take back the last save | `cargo borrowmap undo` |
| Save without running tests | `cargo borrowmap --no-tests` |
| Print text instead | `cargo borrowmap --plain` |
| See every command | `cargo borrowmap help all` |

**A successful check is limited evidence.** The compiler and your tests ran on what you selected. They can't tell if a public function still suits its other users, or if a copy is too expensive. That is why each fix names what it costs. Look at `git diff` before you commit.

## When you need more

Nothing here is needed to fix your code.

- **[The Inspector](cli/README.md#the-inspector)** shows every finding, attempt, test result and filter on two panes. Press `?` and then `I`, or run `cargo borrowmap show`.
- **[Large workspaces](cli/README.md#save-a-workspace-selection)** can store their usual options in a profile, and [leave out live tests](cli/README.md#decide-which-tests-can-run).
- **[Other tools](cli/README.md#use-the-json-report)** can read the same results as JSON. Pipes and CI get plain text and run no tests unless you ask for them.
- **[Disk space](cli/README.md#manage-disk-use)** used by the private copy is limited to 256 MiB per project. `cargo borrowmap clean` removes it.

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

The [old editor extension](archive/README.md) is archived.

## License

BorrowMap is available under either the [Apache License 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in BorrowMap by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
