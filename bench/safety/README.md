# Safety checks

[run.py](run.py) drives the installed command in isolated, dependency-free projects. These are **development regressions**. The test names cover all 61 scenario labels in the independent review plus two extra checks. The review supplied descriptions and a few listings. These reconstructions do not reproduce the original reviewer’s unpublished harness or its solve-rate denominator.

From the repository root, run

```sh
cargo build --locked --release --manifest-path cli/Cargo.toml
python3 bench/safety/run.py cli/target/release/cargo-borrowmap
```

Add `--cases C01 C12b C17 C45d C49` to investigate a subset or `--output bench/.cache/safety.json` to store a machine-readable result in an existing directory. On Windows add `.exe` to the binary path. The default suite exits nonzero on any failure. A full [evaluation](../evaluate.py) requires exactly the expected case IDs and a matching binary digest.

## What counts as a pass

| Group | Requirement |
| --- | --- |
| 40 executable [programs](cases) | Pick the first numbered patch through the real CLI, run the workspace check and require the expected behavior with Cargo tests. The two-error C06 first demonstrates the remaining error, then applies both independent changes. |
| C49 | Six ownership errors and a type error. Verify the explanation of the batch and count the six actual errors left after applying one choice. Separately preview and apply five independent changes from a fresh report. Only one move and one type error should remain. Reusing the receipt must fail. |
| C28, C45, C45b, C45c | Exercise a public signature, renamed dependency and non-default caller. Verify the local alternative first. Separately apply the review-tier API edit and run both application and worker checks, including an explicit function-pointer contract in C28. |
| C45d, R14 | The compiler must reject a receiver change that breaks a sibling function pointer with default members or `-p`. Check the source, complete workspace and observed output if a local alternative exists. |
| C12, C14 | Two valid NLL cases must stay clean and run. |
| C14b, C15, C16, C18, C34, C35, C38, C39 | Verify the actual diagnostic and specific guidance where no supported local rewrite is expected. If a new proposal appears, add an independent contract and promote the case to the executable group. |
| C47, C48b, C50, C54, C55 | Check target selection, generated Rust, advisory audit scope, syntax-error status and diagnostic positions in a large source file. |
| links | Keep unrelated linked paths and package-manager caches out of compiler trials. Native filesystem tests also cover platform-specific paths. |

An edit can compile and still print a different label, call a helper in the wrong order or release a lock too soon. The first run deliberately omits `--verify-tests` so the ranking has to stand on its own. C17 and C51 then reset the inputs, request test verification and require the failing candidate to lose its number. C52 checks CRLF and non-ASCII text. [controls.py](controls.py) contains the environment and refusal scenarios.

These tests assess the named behavior in each fixture. They cannot establish semantic equivalence, the user’s preferred trade-off or coverage on unseen projects. The [real-source panel](../real/README.md) and [moderated study](../../docs/Field-study.md) answer different questions.

## Replay across versions

[history.py](history.py) uses commands supported in both 0.2 and 0.3. It checks behavior without relying on a particular strategy, risk field or schema-4 label. It needs POSIX symlinks. Set `BINARY` to a trusted release executable and run

```sh
python3 bench/safety/history.py "$BINARY" --output bench/.cache/history.json
```

It runs 39 single-choice programs in fresh projects. For each, it applies number 1, runs the binary and compares its output with the fixture’s expected output. It separately measures the two mixed cases, two library edits and a clean crate with valid and dangling links. In a library case it specifically tries the receiver edit if offered and independently checks the full workspace. In the mixed cases it compares the reported remaining count with Cargo’s actual error count after applying one patch. Only code in the repository’s synthetic fixtures runs.

### When the usual tools offered no edit

The history replay also checks the unchanged single-file program with `cargo check --offline --message-format=json`, including the feature flag for C46. It uses a separate temporary directory with the same manifest and source bytes. Any suggested replacement on any diagnostic, including a deletion or an uncertain suggestion, counts as an available compiler edit. The replay records SHA-256 digests of the input and actual file after applying the first choice.

The [editor comparison](../real/README.md#repeated-editor-observations) uses those input digests to join both versions and rust-analyzer. The current build’s applied source must agree with its independently replayed diff in the editor experiment. `without_structured_edits` counts expected outputs preserved in the subset where the compiler returned no text change and the editor returned no comparable quick fix in any included run. This deliberately ignores stylistic differences between suggestions. It makes no claim about how useful a plain-text hint, refactoring command, documentation or another editor might have been.
