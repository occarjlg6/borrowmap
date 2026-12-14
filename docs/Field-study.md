# Does BorrowMap change a developer’s next edit?

**No real participant sessions have been run. Both decisions belong to Jose.** The [compiler benchmark](Results.md) measures which edits compile. Real use must establish whether developers gain enough information to reach for the command again.

## Gate 1 · Two weeks in Jose’s own workflow

[Install the private command](../cli/README.md) once. Start the optional log from the repository root with `python3 bench/field/log.py start` when normal work begins. This repository ships no telemetry, reminders or prefilled findings. Use trusted projects and leave their reports on your own machine.

1. When your normal check fails, capture the suspected cause and the edit you would make from rustc alone. Include cases where the compiler already solved the problem. Keep any source or revision identifiers in your usual private development notes.
2. Run `cargo borrowmap` with the same toolchain, package, features and targets, for example `cargo borrowmap -- -p app --features metrics`. Read the terminal evidence. Use the HTML report when a comparison would help.
3. Choose your actual edit. Record why it differs, if at all, and run your normal check and tests. Log setup failures, empty results and cases where the top fix compiles but does the wrong thing.
4. Keep a single incident alias for all errors from that check. Use the [field logger](../bench/field/README.md) to record the real outcome before another run overwrites the report. Record a missed diagnostic too. A recheck or prompted trial is not a new voluntary return.
5. After the observation window, run `python3 bench/field/log.py summary` and review the private metrics and your own notes. Record the decision locally. Do not commit project names or reports.

| What to capture privately | Why |
| --- | --- |
| Anonymous incident, toolchain, scope, command durations | Establish whether both checks covered the same code. |
| Intended edit and compiler evidence before using the tool | Separate a new idea from confirmation of an existing plan. |
| First offered edit, chosen remedy and actual test outcome | Surface false confidence, unnecessary copying and behavior changes. |
| Voluntary return on a later occasion | Measure demand without reminding the developer to return. |

**Proceed** only after at least three distinct incidents changed an edit and Jose independently returned on a later occasion. **Stop** if the tool added no information beyond the compiler during two weeks with genuine opportunities. Inconclusive evidence, including too few real errors, leaves the decision open. A successful scripted test cannot clear this gate.

Decide separately whether to retain the experimental `audit` command. Record useful findings in a real diff, misleading removals and review time. It stays opt-in until then.

## After Gate 1 · Editor and assistant trials

The [archived extension](../archive/README.md) speaks the old protocol. Keep it out of the installation path. If Gate 1 passes, add a VS Code diagnostic action called **BorrowMap: cheapest fix**. It should select a matching package, source position and code, display ranked proposals with the same evidence and diff as `--open`, and decline stale or unsaved buffer changes. Check the command version at startup. Verify command discovery, cancellations, workspace trust, an incompatible binary, multiple roots and a stale patch in an installed VSIX before distributing it.

The [JSON protocol](Protocol.md) includes a read-only invocation example. For a paired assistant trial, use new sessions on each hard program, with no reference solution or prior transcript. Hold the model, reasoning level, token budget, toolchain and time limit fixed. Randomize which condition runs first. Give one condition Cargo alone and the other Cargo plus the local JSON report. Save final diffs and compiler outcomes independently. Count edit/check rounds, explicit copies introduced, tests passed, elapsed time and class against the reference. Review behavior blind to the condition. Publish paired differences including ties and failures. Avoid a claim about assistant value if only pass counts improve through extra copying.

## Gate 2 · Five external Rust developers

Obtain consent for anonymous notes and a retention date. Do not request private code, upload reports or record a personal repository. Allow each participant to stop. Use the same clean sample copy per session. Give them the CLI in a terminal and a failing check. Ask them to diagnose a problem, select an edit, verify it and explain remaining uncertainty. Avoid naming the intended fix, pointing out a feature or asking them to praise the product.

Record what they did first, what they thought the proof covered, which costs changed their decision, and how they recovered from a wrong turn. End with a neutral invitation to say anything else. Count a use case only if they volunteered it. Offer an optional way to report a later use, without a reminder to use the tool.

| Participant | Spontaneously named a use | Used again the following week | Misunderstood proof or cost | Decision notes |
| --- | --- | --- | --- | --- |
| A | | | | |
| B | | | | |
| C | | | | |
| D | | | | |
| E | | | | |

Publication becomes eligible only when at least three of five volunteer a use and at least one uses the tool again the next week. This is a decision point. Publishing a crate makes its contents downloadable even after a yank. Keep the package private until the owner explicitly approves the release, name, licensing and contents.
