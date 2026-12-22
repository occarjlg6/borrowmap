# Verification and JSON protocol

The private CLI emits [JSON Schema 4](report-v4.schema.json). [Schema 3](report-v3.schema.json) remains available for historical data. A version 3 client must update before it reads a version 4 report. Validate the numeric `schema` field before inspecting the other fields. Optional fields can be added within a version. Breaking changes require a new version. [Contract tests](../cli/tests/protocol.py) validate real CLI output against the schema.

BorrowMap 0.5 adds optional evidence and action labels to schema 4. Local edit authorization is versioned independently. A current analysis receipt contains `v4.2:` and the SHA-256 of the exact JSON bytes. A 0.4 receipt uses `v4.1:`. A 0.3 receipt uses `v4:`. A 0.2 receipt has a bare digest. Generate a fresh analysis after changing versions. This prevents either CLI from replaying a report under incompatible editing or verification rules. The recovery record has its own `undo1:` receipt. [Upgrade tests](../cli/tests/native.py) exercise refusal without changing the source.

## What a successful check means

**The targeted diagnostic disappeared and no unexplained new error appeared in the checked scope.** Other baseline errors can remain. A batch supplies evidence for the group. Only an individual run measures the result of that edit alone. No compiler result guarantees preserved behavior, good performance or compatibility with users outside the workspace.

1. [Analysis](../cli/src/main.rs) reads the saved Cargo workspace and serializes access to BorrowMap’s files. An eligible locked baseline can reuse an existing local Cargo debug build. Fresh clones, explicit Cargo configuration overrides, nonstandard target roots, low-storage runs, matrix rows and workspaces with build scripts or procedural macro targets use scratch. A failed warm check can fall back to scratch.
2. [The workspace mirror](../cli/src/workspace.rs) supplies private trial sources. [Dependency seeding](../cli/src/cache.rs) copies eligible registry build units into the trial cache, within a size budget. Cargo still verifies fingerprints. A missing unit or unfamiliar layout falls back to ordinary compilation. All experimental edits and probes run on private copies.
3. [The reader](../cli/src/lib.rs) retains compiler locations, labels, structured replacements and rendered diagnostics. It separates ownership errors from other failures. An expansion’s call site can explain where to edit while the primary span retains the compiler’s actual location. An absent span or an external file cannot authorize an edit.
4. [The search](../cli/src/lab.rs) combines structured compiler suggestions with syntax-directed proposals. It rejects invalid ranges and overlapping edits, coalesces equal patches and budgets six candidate trials per finding. A prose hint cannot become a patch. [Signature inspection](../cli/src/lab/lens.rs) resolves unambiguous definitions locally and can ask the compiler for definition or type evidence with disposable probes. An inferred lifetime tie is a hypothesis until a separate check tests the change.
5. [Site verification](../cli/src/lab/proof.rs) reuses the active diagnostic span or statement when possible. Otherwise it inserts a unique unknown macro and looks for the expected error at the corresponding translated byte position. Conditional or ambiguous sites can remain unverified. A clean audit requires its own evidence of activity.
6. [Package selection](../cli/src/lab/scope.rs) follows the edited packages to their transitive workspace consumers. It uses Cargo metadata for path edges and can resolve ambiguous names and registry redirects from the lockfile. Trial ordering favors leaf crates. It only narrows the original check when its dependency and feature checks permit it. Changes affecting consumers outside the initial selection receive an additional compiler check. Success in a broader configuration cannot override failure under the requested configuration. Features, target triples, optional dependencies and external consumers outside the checks remain open questions.
7. Up to 32 independent body edits in different functions can share a check. Signature changes, async functions and opaque return types are kept separate. The driver retries ambiguous groups in smaller sets and rechecks apparent successes after removing failed candidates. It matches diagnostics by package, message, code, file, translated primary offset and multiplicity. A matching error moved inside the same function can still refute a proposal.
8. [Release and attribute checks](../cli/src/lab/guards.rs) decline changes to explicit `drop` and `forget` arguments and edits that could detach statement attributes. [Small observations](../cli/src/lab/local/measure.rs) can save an available scalar, length or emptiness result before a move. BorrowMap requires compiler evidence for the moved binding and limits supported receiver spellings. A [parameter proposal](../cli/src/lab/parameter.rs) follows the compiler’s definition note and checks direct call sites, including some methods and module boundaries. It does not resolve every trait call.
9. [Configuration checks](../cli/src/lab/config.rs) compile relevant gated edits and feature-sensitive API changes with independent default settings for affected members. A public signature change includes feature switches declared only in consumers. A regression or inconclusive check blocks that choice. Unchanged baseline errors remain visible. Editing a complementary branch also needs a probe inside the active branch. A successful check does not cover every flag combination.
10. [Blocked dependents](../cli/src/lab/companion.rs) can prompt a joint trial of body changes to separate functions. The result has one patch ID and one number for all components. When a downstream error becomes visible for the first time, BorrowMap can check the original signatures with diverging stub bodies in scratch. It requires the same downstream diagnostic in that control. A matching error is reported as `newly_visible`, with a review tier. The control never runs tests or applies the stubs. It declines opaque returns, signature changes and other ambiguous cases.
11. [Test verification](../cli/src/lab/testing.rs) is optional. Read the [execution rules](#test-verification) below. A green compiler result can coexist with a blocked test result.
12. [Apply](../cli/src/apply.rs) requires the local report, an independent local receipt and matching recorded inputs. `show` reads the saved evidence, including stale, applied and review-only diffs. `apply --dry-run` checks selection, recorded input hashes, paths and write eligibility. Both omit compilation. An actual multi-selection or a single member of a batch triggers a fresh combined or individual check in scratch and repeats requested tests. A solo choice already verified on its own can use the saved evidence. The three steps on a terminal use the same plan, receipt, lock and undo record through [`engine::save`](../cli/src/engine.rs). It compiles all chosen edits as one change and runs the tests on it, unless they are off. If the original code compiled, a failing test is compared with a run on that code. Parts of a failing selection run alone to find the edit to blame. Only edits that pass are written, in one transaction.
13. [Recovery](../cli/src/apply/recovery.rs) stages the source changes, last-apply record, forward patch and updated report. A successful apply makes the report read-only. `undo` matches the post-apply file hash or unique, exact changed lines with an unchanged boundary or neighbor. A conflict in any file refuses the operation. Later analysis retains the last undo slot. Undo after reanalysis marks that newer report stale. See [local data and trust](../SECURITY.md) for rollback and concurrency limits.

## Test verification

Tests run in two situations. `--verify-tests` tests every candidate during the analysis and records the evidence in the report. The terminal tests the chosen edits before a save and writes no such evidence into the report. Do both only with trusted projects. [Examples and policy](../cli/README.md#decide-which-tests-can-run) explain the execution risk. The [runner](../cli/src/runner.rs) owns a process group or Windows job. It drains output while checking for cancellation and limits each Cargo test command to 300 seconds by default. `--test-timeout` accepts 1 through 86400 seconds. A timeout blocks the comparison and skips remaining test commands. It cannot reverse external effects.

- `selected` is the default. `affected` intersects the chosen members with each candidate’s edited crates and dependents. Its baseline uses the union. `workspace` explicitly expands to the workspace except for excluded members. Workspace metadata can exclude packages and named targets. A protected target normally excludes its containing package. Unit-only execution can still run library and binary units if the excluded target is an integration test, bench or example with no matching unit target.
- [Selection](../cli/src/lab/testing/selection.rs) runs one unified `cargo test --no-fail-fast --message-format=json` per ordinary phase. The baseline omits the packages that could not build and their transitive workspace consumers. A smaller package set can require projecting qualified features. The report lists omitted features and compares workspace feature evidence from test artifacts with the compiler trial. A lost feature in an observed dependency blocks the result. Cargo target-specific and host-only features may differ. These checks are bounded observations.
- Explicit `--tests` and `--all-targets` target selectors omit doctests in ordinary Cargo. When verification is requested, BorrowMap includes an extra `--doc` pass for eligible libraries. Workspaces with examples can use `--tests` and `--doc` to avoid building unrelated example binaries. Specific selectors and `--unit-only` restrict coverage and are reported. This changes neither Cargo’s `required-features` nor which tests the project marks ignored.
- [Test evidence](../cli/src/lab/testing/evidence.rs) connects compiler artifacts to Cargo’s target headers and reads individual libtest results and totals. A doctest includes its package, path, item and translated line through the exact byte edits. This distinguishes examples on the same item. Ambiguous identities, unparseable summaries and incomplete builds block comparison. A successful non-libtest harness can have no individual counts. Human-readable Cargo and libtest headers can change with toolchain versions.
- New failures, missing previously executed tests within scope, timeouts, an edited crate outside the test selection, affected policy exclusions and incomplete comparisons withhold the number. Previously failing cases remain visible. The first failing test in a formerly unbuildable package is treated conservatively as new. `ran` counts harnesses by package. `exercised` lists packages with executed cases or a custom harness. Empty or ignored-only suites provide no direct passing tests. No test result proves that a particular line executed.

## How to read an alternative

| Field | Interpretation |
| --- | --- |
| `permission`, `reasons` | Rust assigns `can-apply`, `read-first`, `review-only` or `not-offered` to the attempted patch. Reasons give context such as `test-block` and `review-tradeoffs`. These labels describe the analysis at the time it was made. They never authorize a later write. |
| `summary_warning` | Short explanation of the concrete ordering, allocation, API or other trade-off, when available. Detailed evidence remains in the report. |
| `tests_verdict`, `tests_label` | Machine category and display summary of the candidate's test evidence. Use the machine value for filters and inspect `tests` before deciding what passed. |
| `check` | `ok` resolved the target under the recorded checks. `partial` uncovered a related error. `rejected` failed the trial. `unverified` lacks adequate evidence. |
| `tier` | `local` is a lower-risk candidate. `review` calls for extra judgment about effects, APIs, synchronization or another hazard. `blocked` cannot be applied, including a compiling change with a new test failure. |
| `number` | A positive integer grants a selection in **this report**. Missing means preview or advice only. Always check `check` and `tier` as well. |
| `review_id`, `advisory` | `r1` etc. identify read-only patches for `show`. A signature audit or a change withheld for a specific warning has an inspectable `patch` and empty `edits`. |
| `verified_solo`, `batch` | Whether this compiler trial ran alone and how many changes shared the run. Absence provides no such evidence. |
| `remaining_basis = observed` | `remaining` counts other observed errors in this trial. |
| `remaining_basis = checked_plus_unchecked_baseline` | `remaining` combines the observed count with original errors outside a narrowed check. |
| `remaining_basis = baseline_outside_function` | `remaining` counts original errors outside the targeted function. `batch_remaining` describes the group result. Neither predicts the exact result of applying this change alone. |
| `scope`, `verified_dependents`, `failed_dependents`, `unchecked_dependents` | Trial scope, compiled affected members, failing members and members with no evidence. A numbered change cannot have unchecked dependents. |
| `configuration_checks`, `newly_visible` | Extra default-feature results and downstream failures independently observed with original signatures. |
| `new_warnings` | Warnings first seen on this trial. High-risk lints including `dropping_references` and `unused_must_use` block a change. An unused assignment inside a replacement or a same-file method bypassed by an edit and reported as unused makes the patch advisory. Compiler warning vetoes precede test execution. Those edits have no test outcome. Rust may first emit unrelated warnings after a compiler error is resolved. Inspect them with `show`, in the viewer or in JSON. |
| `components` | Individual changes represented by one `Combined` patch. Inspect every cost before applying once. |
| `proof`, `error`, `new_errors` | Display summary and optional details. Use the structured fields for logic. |

A test failure can coexist with `check: "ok"`. The CLI and HTML put numbered local candidates first, then numbered review candidates, then unnumbered attempts. An unnumbered alternative is never the default applicable edit. A patch repeated under multiple diagnostics shares one `patch_id` and one number. `addresses` lists the run-local findings it targets. Do not apply a repeated patch twice.

[The shared Rust action policy](../cli/src/actions.rs) supplies all renderers. Test verdicts include `not-requested`, `not-run`, `timeout`, `feature-mismatch`, `outside-scope`, `failed-after`, `new-failure`, `incomplete`, `existing-failures`, `skipped`, `none-ran`, `custom-harness`, `after-only` and `passed`. A failure seen only after the edit without a comparable baseline is `failed-after`. It blocks application without attributing the failure to the edit. An edited package with no observed cases can produce `none-ran` even if another package ran tests.

Before writing, the engine checks the receipt, current report ID, consumption state, recorded inputs, exact edits and any requested combination. The interactive preview cannot substitute for those checks at confirmation. A filtered view keeps the original IDs. It never changes permission. Imported HTML, a view name and arbitrary report text cannot start commands.

## Ranking and cost

[Ranking](../cli/src/lab/rank.rs) uses a typed candidate kind and the edited function’s visibility. `dimensions` describes allocation, evaluation effects, API scope, synchronization and possible panics. `risks` lists concrete caveats. They are conservative descriptions of the transformation. A method called `clone` might copy a handle, allocate, perform work or change observable state. Only the programmer can assess those effects for an arbitrary type.

A potential public library signature change is a review decision even if all known consumers compile. A local owned value may therefore rank ahead of a cheaper public lifetime relaxation. Statement reordering across observable operations requires review. The binding-order check is intentionally narrow. Even reordered bindings can drop in a different order.

| `class` | Examples |
| --- | --- |
| 0 | Borrow, project a reference, save a small observation, adjust binding mutability |
| 1 | Shorten a scope, change ordering, move a capture |
| 2 | Change a signature, access one field, review an unclassified compiler edit |
| 3 | Take a value, save an input, split or filter a collection |
| 4 | Clone or create owned data |
| 5 | Introduce shared ownership or scoped work |

`family` identifies the generator group, independently of class or rank. The hidden `--max-family N` is for benchmark ablations. The compiler-only group is 0. Higher groups explore [local edits](../cli/src/lab/local.rs), [reference changes](../cli/src/lab/references.rs), [parameter refactoring](../cli/src/lab/parameter.rs), [callee requirements](../cli/src/lab/lens.rs), [collection and guard idioms](../cli/src/lab/idioms.rs) and [structural alternatives](../cli/src/lab/structural.rs). [Benchmark costs](../bench/cost.py) are estimated independently from changed tokens.

## Machine interface

Run `cargo borrowmap --json --offline` in a trusted workspace. Stdout carries a single UTF-8 object that matches `target/borrowmap/latest.json`. Exit `0` denotes a clean baseline, `1` ownership errors, `3` other compiler errors alone and `2` an invocation or tool failure. Analysis interrupted with Ctrl-C returns `130`. For regular analyses only parse reports from `0`, `1` or `3`. See the partial matrix exception below. A clean audit can return `0` with advisory findings. A clean check can return `0` with a failing test baseline. Inspect test evidence separately and retain `cargo test` as the CI gate. `--tests` **before** the separator is a deprecated alias for `--verify-tests`. `-- --tests` selects Cargo test targets for compilation.

| JSON path | Meaning |
| --- | --- |
| `schema`, `version`, `report_id` | Both numeric fields equal 4. The 16-character report ID pins a selection via `--report ID`. Use `cargo borrowmap --version` for the installed package version. |
| `workspace`, `timestamp`, `git` | Local absolute root, Unix seconds and optional snapshot of Git HEAD and tracked dirty state. This is a snapshot, with no live editor connection. |
| `by.judge`, `by.version`, `by.command`, `by.check` | Judge, compiler version, display invocation and actual baseline check. Never execute strings copied from a downloaded report. |
| `selection` | Effective Cargo selection, known and inactive features, omitted packages, targets, profile and widening hints. When `exact` is false the member list cannot be resolved precisely. |
| `invocation`, `inputs` | Relative working directory, Cargo flags, optional profile, test scope, unit-only flag and timeout. Recorded relative inputs map to SHA-256 or null for a tracked absence. |
| `input_names`, `input_stamps` | Optional additional fingerprints of the scanned Cargo input list and file metadata. These improve detection of additions and saves. Content hashes are still checked. |
| `audit_gaps[]` | Unconfirmed source sites with package, file, location, category, reason and an optional configuration. Absence of confirmation does not prove inactivity. |
| `cases[].impact`, `cases[].impact_reason` | Optional ranking of audit sites. `direct` comes first, `indirect` suggests work may move into a callee and `low` covers cases such as empty helpers. Reasons are supplied when the rank is lowered. It conveys no compiler, test or apply authority. |
| `matrix.site_attempts` | Optional sum of the inspected site counts from completed configurations. Repeated observations count separately. See `audit_counts.sites` for distinct sites. |
| `matrix`, `cases[].matrix_evidence` | Optional sampled feature builds and per-site observations. Each row retains its own verification scope. Comparison reports never contain actionable edits. |
| `ok`, `baseline`, `seeded_units` | Baseline success, `workspace-locked` or `scratch`, and count of copied registry units. |
| `retained_units` | Registry units seeded for reuse before the final space policy. |
| `scratch_bytes`, `scratch_evicted_bytes` | At the top level, unique logical file bytes left in the private copy and bytes removed during final retention. A value of zero is meaningful. Neither field measures peak usage or includes reports, undo, the developer’s build, pre-run cleanup or earlier discarded trials. A matrix row’s `scratch_bytes` is a pre-retention estimate of a shared tree and may count linked files repeatedly. Do not sum rows. |
| `scratch_warning` | If the cache could not be inspected or trimmed safely, the reason replaces the two measurements. Never assume a missing measurement means zero. |
| `invocation.cache_mib` | Effective retention budget in MiB for that run, including a default or environment setting. Zero requests low storage. |
| `member_manifests` | Cargo package manifests relative to the workspace root. The CLI can recognize a member offline from a verified report. These values never choose deletion targets. |
| `application` | Optional read-only state (`applied`, `undone`, `forgotten`, `stale` or `unavailable` when the state directory is inaccessible) and original applied numbers. A saved number is not sufficient authorization. |
| `packages`, `compiled_packages`, `failed_packages` | Member names, observed compiler artifacts and package failures in the baseline. |
| `cases[]`, `other[]` | Ownership findings or audit entries, and separate compiler errors. |
| `id`, `code`, `title`, `kind`, `package`, `function` | Run-local finding ID, optional compiler code (may be empty), message, category, package and optional function. |
| `pins[]`, `suggestions[]`, `rendered`, `lens`, `borrow_hint`, `guidance` | Source evidence, structured replacements, diagnostic, optional signature evidence and fallback advice. When all the compiling alternatives are blocked, `guidance` names the first review-only diff and suggests a next step for its blocker. Other alternatives can have different blockers. Locations are one-based. |
| `fixes[]`, `omitted_candidates` | Ordered alternatives and optional count beyond the candidate budget. |
| `fixes[].origin`, `kind`, `family`, `class`, `cost` | Proposal source, transformation kind, generator group, edit class and readable description. |
| `modified_files`, `patch`, `edits[]` | Affected paths, unified diff and exact edits in source order. Each edit includes file, line, column (`col`), original-file SHA-256 (`hash`), `before`, `replacement` and a zero-based half-open UTF-8 byte interval `[start, end)`. |
| `tests`, `fixes[].tests` | Optional baseline summary, failures and skipped packages, plus per-change evidence including new failures or incomplete runs. |
| `by_kind`, `targets`, `active_features` | Counts of passed, failed and ignored cases by kind and target, with feature evidence for observed workspace artifacts. |
| `selected`, `protected`, `ran`, `exercised`, `empty_edited` | Requested test packages, workspace exclusions, observed harnesses, direct case or custom-harness execution and edited packages with empty harnesses. |
| `edited_tested_after_only` | Edited members whose own tests executed after the change with no matching baseline execution. Passing after the edit is useful evidence. The original behavior was unobserved. |
| `new_failure_details`, `existing_failure_details`, `missing`, `lost_features` | Each failure has a package, source, kind, target, name and ID. Missing cases and lost features need investigation. |
| `trace[]` | Purpose, display command, elapsed milliseconds and exit success for subprocess checks. |
| `audit`, `examined`, `audit_counts`, `audit_diff`, `cases[].category` | Optional audit marker, attempted sites, finding and omission totals, tracked-only Git scope and category. Signature observations remain advisory. `audit_counts.untried` counts the sites that were left when somebody ended the search early. |

For a read-only consumer, use a command such as the following in a trusted checkout.

```python
import json
import subprocess

run = subprocess.run(["cargo", "borrowmap", "--json"], stdout=subprocess.PIPE)
if run.returncode not in (0, 1, 3):
    raise SystemExit(run.returncode)
report = json.loads(run.stdout)
if report.get("schema") != 4:
    raise SystemExit("Unsupported BorrowMap report")
if report.get("application"):
    raise SystemExit("Read-only report")
for case in report["cases"]:
    best = next((f for f in case["fixes"] if f["check"] == "ok"
                 and f["tier"] in ("local", "review") and f.get("number")), None)
    if best:
        print(case["id"], best["tier"], best["cost"], best["proof"])
        print(best["patch"])
    else:
        print(case["id"], case.get("guidance", "No numbered fix"))
for error in report["other"]:
    print(error["title"])
```

Keep any editor integration or automated assistant experiment behind the [field decision](Field-study.md).

## Feature comparison protocol

`cargo borrowmap audit --matrix --plan --json` emits a separate `borrowmap-matrix-plan` object with ordered rows, omissions and budgets. It is a planning response, outside the saved report schema. It reads local project data and Cargo metadata without building or replacing the saved analysis. Do not execute display command strings from responses.

Adding `--verify-tests` to the plan requests a provisional `test_plan`. It identifies `scope`, `unit_only`, proposed `packages`, policy `excluded` packages and `passes_at_most`. The estimate counts one baseline and up to one pass per discovered site per planned build, before Git filtering or activity probes, or zero with no eligible packages. A pass can cover several targets or zero test cases. Planning never executes tests, proves reachability or establishes a baseline.

`cargo borrowmap audit --matrix --json` executes the sampled builds and produces a schema 4 report with `matrix.kind = "borrowmap-matrix"` when a result can be saved. Read `matrix.rows[]` for each selection, status (`complete`, `failed`, `incomplete` or `skipped`), reason, observed compiler work and available evidence. `matrix.omitted_count` records proposals outside the plan. `matrix.partial` describes the planned rows, independent of the number of unplanned combinations. Top-level details of a representative build cannot be generalized to every row.

If some planned rows failed or did not finish, status `2` can accompany a usable partial report. Accept this exception only for an explicit matrix request with a valid schema 4 object, `matrix.partial = true` and at least one completed build. Report the missing rows. If no row completes, no new result is published. Cancellation also leaves the old result in place. Never treat a prior `latest.json` as evidence for a failed command.

Each successfully inspected site has an observation per recorded build. An unconfirmed probe does not prove inactivity. Inspect row status and the per-site outcomes for missing work, even if another build of that site compiled. Counts of passing tests are per pass and must never be added together as unique tests.

Every matrix result has `matrix.review_only = true`. An inspectable suggestion can have an `rN` review ID, an empty `edits` list and a diff. The schema forbids numbered matrix edits. Inspect `matrix_evidence` and run a separate single-build audit before considering a change. See [the feature exercise](../cli/README.md#compare-feature-builds) for a practical example.
