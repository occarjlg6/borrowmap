# A first session in BorrowMap 0.5

Run `cargo borrowmap` in the same directory where you would run `cargo check`. Use a project you trust to build. The interactive terminal starts with a check. To read an existing result, use `cargo borrowmap show`. For a project that already compiles, use `cargo borrowmap audit`.

**You can explore without writing your source.** The highlighted border tells you which pane receives the keys. Start with the arrows. `Enter` opens detail, `Esc` backs out one step, `?` shows keys and `q` leaves the main screen. `Ctrl+P` lets you search for an action by name. You can leave without applying a fix.

**Read the guide in place.** Press `H` for the topic that matches your selection. On a review-only fix, start with why you can inspect a patch but cannot apply it. Use `Tab` for contents, `/` to search the manual and Cargo help, `Enter` to open a match, and `n` or `N` for the next or previous match. Press `b` inside the guide to request an offline browser copy. `Esc` backs out one level at a time, keeping your selection and marks.

**The top row names both modes.** `● Check` is the mode you start in. `○ Audit` reviews code that already compiles, and `x` switches. After a clean check the first choice is **Audit working code**. If tests failed or none ran when you requested them, open **Test results** with `T` to see what happened. Press `Enter` to take it, or use the arrows to pick another.

[Install or upgrade](../cli/README.md#install) · [All keys](../cli/README.md#find-the-next-action) · [Use plain output](../cli/README.md#terminal-and-help) · [Read the limitations](../cli/README.md#limits-and-local-data)

## Try it without touching a real project

From a [clone of this repository](../README.md#try-the-private-preview) with the CLI installed and Python 3.10+ available, create the practice projects once. Choose a new directory. On Windows you can use `py -3` in place of `python3`.

```sh
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/greeting
cargo borrowmap --offline
```

The exercise deliberately fails to compile. The program must print `logging: Ada` before `done: Ada`. Can you repair the move without allocating another string or reversing that order?

### Trace a move

1. Press `s` for source. Find `log_name(user)`. That call gives away the string on line 7. The print on line 8 needs it again. Press `c` to see context, `o` for the compiler message and `Esc` to close it.
2. Press `2` to focus Fixes and highlight the third choice with the arrows. The patch explains exactly which two operations would switch places.
3. Compare **Can apply**, **Read first**, **Review only** and **Not offered** using the [decision guide](../cli/README.md#what-can-i-apply). Even a numbered, compiler-checked fix can be wrong for the program.

![In an 84-column terminal, the third choice moves the final print above log_name. Read first explains the changed output order above the diff.](review-effects.png)

The fourth attempt is visible so you can tell what was tried. Only the three numbered choices can enter the apply preview in this run. The number and order of proposals can vary by compiler and project. Choose by description.

### Make one deliberate edit

Select **Let log_name borrow name as &str**. Press `p` and step through the patch with `]`. The function will read a string slice and the caller will pass `&user`. Press `a`. Verify the files and both edits, then confirm with `y`. To leave your files alone, press `Esc` at the preview.

Press `r` to recheck. If you applied the borrow, the original error is gone and a short result screen takes its place.

![After the fix the screen reads No borrow or ownership errors. A list offers Audit working code first, then Check again, Watch for changes, Undo the last fix and Details.](clean-check.png)

Press `q` and try the program.

```sh
cargo run --offline
```

```text
logging: Ada
done: Ada
```

To reverse the edit, reopen with `cargo borrowmap show` and press `u`. Check the reverse diff before confirming. You can also use `cargo borrowmap undo --dry-run` and then `cargo borrowmap undo`. There is one [recovery record](../cli/README.md#undo-an-apply) for the workspace. Save your work in version control before experimenting with further edits.

## Compare the costs

Quit the first session. From `greeting` move to the three-crate project. Its `ci` profile is defined in the practice workspace. This command **runs project tests**, including repeated passes in trial copies. Use it only where the project and any services it can reach are safe to test.

```sh
cd ../stockroom
cargo borrowmap --profile ci --verify-tests --offline
```

Select **Loosen the signature**. Follow the highlighted line in `checkout` to the declaration in `stock`. The label comes from the SKU. The signature also ties its lifetime to the catalog, blocking the call that restocks it.

![Four panes show the finding, two numbered edits, a withheld reorder, the call and declaration, and the public signature change.](workspace-primary.png)

Press `d`. Use Tab to change sides, the arrows to change alternatives and `=` to reveal equal rows. `Enter` selects a choice for review. It cannot apply an edit from this comparison.

![The local copy may allocate. The alternative changes the public lifetime. The comparison also shows which packages were checked and which tests ran.](compare-choices.png)

| Question to answer | Where to look |
| --- | --- |
| Can I keep the API? | The local copy changes `checkout` alone. It may allocate. |
| Can I avoid that copy? | Loosening the signature changes `stock`. Check both workspace consumers. External callers are unknown. |
| Why is the reorder withheld? | Select it, press `e` for the reason and `T` from the main screen for test detail. The order of operations matters. |
| What does “no tests ran in stock” mean? | A library can compile with no cases of its own. Check the test targets and which consumers actually ran before trusting this change. |

In this workspace the public edit is marked **Read first**. The terminal requires the displayed choice number to confirm it. A review ID such as `r1` has no apply operation.

## Work through a larger report

- Press `b` to narrow by package or `f` to pick a filter. Try `/` then `error:E0502 eligibility:read-first` and Enter. Different fields must match the same choice. Use `Esc` to clear an active query from the main screen.
- Use `V` to save a structured view for this workspace. Open `v` on your next run. See [filters and saved views](../cli/README.md#search-filters-and-saved-views).
- For separate errors, mark compatible choices with Space. `m` shows all marks, including hidden ones. `a` previews the full set. `C` clears it. Reread the plan, since combining patches requires another check.
- After editing in your editor, `r` rechecks. On a live single-build review, `W` offers compiler checks on save. Project tests stay off until you request them explicitly with `t`. A check can still run build scripts and procedural macros.
- In a [feature comparison](../cli/README.md#compare-feature-builds), use `M` for sampled builds and `G` for unconfirmed sites. Comparison reports are read-only.

## Read a review-only suggestion

A signature can pass the checks and still be unsuitable for callers outside the selection. Highlight a **Review only** row and press `H` to see why. Press `Esc`, then `p` for the actual patch. In the shell, use `cargo borrowmap show r1` with the ID from the row.

![Contextual guide showing the reason for manual review and the preview command.](guide-review.png)

## Reclaim disk space

Press `K` to check how much of this workspace’s private build cache you can remove. `c` previews the cost. Confirm with `y` or cancel with `Esc`. This keeps reports, source, ordinary Cargo builds and undo. If the cache changed during preview, inspect it again.

The default keeps up to **256 MiB after each run**. Builds and tests may temporarily need more. Use `cargo borrowmap --low-storage` to keep no scratch or choose a [custom budget](../cli/README.md#manage-disk-use). These actions are also in `Ctrl+P` under **Inspect storage** and **Open full guide**.

![Storage for a sample project. The cache is reclaimable while reports and undo stay available.](cache-preview.png)

## Leave, share or automate

`q` returns to the shell. After a live analysis, the printed command includes the report ID. A later run can replace it. An ID protects you from silently reviewing a different result.

| Need | Use |
| --- | --- |
| Plain output every time | Set `BORROWMAP_UI=plain`, or pass `--plain` for one run. |
| Read a saved result as text | `cargo borrowmap show --plain` |
| Open a local HTML export | `cargo borrowmap report` on an interactive desktop, or `report --open` for an explicit request |
| Keep the browser closed | `cargo borrowmap report --html` |
| Avoid sharing code in an export | `cargo borrowmap report --html --redacted`, then inspect the file before sharing |
| Integrate with a script | [`cargo borrowmap --json` and exit codes](../cli/README.md#use-the-json-report) |

The full report can contain private code and paths. HTML is a snapshot. Apply and undo use the local CLI. At 80 × 24 source and patch share space. Use `1`–`4` to pick a pane and `z` to maximize or restore it. In a limited terminal or screen reader, try `--plain`.
