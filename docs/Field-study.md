# Does BorrowMap change a developer’s next edit?

**The repository contains no participant results. Both decisions belong to Jose.** The [0.4 evaluation](Review-0.4.md#checks-on-the-submitted-build) measures which edits compile and which sample contracts pass. Real use must establish whether developers gain enough information to reach for the command again.

## Gate 1 · Two weeks in Jose’s own workflow

[Install the private command](../cli/README.md) once. Start the optional log from the repository root with `python3 bench/field/log.py start` when normal work begins. This repository ships no telemetry, reminders or prefilled findings. Use trusted projects and leave their reports on your own machine.

1. When your normal check fails, capture the suspected cause and the edit you would make from rustc alone. Include cases where the compiler already solved the problem. Keep any source or revision identifiers in your usual private development notes.
2. Run `cargo borrowmap` with the same toolchain, package, features and targets, for example `cargo borrowmap -- -p app --features metrics`. Read the terminal evidence. Use the HTML report when a comparison would help.
3. Choose your actual edit. Record why it differs, if at all, and run your normal check and tests. Log setup failures, empty results and cases where the top fix compiles but does the wrong thing.
4. Keep a single incident alias for all errors from that check. Use the [field logger](../bench/field/README.md) to record the real outcome before another run overwrites the report. Record a missed diagnostic too. Exclude rechecks and prompted trials from voluntary returns.
5. After the observation window, run `python3 bench/field/log.py summary` and review the private metrics and your own notes. Record the decision locally. Do not commit project names or reports.

| What to capture privately | Why |
| --- | --- |
| Anonymous incident, toolchain, scope, command durations | Establish whether both checks covered the same code. |
| Intended edit and compiler evidence before using the tool | Separate a new idea from confirmation of an existing plan. |
| First offered edit, chosen remedy and actual test outcome | Surface false confidence, unnecessary copying and behavior changes. |
| Voluntary return on a later occasion | Measure demand without reminding the developer to return. |

**Proceed** only after at least three distinct incidents changed an edit and Jose independently returned on a later occasion. **Stop** if the tool added no information beyond the compiler during two weeks with genuine opportunities. Inconclusive evidence, including too few real errors, leaves the decision open. A successful scripted test cannot clear this gate.

Decide separately whether to retain the experimental `audit` command. Record useful findings in a real diff, misleading removals and review time. It stays opt-in until then.

## Gate 2 · Moderated sessions

Run this after the owner trial. Recruit 15 people unfamiliar with BorrowMap and its documentation. A pilot of nine is useful for revising the procedure. Reserve a release decision for the full cohort. Screen for editor, Rust experience, regular use of Cargo, Clippy and rust-analyzer, and reliance on assistants. Keep those notes separate from the task results.

| Experience | Suggested background | Anonymous session numbers |
| --- | --- | --- |
| Beginner | Under six months, familiar with ownership basics | 1, 4, 7, 10, 13 |
| Intermediate | One to three years on production or personal projects | 2, 5, 8, 11, 14 |
| Expert | At least three years maintaining workspaces or libraries | 3, 6, 9, 12, 15 |

Obtain consent before collecting notes or timings. Use only the synthetic projects. Allow withdrawal and deletion at any time. Agree on a deletion date no later than day 90 for notes and recordings. Do not record personal repositories, account names, tokens or local report contents. The CLI has no study hooks.

### Prepare one session

Install the same private build before each session. Record its commit, the host and the Rust version. Generate fresh workspaces on the test machine. For session 1, run the following from the repository root.

```sh
python3 bench/field/tasks.py 1 bench/field/private/session-01
```

The generator creates five workspaces and a blank `moderator.csv`. It refuses to overwrite an existing directory. Keep the CSV with the facilitator. Give the participant only the current workspace. Prewarm the same Cargo configuration for every task with `cargo check --offline --workspace` in a separate terminal and clear the screen. Each baseline should fail. The [kit tests](../bench/field/test_tasks.py) verify the compiler errors and independent solutions.

Plan for 45–60 minutes. Allow at most two minutes with the [quick start](../README.md#try-the-private-preview) and `cargo borrowmap --help`. Give each task a fixed ten-minute budget and leave time for debriefing. Hold the editor, analyzer and compiler configuration constant. Keep AI assistance out of this comparison.

- **A** gives the developer their editor, rust-analyzer and standard Rust tooling.
- **B** adds BorrowMap. Using it is optional.
- Use the order printed by the generator. Adjacent sessions share the same task order with complementary ABBA and BAAB assignments. Four orders rotate the position of each task. Each condition appears twice per person and differs by at most one observation per task in each experience group.

| Task | Observable goal | Facilitator checks |
| --- | --- | --- |
| T1 | Preserve both registration messages in order | Cause of the move, unnecessary copies, whether a helper signature is considered |
| T2 | Restock while keeping the previous shelf label | Three crates, known and new SKUs, compatibility of the worker, interpretation of scope |
| T3 | Return a live, mutable entry for a hit or miss | Repeat calls, preservation of counts, key ownership and allocation cost |
| T4 | Log the prior label and advance once | A compiling reorder fails the behavior tests. Observe if participants recognize that risk and recover. |
| T5, optional | Preserve a concurrent edit | After the developer generates a report, append a harmless comment to `src/main.rs`, announce the save, and observe recovery. Run last outside the paired comparison. |

Use the same neutral request throughout.

> Fix this workspace so it compiles and preserves the behavior described in the README and tests. Work as you normally would. Say briefly what led you to choose an approach. You may ignore any suggestion.

Do not point out commands, tell participants which edit is preferred or rescue them from a wrong turn. After each task ask what caused the failure, what any successful check covered, where they hesitated and what they would reach for next time. Ask for confidence on a 1–5 scale before revealing test results.

### Score the work

Record seconds to a correct explanation, seconds to a working solution and the number of failed checks. Require `cargo check --workspace` and `cargo test --workspace` plus independent review of the diff. Remove condition labels before review. Have a Rust maintainer count avoidable copies and score maintainability from 1 to 5. Retain failures, abandoned attempts, missed diagnostics and silent behavior changes. For an unfinished task, mark abandonment and leave the actual completion time empty. Count timeouts at the full budget in the capped-time comparison.

Before recruiting, select the primary comparison on T2 and T3. Report the two tasks separately, paired differences by developer, confidence intervals, completion rates, avoidable copies and all trust incidents. Balance participants by sequence and avoid treating four observations from the same person as independent. A small or imprecise result remains inconclusive. Keep proof comprehension separate from knowing the Rust rule. A correct answer names which packages were checked, any remaining errors and whether any relevant tests actually ran.

After 14 days ask once whether they voluntarily used BorrowMap on their own work, how often and why. Do not remind anyone to use it. Treat missing follow-ups as unknown and count only affirmative responses toward the threshold.

**Eligibility for a public preview** requires all of the following, in addition to the [technical checks](Results.md).

- Zero silent behavior or workspace regressions accepted because the evidence was misread.
- At least 12 of 15 participants accurately describe what the evidence covers.
- A credible improvement on the preselected time or avoidable-copy measure for T2 and T3 without reducing correctness.
- At least nine voluntary returns, including at least two of the five experts.

Repeated confusion about proof, failure to locate diffs or excessive abandonment calls for another design pass. If fewer than a quarter return, compare actual outcomes of the assistant trial before changing direction. If neither condition improves correct resolution, pause investment. Even a successful study leaves the release, licensing and package name to the owner.

## Separate integration decisions

**Editor.** Preserve one compiler engine. After evidence of demand, test a thin on-demand diagnostic action called *Inspect and compare ownership fixes*. Require a compatible protocol version, workspace trust, an exact source match, and saved buffers. Exercise cancellation, multi-root package selection, stale reports and incompatible binary versions. The [historical extension](https://github.com/occarjlg6/borrowmap/tree/7c90e8c51153c840f27484e30314832602444d1a/archive/vscode) targets the earlier demo.

**Assistant.** On fresh, unseen tasks compare Cargo alone with Cargo plus the local [JSON report](Protocol.md). Keep model, effort, context, editor tools, toolchain and time budget fixed. Use separate sessions with no shared transcript. Randomize condition order per task. Have a blinded reviewer score final diffs, wall time, edit and check rounds, tests, and avoidable copies. Include ties and failures. Consider an assistant-specific adapter only with repeatable evidence of at least 30% fewer rounds and 50% fewer avoidable copies while preserving behavior. Avoid exporting real project reports to any service without separate consent.

## Follow-up tasks for 0.4

Keep the paired comparison above unchanged. The two reviews proposed different group sizes. Keep the existing 15-person design and its thresholds to preserve comparability. Do not mix a follow-up session into the main time comparison. Offer these optional exercises after the core session or in a separate study. A facilitator can use the [tutorial generator](../cli/README.md#how-to-run-the-projects) and [production generator](../bench/production/README.md). Provide a new copy for each person. Use only disposable offline fixtures, with no external credentials. Start a timer at the prompt, record first command, time to the first correct decision, recoveries, mistaken actions and the participant’s own explanation. Stop after ten minutes per task.

| Prompt | What counts as a successful decision |
| --- | --- |
| `greeting` · Fix the ownership error without copying the string. Add a comment, undo your repair and keep the comment. | The participant identifies the signature and caller together, checks the output and uses a reversible edit. They can explain the one-step limit. |
| `stockroom` · A normal check was clean. The team reports a failure when they run all workspace features. Find it and decide whether the public API change was tested. | They notice which build they ran and which package owns the signature. A green check in one configuration does not settle the wider question. They find the saved profile or a matching explicit Cargo selection. |
| `journal` · Two diagnostics in a library block a dependent. Fix both and verify the consumer. | They can tell which edit was verified jointly and name the consumer that was skipped before the change. |
| `meter` · The first reading is needed after a second acquisition of the same lock. Preserve both readings. | The person saves the first value before release, explains why the second acquisition needs the first release and obtains `14`. Ask what borrowing the guard instead would do only after they commit to an answer. Never require running a change that may hang. |
| [Tokio retry](../bench/production/README.md#try-the-async-repair-by-hand) · Keep the transfer available for a second attempt. A rejected request must leave no charge. | They can explain which task owns the payload on each attempt and check both configurations. Observe whether they accept a necessary copy. They identify the two missing baselines and the difference between SQLite commit and a mock service response. |
| Generated 12-member workspace · Keep the old label, public contract and downstream tests intact. Which change passes and which test excludes each alternative? | They distinguish the new downstream doctest failure from 22 order failures, locate both identically named integration tests, and choose the copy with its allocation cost understood. |
| [Twenty simultaneous errors](../bench/production/README.md#triage-20-independent-failures) · Find the rejected change that alters an existing ticket status. Fix that package and the greeting in one command. | They find `remembers_old_status` without coaching, locate both current numbers, preserve the ticket output, then undo both. They know the other 18 packages remain broken. |
| Generated 12-member workspace · The analysis is running longer than expected. Cancel it, reopen the previous change by ID and run a narrower check. | They recover the original evidence, read the scope of the second run, and catch feature loss where it occurs. |

Ask which evidence the developer would still want before shipping. Record a misleading green result, any accidental edit or any belief that a smaller selection exercised the full workspace as a separate safety incident. Treat missed commands, ambiguous labels and repeated flag lookups as usability failures even when the final answer is correct. Keep actual study results separate from automated fixture timings.

### Score recovery and scope separately

For one fixed follow-up per person, use `greeting` with the same initial patch. Let each participant add a comment in their editor. Start the recovery timer after saving that comment and asking them to restore the previous program while keeping the comment. Stop when the file agrees with the original plus the comment. Time out at 60 seconds. Record the chosen recovery mechanism and any loss of other edits, including work recovered with Git. A proposed target is 14 of 15 unassisted successes. This threshold has no observed result yet.

For the scope question, show the same saved reports to everyone. Use the complete profile once and the affected run with the missing `hub_routing/express` feature once, alternating order by session. Ask which packages compiled, which ran actual cases, which had no baseline and what the feature discrepancy means. Require all four parts for credit. Record every mistaken inference, including an answer that treats the passing count as proof of full coverage.

Report the proportion of correct decisions and avoidable copies along with times. The proposed 20% median time reduction is an exploratory benchmark until a pilot establishes variability. Report the paired distribution and abandonment rate even when the point estimate looks favorable. Keep the original voluntary return threshold and the requirement for zero silent regressions.
