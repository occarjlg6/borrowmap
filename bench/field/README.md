# Gate 1 on your own projects

This opt-in log covers the field set in the second review, §4, Phase 1 and Gate 1.
Run it from the repository root with Python 3.11 or later. BorrowMap never runs it
automatically. It uses only Python's standard library and has no network calls.

## Record the work you actually do

1. Read the [field study](../../docs/Field-study.md). On the first day of normal
   work, run `python3 bench/field/log.py start` once. The date comes from your machine.
2. When your normal check fails, note your intended edit and read rustc's hints.
   Run BorrowMap with the same configuration. If timing both commands, record
   comparable wall-clock seconds on a warm build. Keep the report until you
   log all its errors. Running BorrowMap again replaces it.
3. After choosing and verifying a remedy, give the incident a fresh anonymous
   alias such as `work01`. Use the same alias for every ownership diagnostic from
   this check. A repeat check of the same error does not create another incident.

These commands illustrate the argument format. Substitute your own observations
and use the second form only when the compiler error was missing from BorrowMap.

```sh
python3 bench/field/log.py add work01 /path/to/target/borrowmap/latest.json \
  --case 1 --chosen 'borrow the iterator' --class 0 --rustc no \
  --insight yes --changed --check-seconds 1.1 --borrowmap-seconds 1.8

python3 bench/field/log.py add work01 --missed E0502 --case 1 \
  --chosen 'finish reading before mutation' --class 1 --insight no
```

- `--case` counts from 1 in the report's `cases` array. The top-level number
  printed for `cargo borrowmap apply` identifies a fix. Ignore it here.
  For missed errors, number them separately from 1. Use `--missed unknown`
  for a diagnostic without an E-code. Include tool failures and empty reports.
- `--chosen` is a short plain-language summary of the remedy you used.
  `--class` describes its cost under the review's §3.3 ladder.

  | Class | Remedy |
  | --- | --- |
  | 0 | Borrow instead of taking ownership |
  | 1 | End the borrow sooner |
  | 2 | Ask for less at the callee |
  | 3 | Take a value out or split access |
  | 4 | Make an owned copy |
  | 5 | Change the design |

- `--rustc yes` means the compiler already printed the **first accepted** fix.
  Answer from the original output even if you chose a different remedy.
  Omit this flag when there was no accepted fix.
- `--insight yes` means BorrowMap told you something you did not learn from
  rustc. Include `--changed` if that affected your actual edit. Add
  `--voluntary` only when you returned to BorrowMap on a later incident
  without a reminder.
- Both timings are optional. Supply the pair once per incident. Leave both
  out if the scopes or conditions differ. Reusing the same pair is fine.

## Read the results

Every command refreshes `bench/field/private/metrics.json`. Run
`python3 bench/field/log.py summary` to refresh it after time passes.

The first five metrics are counts over `errors`, including missed cases.
For schema 4 the offer is the first numbered fix with `check == "ok"`.
The legacy schema 3 reader uses the first accepted fix. Both estimate cost
from the actual text changes with [the independent scorer](../cost.py).
A swap or an unrecognized edit is unrated. It cannot count as cheapest.
Partial, rejected, unverified and blocked fixes receive no credit in schema 4.
Keep a record of the rubric version when comparing observations across releases.

| Metric | Measurement |
| --- | --- |
| Read | Compiler ownership errors that became cases |
| Offered | Cases with at least one accepted fix |
| Cheapest | First accepted class less than or equal to your chosen class |
| Worse | First accepted fix is class 4 and yours is not |
| New | Cheapest and you confirmed rustc did not print that fix |
| Wait | Median of BorrowMap seconds minus plain check seconds, once per timed incident. Null if unmeasured |

These comparisons depend on your classifications and the report's cost
heuristics. They do not measure semantic equivalence or actual allocations.

Gate 1 counts distinct incidents, so a change clearing four diagnostics counts
once. After 14 elapsed days, three changed edits and at least one voluntary
return are a go signal. If there were observations but no new information,
the stop signal takes precedence. Mixed evidence calls for review. With no
logged errors the study stays open. The owner makes the decision.

## Keep the record private

The repository ignores `bench/field/private/`. The script saves your alias,
dates, error code, index, class comparison, timing and manual responses,
including your remedy description. It does not copy project paths, source,
patches, test logs or compiler messages. Avoid identifiers, code and secrets
in aliases and descriptions. Shell history may contain arguments. This is
a private scorecard, not a way to replay a private repository.

A duplicate alias and case index cannot overwrite a record. To correct a
mistake, remove just its `error-ALIAS-case-N.json` or
`error-ALIAS-missed-N.json` locally and log it again. Delete the private
directory to discard the entire study. Do not commit or upload it.

Check the script with `python3 -B -m unittest discover -s bench/field -v`.
Tests use synthetic records in temporary directories, independent of the study.

## External sessions after Gate 1

Use an unoccupied local directory for each [moderated session](../../docs/Field-study.md).
For instance, `python3 bench/field/tasks.py 1 bench/field/private/session-01`
creates a fresh five-workspace kit and a blank `moderator.csv`. Nothing is
observed automatically. Never send the notes, personal identifiers or a
participant’s repository to the project. Test the fixtures with
`python3 -B -m unittest discover -s bench/field`.
