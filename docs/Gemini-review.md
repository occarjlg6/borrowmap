# Engineering response to the independent BorrowMap review

**Reviewed baseline** [0.2.0 at c2c4a15](https://github.com/occarjlg6/borrowmap/tree/c2c4a157097d5ea85ee21ec32c0eecd5328294e7) · **Candidate** [private 0.3.0 CLI at 6cac64d](https://github.com/occarjlg6/borrowmap/tree/6cac64d925bc2f5031331be953c4c0e459075dc6/cli) · [Measured results](Results.md) · [Field protocol](Field-study.md)

## Decision

Use the current build internally. The review correctly identified failures that make a developer distrust a repair tool even when it finds many compiling edits. Verifying the wrong packages, implying a grouped result applies to one edit and treating statement reordering as harmless were the most consequential. They were reproducible. The review also correctly separates a small, fast Cargo command from a future editor product. A developer should be able to compare changes and make a decision in their current workspace.

The review’s exact incidence claims depend on its examples, scoring and interpretation of risk. The supplied review document included examples but no runnable fixture archive. A risky reorder invites review. It is an observed regression only when a specified behavior actually changes. The [63-case safety matrix](../bench/safety/README.md) reconstructs all 61 scenario labels, including replacement cases and clean controls, and adds two checks. A pass there can mean a correct refusal. It does **not** mean 63 problems solved or reproduce the original 55-case success rate.

### Two extra problems found in verification

- **Switching CLI versions could reintroduce a bad edit.** In [C01](../bench/safety/cases/C01.rs), 0.2’s first choice printed `done` before `logging`. The original receipt remained valid after an upgrade. A [versioned receipt](../cli/src/apply.rs) now invalidates both directions. With the two actual executables, each refused the other’s selection and left the source unchanged. A new 0.3 analysis preserved both lines in order. Re-run `cargo borrowmap` after upgrading.
- **A failed trial could leave a large partial compiler file.** [Cache cleanup](../cli/src/cache.rs) removes only the unfinished graph in a recognized private trial cache with all three locks held. Native tests also exposed a macOS lock that remained busy after closing. The implementation releases it explicitly. [Repeated measurements](Results.md#paired-performance) distinguish retained space from temporary demand.

### One decision a programmer can inspect

In the [inventory fixture](../cli/fixtures/store-workspace), `shelf_label` reads a catalog to decide which part of the SKU to return. Its output signature ties the label to the catalog even though the characters come from the SKU. Restocking can change which label a later lookup returns.

| Option | Compiler evidence | Product judgment |
| --- | --- | --- |
| Own the earlier result | The application compiles with a local change. | Preserves the observed value, with a possible allocation. Ranked first by default. |
| Remove the unnecessary lifetime from the catalog argument | BorrowMap checks the edited library and known workspace consumers. | Avoids the copy. A library maintainer must consider external users. |
| Restock before computing the label | This can compile. In the [three-crate exercise](../bench/field/tasks.py) the test for a new SKU fails. | Keep the explanation and failed test visible. With test verification enabled, withhold the apply number. |

The unsafe conclusion would be that an accepted compiler trial gives all three choices equal support. This example drove the choice to show risk, compiler scope and test evidence separately.

## Resolution of the findings

### Correctness and integrity

| ID | Decision and implementation | Evidence and limits |
| --- | --- | --- |
| BM-001 | [Walk transitive workspace consumers](../cli/src/lab/scope.rs) through path dependencies, aliases and resolved lockfile edges. Retain the requested build configuration. Run the broader consumer check separately when necessary. | C28 and C45 through C45d, R14, and [workspace tests](../cli/tests/check-project.rs) cover default members, `-p`, explicit function pointers and generic bounds. Features, targets and external users outside the checks remain unknown. |
| BM-002 | [Typed candidates and risk tiers](../cli/src/lab/rank.rs) distinguish a local choice, a behavior or API decision and a blocked result. Only a narrow set of binding changes receives the lower-risk order classification. Calls, indexed reads, arithmetic, earlier drops and lock changes need particular care. | C01, C05, C08, C10, C12b, C17, C22, C25, C33, C37, C51. A local copy can invoke custom code. We avoid a “behavior-preserving” guarantee based on syntax alone. |
| BM-003 | [Group only eligible function bodies](../cli/src/lab.rs). Exclude async and opaque results. Record the observed batch count separately from baseline errors outside the affected function. Recheck a selected member before applying it. | C06 and C49 apply a single edit and independently count outstanding errors. C49 leaves six. [Protocol](Protocol.md) defines each count and its limits. |
| BM-004 | [Inspect directory entries without following links](../cli/src/workspace.rs). Skip unrelated links and common caches. Respect Cargo-declared input paths and refuse unsafe source or manifest paths. | The [1,000-link mirror test](../cli/tests/apply.rs), W5 and [native tests](../cli/tests/native.py) include dangling paths, package-manager links, Windows junctions and ordinary source files. A separate mirror budget still protects the process on unusually large input trees. |
| BM-008 | Sort numbered edits before test-failing or incomplete alternatives. Use the same selection logic in the terminal and report. Expose `--verify-tests` and preserve `--tests` as an alias. After `--` the selector belongs to Cargo. | C17 and C51 verify both the preferred choice and the rejected result, with and without test execution. C47 checks examples and integration targets. A zero-test build offers no behavioral evidence. |
| BM-010 | [Classify transformation intent](../cli/src/lab/rank.rs) at the generator. Inspect visibility and actual Cargo target kind. A known binary-only context or private inline module gets an internal signature label. Public library edits require review. | C27–C29, C44 and [signature regressions](../cli/tests/lab.rs) exercise this distinction. Ambiguous external modules or re-exports are conservatively treated as potentially public. |
| BM-011 | [Return exit 3](../cli/src/main.rs) when only other compiler errors were observed. Keep 1 for ownership errors including mixed failures, 2 for a tool error and 0 for a clean baseline. | C49, C54 and [contract tests](../cli/tests/protocol.py). Integrations that previously parsed only 0 and 1 need to handle 3. |
| BM-013 | [Recheck recorded inputs and exact slices](../cli/src/apply.rs) including Rust sources, manifests, Cargo locks and project configuration. A same-directory staged rename replaces the named hardlinked source while preserving its aliases. | [Apply tests](../cli/tests/apply.rs) cover changed sibling inputs, file aliases, tampered reports, UTF-8 and repeated choices. No traversal through source symlinks. See [trust boundaries](../SECURITY.md). |
| BM-014 | Preserve the historical panels. [Independently estimate cost](../bench/cost.py), replay byte edits, require executable behavior and caller checks, and publish paired timing data. | [Evaluation](Results.md) distinguishes new tests from protected cases. A stricter independent cost comparison still misses the hard holdout target. We kept it visible. |

### Terminal and offline report

| ID | Decision and implementation | Evidence and limits |
| --- | --- | --- |
| BM-007 | [Print a compact diff](../cli/src/terminal.rs) for the leading choice, order edits by source location and provide `show`, `diff` and `apply --dry-run`. Inspect several competing options without re-running Cargo. | C30b, [terminal layouts](../cli/tests/progress.py) and [paired timings](../bench/scale/README.md). Dry-run validates selection and staleness. Only an actual apply tests the combined compiler result. |
| BM-012 | Identical patches across diagnostics share an apply number. [Validate a set of edits](../cli/src/apply.rs), reject duplicates, conflicts and alternatives, recheck together and stage replacements with rollback. | C06, C20, C42, five changes in C49 and [apply tests](../cli/tests/apply.rs). Each file replacement is atomic. Several files cannot be committed together as a single filesystem operation. Keep version control and avoid simultaneous edits. |
| BM-015 | [Offline comparison](../cli/web/view.js) puts two diffs and their risks, costs, files and checks together. Numbered steps follow the evidence across files. The header records the snapshot age, path and Git context when available. Alternatives have stable labels, shortcuts and visible selection. | [Browser tests](../cli/tests/view.cjs) exercise light and dark themes, narrow to wide screens, multi-digit labels, long lines, keyboard focus, headings, external source, other errors and a 2,500-line file. File content can scroll inside the source pane. A snapshot cannot watch your working tree. |
| BM-016 | [Parse the command first](../cli/src/args.rs). Give command-specific help, identify invalid format values and reserve family limits for the benchmark harness. | [Protocol tests](../cli/tests/protocol.py) and CLI argument tests. See [the command reference](../cli/README.md). |
| BM-022 | Distinguish zero executed tests from passing tests, normalize empty-file positions and preserve test and audit options in report commands. | C54 and [test comparison logic](../cli/src/lab/testing.rs). A report can only describe the selection that actually ran. |

### Repair coverage and performance

| ID | Decision and implementation | Evidence and limits |
| --- | --- | --- |
| BM-005 | Use a locked [baseline](../cli/src/main.rs) in eligible workspaces. Stream progress to an interactive terminal. [Seed a private target](../cli/src/cache.rs) with eligible dependency artifacts, remove temporary copies and let Cargo check freshness. Fall back to an isolated build for unsupported inputs. | [W1–W6](../bench/scale/README.md), [native checks](../cli/tests/native.py) and [progress tests](../cli/tests/progress.py). Cargo can update the normal build cache. We measure the transient space separately from retained bytes. |
| BM-006 | [Schedule](../cli/src/lab.rs) leaf trials before dependency edits. Keep the selected package and feature configuration when narrowing is uncertain. Check a diagnostic's activation before accepting its disappearance. | W3, C46 and [negative feature-selection tests](../cli/tests/check-project.rs). Workspace membership alone does not establish that a feature was active. |
| BM-009 | Add [reuse and snapshot choices](../cli/src/lab/references.rs), [mutable reborrows](../cli/src/lab/local.rs), [private parameter changes](../cli/src/lab/parameter.rs) and [collection and guard patterns](../cli/src/lab/idioms.rs). | Includes `as_mut`, `as_deref_mut`, `&str`, slices, `split_at_mut`, `retain`, `get_or_insert_with` and scoping a guard before suspension. C01, C03, C11, C13, C21, C23 and C40. Drop timing, ordering and public contracts need review. The search tries at most six candidate patches per error. |
| BM-017 | [Traverse syntax](../cli/src/lab/syntax.rs) for control flow, respect nested closures, return the existing owned local where possible, handle single-line reorder candidates and distinguish repeated use from an ordinary move. Disclose possible allocation on cache hits. | C24, C30b, C55 and [generator tests](../cli/tests/lab.rs). A string containing `?` or `return` has no control-flow effect. Expansion inside an arbitrary macro is outside this syntax analysis. |
| BM-018 | [Share original source bytes](../cli/src/lab.rs) across edits and charge the [audit](../cli/src/lab/audit.rs) budget once per unique file. | [Audit regressions](../cli/tests/audit.rs). Keep the 128 MiB source budget. Comparing only the length and timestamp risks missing a same-size edit, so the input mirror still checks content. |
| BM-019 | [Read unambiguous local signatures](../cli/src/lab/lens.rs) before probing. Group remaining probes where possible, preserve generic arguments and reuse evidence that a site is active. | C31, W1, W3 and [workspace tests](../cli/tests/check-project.rs). A parsed signature supplies a hypothesis. The compiler still checks the candidate. |
| BM-020 | [Read additional lifetime and Sync failures](../cli/src/lib.rs). Preserve BOM, shebang, CRLF and Unicode. Label generated locations without leaking scratch paths. Separate macro invocation from the compiler’s primary pin. Provide [contextual guidance](../cli/src/lab/structural.rs) when repair is unavailable. | C14b, C34, C35, C46, C48b, C52 and [reader tests](../cli/tests/reader.rs). Some codes only appear on older compilers. Generated locations are read-only. |
| BM-021 | Improve local names, indentation, existing-import use, diagnostics and the description of a callee’s input requirements. | [Structural edits](../cli/src/lab/structural.rs) and [call sites](../cli/src/lab/lens.rs). Edits stay local. We do not run a formatter across an entire user file. |

## Where we made a different choice

- **Default ranking.** A workspace check cannot speak for downstream users. Keep a public lifetime relaxation available for review, even when it would often be compatible. Prefer a local, tested alternative when it exists. If an earlier read can change a result, make that choice explicit.
- **Workspace integrity.** Private copies avoid sharing writable compiler files with the developer’s cache. Copying can use more temporary space. A warm clean run with no eligible trials needs no scratch copy. The cache and mirror have bounded budgets. See [storage and trust](../SECURITY.md).
- **Compatibility.** Build this CLI with Rust 1.89 or newer. Check the target project’s declared Rust version before suggesting `get_disjoint_mut`, which requires Rust 1.86. Use the supported slice split where possible. Retain the old `--tests` spelling for existing scripts. The [version 4 protocol](Protocol.md) and exit status 3 make changed behavior explicit.
- **Evidence.** A typed label helps a developer choose. It cannot certify equivalence. Behavioral assertions, compiler scopes and an independent changed-token estimate answer different questions. Unclassified changes receive no credit for being cheap.

## Release decisions

| Review stage | Judgment |
| --- | --- |
| A · Internal use | Ready for the owner’s trusted checkouts. The [safety cases](../bench/safety/README.md) include refusals and incorrect default choices from the previous build. A passing case does not cover all possible inputs. |
| B · Private external beta | Wait for the two-week owner trial. The [local log](../bench/field/README.md) is optional. It has no network calls. |
| C · Public preview | Keep on hold. The project-change and hard cost targets are still below threshold. The study, licensing and packaging decisions remain open. |
| D · Production | Longitudinal evidence would require real public use. Automated benchmarks do not supply it. |

### Where another engineering pass would help

1. **Check what a person would have changed.** Ask the developer to record their intended fix before showing alternatives. In the inventory example a maintainer who owns every consumer may prefer the lifetime change. A dependency user may only be able to change the caller. A global ordering cannot infer these constraints.
2. **Investigate cost separately from correctness.** On the project examples four working first choices have no independent cost classification. Review them against a new set of examples with costs assigned in advance. Keep the current score. Rewarding a transformation because BorrowMap itself labels it cheap would invalidate the comparison.
3. **Collect failures outside the test set.** Look for a real caller the workspace check missed, an edit that changed an observable result, or a mistaken interpretation of the report. Turn each confirmed issue into a minimal, shareable regression with permission. Keep future evaluation inputs separate from the development set.

## What remains gated

| Review item | Current decision | Evidence required to change it |
| --- | --- | --- |
| EXP-01 · Distribution | Native CI and schema validation are in place. Keep `publish = false`. No public crate, binary release or license choice. | The [results](Results.md), field gates and owner approval of the name, license and release process. |
| EXP-02 · Editor | Keep the old experiment [archived](../archive/README.md). | Voluntary reuse on real incidents. Test a thin command with version checks and unsaved-buffer warnings if switching to a terminal is the obstacle. |
| EXP-03 · Assistant | Keep a documented JSON interface. No new MCP service or assistant-specific mode. | The paired trial in the [field protocol](Field-study.md) must show additional value in edit rounds and unnecessary copies. |
| EXP-04 · Audit | Keep clean-build auditing experimental and private signature suggestions advisory. | Evidence of demand alongside Clippy before adding wider signature changes or clone-to-borrow edits. |
| Phase 6 | Defer project-wide refactoring, Polonius experiments and a separate interactive lifetime command. | Repeated unsolved incidents from actual users. A lab fixture alone cannot set these priorities. |

The next product decision depends on [recorded voluntary use](Field-study.md). No participant results were manufactured from automated trials. The private preview is suitable for the owner to try on a trusted checkout. The cross-platform checks and behavioral tests do not establish readiness for public distribution.
