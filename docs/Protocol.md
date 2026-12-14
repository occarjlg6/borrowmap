# How BorrowMap checks a proposal

This describes the private command’s [JSON Schema 3 contract](report-v3.schema.json). Treat reports as confidential build output. Never execute strings from a compiler message or a downloaded report.

## What was checked

1. [The command](../cli/src/main.rs) reads the Cargo workspace, locks its local state and mirrors the source. It runs the developer’s check with Cargo’s JSON output and keeps independent packages building after a failure. A completed build stream is required. The diagnostic reader retains primary and secondary spans, including the compiler’s actual labels and edits. It de-duplicates repeated diagnostics across targets.
2. [The search](../cli/src/lab.rs) considers every well-formed local compiler replacement regardless of applicability. A hint in prose has no patch. Invalid ranges, unsupported files and overlapping spans cannot become a trial. The local generators propose additional diffs using Rust syntax. Suggestions are deduplicated by patch. No generator can declare an edit successful.
3. [Signature inspection](../cli/src/lab/lens.rs) uses temporary type and arity mismatches to ask the same compiler for type and definition evidence. Its lifetime explanation is an inference from the signature. Removing a tie is a separate compiler trial. A shortened input requirement that compiles may change a public contract.
4. [Site verification](../cli/src/lab/proof.rs) reuses the compiler’s active diagnostic span or statement for local repairs. For other sites it injects a unique unknown macro and requires the expected error at the corresponding file and translated byte position. A dependency probe that suppresses the caller triggers a package-specific retry. A clean audit has no diagnostic evidence and requires a probe. Conditional and ambiguous sites can be skipped.
5. The engine changes the mirror, runs the check and restores the source. Only independent local body edits in different functions may share a trial. New errors attributable to one function take that edit out of the group. The tool reruns apparent successes without those changes. Ambiguous groups are divided. A narrowed check includes reverse path dependencies, even for body edits. The command keeps the original selection where dependency features could change.
6. The judge matches baseline diagnostics by package, code, message, file and primary byte position translated through the edits. It counts duplicate messages separately. A same-message error moving within the same function also counts against the fix. Removed target and no new error means `ok`. If new errors are confined to the same function, the result can be `partial`. Other failures are `rejected`. A skipped probe is `unverified`.
7. [Optional test comparisons](../cli/src/lab/testing.rs) run each accepted edit by itself. A new failure or incomplete harness run withholds the apply number. [Apply](../cli/src/apply.rs) separately validates report integrity, workspace, file hashes, exact byte ranges and original text.

The compiler determines acceptance for this invocation. Changes in type errors, macro expansion, conditional compilation and dependent builds can change which later diagnostics the compiler emits. A passing batch provides weaker evidence than checking each edit alone. Always run the real check after applying a patch.

## Cost and search order

The [ranker](../cli/src/lab/rank.rs) looks at the changed text and signature position. The class describes the kind of change. Ordering is a recommendation. An effectful statement swap falls behind a signature change, matching the Store example. Method names cannot establish whether a clone allocates, how large a copied value is or whether a suggested rewrite preserves business behavior.

| Class | Change | Review before choosing |
| --- | --- | --- |
| 0 | Borrow, use an iterator by reference, adjust binding mutability | Check the type expected by the consumer. |
| 1 | Shorten a borrow, move a use, narrow a block, drop a guard or move a capture | Check execution and destruction order. |
| 2 | Loosen a signature, access one field, or review an unclassified change | Review API visibility and invariants hidden behind the method. |
| 3 | Take a value, save a field, or split collection access | Inspect the value left behind, checks and key movement. |
| 4 | Clone or create owned data | Inspect the type and frequency. |
| 5 | Introduce shared ownership or scoped threads | Review scheduling, waiting and synchronization. |

Use `--max-family N` for evaluation. This controls search and is independent of cost. The compiler-only floor is `0`. [Local changes](../cli/src/lab/local.rs) cover borrowing, field access, earlier endings and taking values. [Signature search](../cli/src/lab/lens.rs) contributes requirement, field, movement and ownership alternatives. [Structural proposals](../cli/src/lab/structural.rs) cover collection APIs, owning data in closures and loops, returns and thread choices.

| Family | Additional proposals |
| --- | --- |
| 1 | Borrow a value or pattern, iterate by reference, project with `as_ref` or `as_deref` |
| 2 | Use one field in place of a whole-object operation |
| 3 | Relax an input lifetime or receiver requirement |
| 4 | Reorder, block or end a live use |
| 5 | Snapshot a field, `mem::take` or `Option::take` |
| 6 | Entry API and disjoint mutable access |
| 7 | Copy before a closure, own a loop value or return owned data |
| 8 | Thread-safe ownership or scoped work |

Each generator handles restricted syntax. Fallback guidance describes an approach to investigate and is never numbered as a repair. Search does not cover arbitrary Rust transformations.

## Report contract

Run `cargo borrowmap --json -- --offline` in the sample workspace. The same UTF-8 object is stored in `target/borrowmap/latest.json`. A tool failure produces stderr and exit 2. Accept exit 0 or 1 before parsing. Check `schema` before using fields. New optional fields may appear within a version. A breaking change requires a new schema.

| JSON path | Meaning |
| --- | --- |
| `schema`, `version` | Report schema number, currently 3. Use `cargo borrowmap --version` for the installed package version. |
| `by.judge`, `by.version`, `by.command` | Compiler, toolchain version and baseline command for display. |
| `workspace`, `packages`, `timestamp` | Local absolute root, member names and Unix seconds. |
| `ok` | Whether the baseline Cargo process succeeded. |
| `cases[]`, `other[]` | Ownership findings and unrelated diagnostics. The latter can block further analysis. |
| `cases[].id`, `code`, `title`, `kind`, `package`, `function` | Run-local identity, compiler details and optional enclosing function. A code can be empty for an unnumbered diagnostic. |
| `pins[]`, `suggestions[]`, `rendered`, `lens` | Source evidence, structured compiler edits, original diagnostic and optional callee evidence. Lines and columns are one-based. Compiler byte offsets are zero-based. |
| `fixes[]` | Ordered proposals. Check `check` and `number` before offering apply. |
| `fixes[].origin`, `family`, `class`, `cost` | Proposal source, search family, numeric cost class and human explanation. |
| `check`, `proof`, `remaining`, `scope`, `batch` | Per-fix status, readable outcome, remaining error count in that check, selected packages and group size. Unverified proposals lack trial details. |
| `error`, `new_errors[]` | Compiler evidence attributable to the proposal when available. |
| `number`, `patch`, `edits[]` | Optional one-based apply number, unified diff and exact edits. Each edit has `file`, `line`, `col`, `start`, `end`, `before`, `replacement` and `hash`. Offsets describe the half-open UTF-8 byte interval in the original file. Hash is the lowercase SHA-256 of that file. |
| `tests`, `fixes[].tests` | Optional baseline test results and per-change differences, including failures and skipped packages. |
| `guidance`, `trace[]` | Optional fallback advice on a case, and top-level command log with purpose, display command, elapsed milliseconds and exit success. |
| `audit`, `examined`, `cases[].category` | Clean-build audit marker, attempted site count and category. Signature findings have no applicable patch. |

For a local program that displays the first eligible proposal, run the following in a trusted workspace.

```python
import json
import subprocess

run = subprocess.run(["cargo", "borrowmap", "--json"], stdout=subprocess.PIPE)
if run.returncode not in (0, 1):
    raise SystemExit(run.returncode)
report = json.loads(run.stdout)
if report.get("schema") != 3:
    raise SystemExit("Unsupported BorrowMap report")
for case in report["cases"]:
    best = next((f for f in case["fixes"]
                 if f["check"] == "ok" and f.get("number")), None)
    if best:
        print(case["id"], best["cost"], best["proof"])
        print(best["patch"])
    else:
        print(case["id"], case.get("guidance", "Review only"))
```

Keep any editor integration or automated assistant experiment behind the [field decision](Field-study.md).
