# Verification and JSON protocol

The private CLI emits [JSON Schema 4](report-v4.schema.json). [Schema 3](report-v3.schema.json) remains available for historical data. A version 3 client must update before it reads a version 4 report. Validate the numeric `schema` field before inspecting the other fields. Optional fields can be added within a version. Breaking changes require a new version. [Contract tests](../cli/tests/protocol.py) validate real CLI output against the schema.

The receipt for the current schema contains `v4:` and the SHA-256 of the exact saved JSON. The older client expects a bare 64-byte digest. After switching between these versions, start with `cargo borrowmap`. A local receipt for the wrong format, an incomplete record of inputs or an unknown risk tier cannot authorize an edit. [Upgrade tests](../cli/tests/native.py) exercise both preview and application without changing an incompatible report’s source files.

## What a successful check means

**The targeted diagnostic disappeared and the compiler reported no new error in the checked scope.** Other baseline errors can remain. A batch supplies evidence for the group. Only an individual run measures the result of that edit alone. No compiler result guarantees preserved behavior, good performance or compatibility with users outside the workspace.

1. [Analysis](../cli/src/main.rs) reads the saved Cargo workspace and serializes access to BorrowMap’s files. When a regular lockfile is available and the workspace has no custom build or procedural macro targets, the command tries a locked baseline check against the original Cargo cache. Failure to obtain a usable stream falls back to scratch. A clean locked check normally needs no mirror.
2. [The workspace mirror](../cli/src/workspace.rs) supplies private trial sources. [Dependency seeding](../cli/src/cache.rs) copies eligible registry build units into the trial cache, within a size budget. Cargo still verifies fingerprints. A missing unit or unfamiliar layout falls back to ordinary compilation. All experimental edits and probes run on private copies.
3. [The reader](../cli/src/lib.rs) retains compiler locations, labels, structured replacements and rendered diagnostics. It separates ownership errors from other failures. An expansion’s call site can explain where to edit while the primary span retains the compiler’s actual location. An absent span or an external file cannot authorize an edit.
4. [The search](../cli/src/lab.rs) combines structured compiler suggestions with syntax-directed proposals. It rejects invalid ranges and overlapping edits, coalesces equal patches and budgets six candidate trials per finding. A prose hint cannot become a patch. [Signature inspection](../cli/src/lab/lens.rs) resolves unambiguous definitions locally and can ask the compiler for definition or type evidence with disposable probes. An inferred lifetime tie is a hypothesis until a separate check tests the change.
5. [Site verification](../cli/src/lab/proof.rs) reuses the active diagnostic span or statement when possible. Otherwise it inserts a unique unknown macro and looks for the expected error at the corresponding translated byte position. Conditional or ambiguous sites can remain unverified. A clean audit requires its own evidence of activity.
6. [Package selection](../cli/src/lab/scope.rs) follows the edited packages to their transitive workspace consumers. It uses Cargo metadata for path edges and can resolve ambiguous names and registry redirects from the lockfile. Trial ordering favors leaf crates. It only narrows the original check when its dependency and feature checks permit it. Changes affecting consumers outside the initial selection receive an additional compiler check. Success in a broader configuration cannot override failure under the requested configuration. Features, target triples, optional dependencies and external consumers outside the checks remain open questions.
7. Up to 32 independent body edits in different functions can share a check. Signature changes, async functions and opaque return types are kept separate. The driver retries ambiguous groups in smaller sets and rechecks apparent successes after removing failed candidates. It matches diagnostics by package, message, code, file, translated primary offset and multiplicity. A matching error moved inside the same function can still refute a proposal.
8. With `--verify-tests` the [test runner](../cli/src/lab/testing.rs) checks accepted edits individually, using `cargo test --no-fail-fast -p PACKAGE` for selected packages. The extra compiler check of other workspace consumers does **not** expand the test selection. The baseline can skip unbuildable packages. New failures and incomplete comparisons withhold apply numbers. Zero executed tests provide no behavioral evidence.
9. [Apply](../cli/src/apply.rs) requires the local report, an independent local receipt and matching recorded inputs. `show` can display alternatives. `apply --dry-run` validates a compatible selection without compiling. An actual multi-selection or a single member of a batch triggers a fresh combined or individual check in scratch and repeats requested test verification. The tool stages each file and consumes the receipt before replacing files. See [local data and trust](../SECURITY.md) for rollback and concurrency limits.

## How to read an alternative

| Field | Interpretation |
| --- | --- |
| `check` | `ok` resolved the target under the recorded checks. `partial` uncovered a related error. `rejected` failed the trial. `unverified` lacks adequate evidence. |
| `tier` | `local` is a lower-risk candidate. `review` calls for extra judgment about effects, APIs, synchronization or another hazard. `blocked` cannot be applied, including a compiling change with a new test failure. |
| `number` | A positive integer grants a selection in **this report**. Missing means preview or advice only. Always check `check` and `tier` as well. |
| `verified_solo`, `batch` | Whether this compiler trial ran alone and how many changes shared the run. Absence provides no such evidence. |
| `remaining_basis = observed` | `remaining` counts other observed errors in this trial. |
| `remaining_basis = checked_plus_unchecked_baseline` | `remaining` combines the observed count with original errors outside a narrowed check. |
| `remaining_basis = baseline_outside_function` | `remaining` counts original errors outside the targeted function. `batch_remaining` describes the group result. Neither predicts the exact result of applying this change alone. |
| `scope`, `verified_dependents`, `unchecked_dependents` | Human-readable trial scope, successfully compiled affected members including the edited package, and affected members lacking compiler evidence. A failed package is distinct from an unobserved one. |
| `proof`, `error`, `new_errors` | Display summary and optional details. Use the structured fields for logic. |

A test failure can coexist with `check: "ok"`. The CLI and HTML put numbered local candidates first, then numbered review candidates, then unnumbered attempts. An unnumbered alternative is never the default applicable edit. A patch repeated under multiple diagnostics shares one `patch_id` and one number. `addresses` lists the run-local findings it targets. Do not apply a repeated patch twice.

## Ranking and cost

[Ranking](../cli/src/lab/rank.rs) uses a typed candidate kind and the edited function’s visibility. `dimensions` describes allocation, evaluation effects, API scope, synchronization and possible panics. `risks` lists concrete caveats. They are conservative descriptions of the transformation. A method called `clone` might copy a handle, allocate, perform work or change observable state. Only the programmer can assess those effects for an arbitrary type.

A potential public library signature change is a review decision even if all known consumers compile. A local owned value may therefore rank ahead of a cheaper public lifetime relaxation. Statement reordering across observable operations requires review. The binding-order check is intentionally narrow. Even reordered bindings can drop in a different order.

| `class` | Examples |
| --- | --- |
| 0 | Borrow, project a reference, adjust binding mutability |
| 1 | Shorten a scope, change ordering, move a capture |
| 2 | Change a signature, access one field, review an unclassified compiler edit |
| 3 | Take a value, save an input, split or filter a collection |
| 4 | Clone or create owned data |
| 5 | Introduce shared ownership or scoped work |

`family` identifies the generator group, independently of class or rank. The hidden `--max-family N` is for benchmark ablations. The compiler-only group is 0. Higher groups explore [local edits](../cli/src/lab/local.rs), [reference changes](../cli/src/lab/references.rs), [parameter refactoring](../cli/src/lab/parameter.rs), [callee requirements](../cli/src/lab/lens.rs), [collection and guard idioms](../cli/src/lab/idioms.rs) and [structural alternatives](../cli/src/lab/structural.rs). [Benchmark costs](../bench/cost.py) are estimated independently from changed tokens.

## Machine interface

Run `cargo borrowmap --json -- --offline` in a trusted workspace. Stdout carries a single UTF-8 object that matches `target/borrowmap/latest.json`. Exit `0` denotes a clean baseline, `1` ownership errors, `3` other compiler errors alone and `2` an invocation or tool failure. Handle `2` before parsing. A clean audit can return `0` with advisory findings. Test results are separate. `--tests` **before** the separator is a compatibility alias for `--verify-tests`. `-- --tests` selects Cargo test targets for compilation.

| JSON path | Meaning |
| --- | --- |
| `schema`, `version`, `report_id` | Both numeric fields equal 4. The 16-character report ID pins a selection via `--report ID`. Use `cargo borrowmap --version` for the installed package version. |
| `workspace`, `timestamp`, `git` | Local absolute root, Unix seconds and optional snapshot of Git HEAD and tracked dirty state. This is a snapshot, with no live editor connection. |
| `by.judge`, `by.version`, `by.command`, `by.check` | Judge, compiler version, display invocation and actual baseline check. Never execute strings copied from a downloaded report. |
| `invocation`, `inputs` | Relative working directory, Cargo flags and test preference. Recorded relative inputs map to SHA-256 or null for a tracked absence. |
| `ok`, `baseline`, `seeded_units` | Baseline success, `workspace-locked` or `scratch`, and count of copied registry units. |
| `packages`, `compiled_packages`, `failed_packages` | Member names, observed compiler artifacts and package failures in the baseline. |
| `cases[]`, `other[]` | Ownership findings or audit entries, and separate compiler errors. |
| `id`, `code`, `title`, `kind`, `package`, `function` | Run-local finding ID, optional compiler code (may be empty), message, category, package and optional function. |
| `pins[]`, `suggestions[]`, `rendered`, `lens`, `guidance` | Source evidence, structured replacements, diagnostic, optional signature evidence and fallback advice. Locations are one-based. |
| `fixes[]`, `omitted_candidates` | Ordered alternatives and optional count beyond the candidate budget. |
| `fixes[].origin`, `kind`, `family`, `class`, `cost` | Proposal source, transformation kind, generator group, edit class and readable description. |
| `modified_files`, `patch`, `edits[]` | Affected paths, unified diff and exact edits in source order. Each edit includes file, line, column (`col`), original-file SHA-256 (`hash`), `before`, `replacement` and a zero-based half-open UTF-8 byte interval `[start, end)`. |
| `tests`, `fixes[].tests` | Optional baseline summary, failures and skipped packages, plus per-change evidence including new failures or incomplete runs. |
| `trace[]` | Purpose, display command, elapsed milliseconds and exit success for subprocess checks. |
| `audit`, `examined`, `cases[].category` | Optional clean-build audit marker, attempted site count and category. Signature observations remain advisory. |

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
