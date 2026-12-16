# Can I trust this fix?

A usability review of BorrowMap’s offline HTML report, comparing the private preview at `3b7fa43` with `preview/report-ux`. The [independent review brief](Fable.md) is for a second reviewer. These observations come from inspecting the interface, reading the implementation and exercising generated reports in Chromium. They do not measure human success or preference.

## The decision the report needs to support

In the [greeting exercise](../../cli/README.md#repair-a-moved-string) all three suggestions satisfy the compiler. One changes the function signature, one allocates for a cloned string, and one changes what the user sees. A developer who needs “logging” before “done” can still pick the wrong fix from three green results.

**Start with the call.** Line 7 gives the string to `log_name`. Line 8 tries to use it. If the function only reads its argument, fix 1 changes both ends of that call. Check the two edits together, the test status and the command tied to this report.

![The new report on a 1440 × 900 laptop viewport. All nine lines, both edits to borrow the string and the command are visible.](greeting.png)

[See the previous report at the same size](before.png)

## Findings and design decisions

| Priority | Observed obstacle | Decision in this preview | What could still go wrong |
| --- | --- | --- | --- |
| High | In nine lines, A–E identify five compiler spans. D and E both point to line 1. The developer also has to remember three fix numbers. | Keep numbers for fixes. Use real line numbers for the trace. Selecting a trace entry marks the relevant token, including distinct spans on one line. Show small examples continuously. | Big files still use excerpts. A view can omit an implementation detail. Expand context or consult the original diagnostic. |
| High | The initial diff and command extend past the first screen. The project configuration occupies its own block even when unchanged. | Use the header for run details. Place the diff, checked packages, tests and command together under the selected option. | Hidden run details may be missed. Baseline failures and incomplete runs still open automatically. Check discovery of feature and target omissions with real users. |
| High | A successful compiler check can accompany a behavior change or a new test failure. “Read first” alone gives little help. | Display the decision on each choice. For exact two-statement swaps, show which runs first. Keep other warnings. Show review IDs and a preview command for withheld fixes. | The order of statements is observable from the edit. The report cannot infer all runtime effects. A numbered fix can change behavior. |
| High | The two comparison panels each have their own command. The global copy key could silently choose one. | Require the explicit copy button in comparison. Keep compiler and test rows visible. Collapse other identical rows, with an option to reveal them. Escape returns to the selected fix. | Copying still transfers a command into another application. The user must run it in the right workspace. |
| Medium | A raw diff asks a reader to reconstruct the result. Long toolchain paths take space away from evidence. | Show old and new line numbers and highlight the changed portion of single-line pairs. **After edit** hides removed lines. Retain the full patch for copying, and full source paths in location titles. | This is an excerpt. Syntax coloring is approximate. The unified patch and compiler diagnostic remain authoritative. |
| Medium | On phones the source and patch are several screens apart. | Add **See fixes** and **Source** jumps with keyboard focus transfer. Keep the report age visible. | Real touch, zoom and screen-reader testing are still needed. |
| Medium | A report can outlive the source it describes. | Keep snapshot age in the header, instructions in run details and the report ID in the command. An applied or undone report remains read-only. | Offline HTML cannot watch files. Regenerate after edits. |

### Why the third choice is different

![Dark report with choice 3 and the exact print statement that will run before the logging call.](order.png)

The **Read first** notice describes a specific change before the diff. The evidence comes from the actual old and new text of a reversed pair. The report does not run the program to invent its output. For more complex changes, it keeps the engine’s warning.

### When the caller and the signature live in different crates

![Stockroom across checkout, stock and worker, including a failed test and an untested edited crate.](stockroom.png)

With the `ci` profile and verification enabled, `stockroom` checks three crates. Owning the result may allocate. Loosening the signature changes the public API of `stock`, where no tests ran. Reordering the operation introduces a failure in `checkout`’s `first_delivery` test. That candidate has a review ID and no apply number. These differences are visible before opening the individual patches.

[See a separate two-crate comparison](../compare.png). In that example verification was off. A compiler result for `app` alone has a smaller scope than the signature change checked against `app` and `store`.

## What was measured

The table gives the vertical position of the lower edge of the first **Copy apply command** button in CSS pixels. Smaller numbers put the action higher on the page. Measurements used the same viewport and initial selection, no scrolling, Chromium on Linux, Rust 1.100.1, and local reports generated by the CLI. The comparison uses the lower edge so a partially visible button cannot count as a complete action.

| Case | Viewport | Previous | Preview | Space below button now |
| --- | --- | ---: | ---: | ---: |
| `greeting --offline` | 1440 × 900 | 936 | 733 | 167 px |
| `stockroom --profile ci --verify-tests --offline` | 1366 × 768 | 1113 | 714 | 54 px |

Reproduce by generating fresh reports from [the practice kit](../../cli/README.md), selecting the first choice and evaluating `document.querySelector('.apply .copy').getBoundingClientRect().bottom` at scroll position zero. A different toolchain, font, caller path or set of warnings may change the result. The measurements do not establish that people choose the right fix faster.

[The browser tests](../../cli/tests/view.cjs) cover eight widths from 320 to 1920, light and dark modes, two files, untrusted text, a 2,500-line fixture, filtered findings, keyboard navigation, patch fidelity, clipboard behavior and history after apply and undo. The report continues to embed its own code and data. Testing used offline browser contexts and an in-memory document route for reloads because the test browser blocks direct local-file navigation.

## Release questions

1. Can a first-time user explain the two edits to `greeting` and the effect of choice 3 without opening documentation? Ask for the prediction before running the program.
2. Can a maintainer distinguish “no tests requested”, “no tests ran in this crate” and a newly failing test? Ask which evidence would justify changing a public signature.
3. Does a developer reviewing many findings have to keep scrolling back to the search field or jump controls? Measure navigation errors and abandoned comparisons.
4. Can a keyboard-only or screen-reader user identify the active patch and the command they are about to copy? Verify on macOS Safari with VoiceOver and on Windows as well as Linux. Do not equate passing layout checks with accessibility.

Prioritize wrong commands, hidden failures and mistaken assumptions about the tested scope over another visual pass.
