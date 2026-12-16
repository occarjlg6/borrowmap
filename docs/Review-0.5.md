# BorrowMap 0.5 release decisions

[Install the preview](../README.md#try-the-private-preview) · [Illustrated tour](Terminal.md) · [Full guide](../cli/README.md) · [Backlog](../todo.md)

## Which interface should open?

**Use Ratatui as the default in supported interactive terminals during private preview.** A developer should be able to follow the source, compare two consequences, preview a patch, apply it, verify it and undo it in one place. Requiring people to remember an extra option would hide the very workflow we need them to evaluate.

Both Fable 5.2 and Gemini Carbon recommended explicit opt-in until a native terminal study and observed trials. The concern is valid. This release makes a limited product decision for private users and keeps the public release decision open. There is no measured developer speedup or human usability result yet.

- `cargo borrowmap` and `cargo borrowmap audit` do new work. `cargo borrowmap show` reviews a saved result. Interactive work starts with one selection spanning findings, fixes, source and patch.
- Use `--plain` for scrollback or set `BORROWMAP_UI=plain`. CI, redirected streams, unsupported terminal modes and explicit machine formats avoid the interactive screen. `--tui` requires a suitable terminal. `show 1`, `apply` and `undo` remain direct commands.
- HTML remains useful for handoff and comparison without a running terminal. `report` exports the saved analysis, `--html` and `--open` on a check request a fresh one. Default checks no longer generate a web page. See [private data](../SECURITY.md).
- The rollback for the interface is one switch. The rollback for a source edit is [one-step undo](../cli/README.md#undo-an-apply). Check recovery before switching executables. A 0.4 report requires a fresh run to gain 0.5 editing permissions.

## How the two reviews were resolved

| Area | Decision and evidence |
| --- | --- |
| Shared policy | Adopt both reviews' recommendation. [Rust action rules](../cli/src/actions.rs) assign check and test outcomes, permissions and trade-off text. The [engine](../cli/src/engine.rs) controls analysis, fresh reads, exports and commits. An ID, a highlighted row or a matched filter never grants authority to write. |
| Terminal UX | Adopt coordinated panes, comparison, explicit previews, cancellation and recovery. Include a searchable action menu, saved views, test drill-down, multi-selection and opt-in watch in the preview. LazyGit informed key choices. BorrowMap has no dependency on it. |
| Filters | Require one matching choice in one build. Keep the other choices visible. Never imply zero allocation from the absence of an explicit clone. Saved views store structured terms and sort order. Search literals and report-local IDs stay ephemeral. |
| Reports | Preserve the CLI and report improvements from the two preview branches on `main`. Use the same Rust policy and warning content across surfaces. Exports can be filtered. A separate redacted export keeps counts. |
| Shell | Keep the parser and share option names in [one table](../cli/src/args/spec.rs). Cargo owns the first shell completion step. Zsh and Bash adapters address that directly, including `cargo +nightly borrowmap`. Revisit `clap` if maintenance or coverage demands it. Native Fish and PowerShell adapters remain open. |
| Test evidence | Fix source inclusion and normalized crate-name ambiguity in doctest attribution. Preserve failures without a matching baseline as a separate verdict. Distinguish unrequested tests, missing evidence, zero tests, partial results and observed passes. |
| Audit | Keep Fable's stricter decision on edit permissions. Adopt Gemini's per-expression configuration probes and bounded comparison after those fixes. Keep every comparison read-only. Surface unconfirmed sites rather than treating them as compiler evidence. |
| Distribution | Prepare checksummed private native ZIPs, a trial install outside the checkout and platform-specific [instructions](Private-preview.md). Keep publication, licensing, package managers, a public installer and domain setup separate. |

## Why signature audits stay read-only

In the following reduced example, borrowing `V` for a read calls the trait method and returns `1`. Change only the receiver on the inherent method to `&self`. The same call now returns `2`. Rust accepts both versions and the unrelated test passes on both.

```rust
trait Select {
    fn select(&self) -> u8;
}

pub struct V;
impl Select for V {
    fn select(&self) -> u8 { 1 }
}
impl V {
    #[allow(dead_code)]
    fn select(&mut self) -> u8 { 2 }
}

pub fn read(v: &V) -> u8 { v.select() }

#[test]
fn math() { assert_eq!(1 + 2, 3); }
```

The change affects which method Rust resolves. The test count cannot establish equivalence. A second risk is code that relies on exclusive access internally. Keep a signature audit inspectable with an `rN` identifier, a reason and a diff. The [regression test](../cli/tests/audit.rs) exercises method resolution, private modules and an unsafe implementation. This restriction applies to audits. Compiler-error repair can still offer a separately evaluated signature fix with its own warning.

## A real multi-configuration audit

The baseline came from the packaged source of `serde_json 1.0.157`, revision `fb0e0849a5f39efdf2847519d762fd130ec9f290`. Dependencies were fetched from its lockfile first. The test used a disposable copy on Linux and a longer timeout than the default.

```sh
cargo borrowmap audit --matrix --plan --max-configs 2 --locked --offline
cargo borrowmap audit --matrix --max-configs 2 --matrix-timeout 900 --locked --offline --verify-tests
cargo borrowmap show --plain --filter 'config:m2 feature:float_roundtrip'
```

The initial plan spent slots repeating related feature sets with and without defaults. It missed a gated implementation within the first eight rows. The [revised planner](../cli/src/matrix/planner.rs) considers positive and negative conditions, local feature aliases and explicit conflict guards. It can group up to eight complementary switches in an early row. This heuristic orders the trials. Only an actual build provides evidence.

| Observed configuration | Passing integration cases | Passing doctests | Failed | Ignored | Findings |
| --- | ---: | ---: | ---: | ---: | ---: |
| Requested defaults | 147 | 97 | 0 | 1 | 2 |
| Defaults plus `alloc`, `arbitrary_precision`, `float_roundtrip`, `preserve_order`, `raw_value` and `unbounded_depth` | 167 | 106 | 0 | 1 | 4 |

Independent `cargo test --no-fail-fast` runs on the same build flags matched both totals across nine test targets per row. The two rows used 209 Cargo checks including probes. A development run with test verification took about five minutes on a shared machine. It exceeded the normal 180-second comparison budget. The explicit timeout above allowed both rows to complete. This is a substantial workload. Start with `--plan` and request tests intentionally.

The result retained the two different `f64_from_parts` definitions at their own locations, combined the repeated conversion site into one finding with two observations, and identified five distinct findings overall. 108 of 203 sites remained unconfirmed. For example, a no-op helper may intentionally take the same arguments as other implementations. An apparent copy removal may simply move a conversion inside a library. No performance improvement is inferred and no change was applied. The original files and Cargo lockfile were unchanged.

A filtered result exposed two display errors. A shared finding could default to a different build's patch, and a saved matrix could claim no tests were requested. [The regression](../cli/tests/matrix.rs) checks the matching IDs and per-build totals. The real report was also opened in the terminal, as plain text and in offline Chromium. The same filtered choice and evidence were selected across all three.

## Terminal measurements

Run on an idle machine from the repository root.

```sh
cargo test --manifest-path cli/Cargo.toml --release --locked --bin cargo-borrowmap review_latency -- --ignored --nocapture
```

The [synthetic benchmark](../cli/src/tui/tests.rs) builds 40 package names, 1,200 test target records, three alternatives per finding and long diagnostics. It exercises 1,000 moves, typed query changes, sorting and comparison with a 120 × 36 Ratatui test terminal. The sample fits the 64 MiB saved report cap. Larger real findings can reach that cap sooner. Results below use an AMD EPYC 9V74 Linux host with a four-CPU quota and stable Rust 1.100.1.

Each row is one release build run. Times are in milliseconds. The waiting frame is the first screen while a result is being prepared. The populated frame is drawn after JSON parsing and indexing. The four p95 columns include redrawing the terminal.

| Findings | Waiting frame | Parse | Index and select | Populated frame | Move p95 | Filter p95 | Compare p95 | Sort p95 | Peak process memory |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 5,000 | 0.20 | 60.86 | 56.78 | 0.35 | 0.33 | 1.49 | 0.38 | 8.19 | 129 MiB |
| 10,000 | 0.19 | 113.38 | 337.84 | 0.36 | 0.32 | 4.30 | 0.45 | 19.44 | 292 MiB |

The slowest measured interaction was sorting. Opening a 10,000-finding result took about 452 ms for parsing, indexing and drawing after the waiting frame. Do not promise that a large report is ready within 100 ms. The first-frame and key timings do not include Cargo.

The benchmark times input handling and frame rendering in memory. It excludes a terminal emulator, transport, loading a workspace from disk and compiler or test execution. The process high-water mark includes fixture construction, JSON and the application. It cannot establish a separate heap limit for UI overhead.

## Evidence and remaining gates

- [Rust and documentation checks](Documentation.md) cover the locked build, minimum supported compiler, native tests, schema 4, the crate guide and all 44 practice projects.
- The [terminal tests](../cli/tests/tui.py) drive the real executable in a POSIX pseudo-terminal. They cover narrowing and resizing, typing an incorrect confirmation, applying and undoing a filtered set across files, replacing a report during confirmation, saving a file during review, cancellation, SIGTERM, watch and offline navigation. A separate test-only panic injection checks terminal restoration.
- An intermittent workspace-lock failure was reproduced with a duplicate open handle. Explicitly unlocking on operation exit allows a second operation to start while the duplicate survives. A [regression test](../cli/src/workspace.rs) verifies that the second lock still protects its owner.
- [The safety corpus](../bench/safety/README.md) exercises 63 cases. [Production scenarios](../bench/production/README.md) cover 20 separate diagnostics, 12 crates and 48 targets, and repairs involving Tokio and SQLite. Browser checks cover both themes, eight widths, untrusted input, clipboard behavior and selection. The offline handbook test exercises search, all 44 reports, practice downloads and five widths.
- The [compiler corpus](../cli/tests/rustc-ui.mjs) exercised 871 programs from Rust revision `20ddd01` on 1.100.1 and 1.101.0-beta.6. Both runs exposed two or more source locations for 1,351 of 1,555 recognized ownership errors. Another 139 had a separate suggestion location only. This checks how the compiler output is read. It does not measure fix correctness.
- Cargo type-checks succeeded for Apple Silicon macOS, Windows x64 GNU and Windows x64 MSVC. The full native runs here were on Linux. Test real macOS and Windows terminals, the VS Code integrated terminal, screen readers, Git Bash and interrupted commands before a public rollout. Confirm native download, checksum, install and recovery independently.
- Follow the [existing field study](Field-study.md). Observe whether people find the correct source, notice a change in behavior, select the intended patch, identify a missing test baseline, recover from a stale result and undo without coaching. Record wrong actions and time to a correct decision. Keep the existing comparison cohort separate. No participant results are claimed here.
