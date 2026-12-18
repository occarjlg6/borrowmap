# A first session in BorrowMap 0.5

Run `cargo borrowmap` in the same directory where you would run `cargo check`. Use a project you trust to build. The interactive terminal starts with a check. To read an existing result, use `cargo borrowmap show`. For a project that already compiles, use `cargo borrowmap audit`.

**Three steps are enough.** Choose a finding. Keep pressing `Enter` to read the cause, then the fix, then a preview of the edit. Press `y` to write it. BorrowMap then checks again by itself. `Esc` goes back one step and `u` takes the edit back. The bottom line always names what `Enter` does next, and `e` explains the selected fix in plain words.

**Your tests run for you.** When a fix makes the project build, BorrowMap runs your tests on it in a private copy and shows the result beside the fix. `t` says what ran and turns tests off or on. Use `cargo borrowmap --no-tests` in a project whose tests must not run.

**Start with the highlighted pane.** In **Findings**, the change, name and location move together. Use the arrows to choose an issue and `Enter` to inspect it. The **Inspector** opens on annotated source in Check and on a proposed change in Audit. Use `s` for source, `p` for the patch and `c` for context. With several choices, `B` and `D` select the previous and next one.

**Get back to where you were.** `Esc` goes back one step. Tab switches panes. A narrow terminal shows one pane at a time. `q` leaves the main screen. Browsing changes nothing in your source.

**Find a command.** Press `L` for keys or `Ctrl+P` to search for an action. `H` opens the offline manual at the topic for your selection. Use Tab for contents, `F` to search the guide and Cargo help, `Enter` to open a match, and `n` or `N` for the next or previous match. Press `b` inside the guide for a browser copy. Uppercase keys mean Shift plus the letter.

**Check or Audit.** Press `x` to switch. After a clean check, **Audit working code** looks for changes worth considering. Press `t` to see test results, including tests that failed or a run that executed zero cases.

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
2. Press `2` to focus the choice selector. Use the arrows to try **Use the value before moving it**. The patch shows exactly which two operations would switch places, and `e` says so in plain words.
3. Compare **Can apply**, **Read first**, **By hand** and **Cannot apply** using the [decision guide](../cli/README.md#what-can-i-apply). Plain output calls the last two **Review only** and **Not offered**. Even a numbered, compiler-checked fix can be wrong for the program.

![In a 94-column terminal, the third fix moves the final print above log_name. Read first and a one-line note about the changed output order sit above the diff.](review-effects.png)

Here **Fix 3 of 4** means you are inspecting the third of four attempts. Only three have an apply number. The fourth shows why the compiler rejected it. The number and order of proposals can vary by compiler and project. Choose by description.

### Make one deliberate edit

Select **Let log_name borrow name as &str**. Press `p` and step through the patch with `n`. Long lines wrap by default. Use the left and right arrows to scroll sideways and `w` to restore wrapping. Lowercase `l` switches to a side-by-side view when space permits. The function will read a string slice and the caller will pass `&user`. Press `Enter` or `a`. Verify the files and both edits, then confirm with `y`. To leave your files alone, press `Esc` at the preview.

BorrowMap checks again by itself. With the borrow applied, the original error is gone and a short result screen takes its place.

![After the fix the screen reads No borrow or ownership errors. A list offers Audit working code first, then Check again, Watch for changes, Undo the last fix and Details.](clean-check.png)

Press `q` and try the program.

```sh
cargo run --offline
```

```text
logging: Ada
done: Ada
```

To reverse the edit, press `u` on that screen, or reopen later with `cargo borrowmap show` and press `u`. Check the reverse diff before confirming. You can also use `cargo borrowmap undo --dry-run` and then `cargo borrowmap undo`. There is one [recovery record](../cli/README.md#undo-an-apply) for the workspace. Save your work in version control before experimenting with further edits.

## Compare the costs

Quit the first session. From `greeting` move to the three-crate project. Its `ci` profile is defined in the practice workspace. The review **runs project tests** here, including repeated passes in trial copies, as it does by default. Use it only where the project and any services it can reach are safe to test, or add `--no-tests`.

```sh
cd ../stockroom
cargo borrowmap --profile ci --offline
```

Press `s` and use `n` to follow the highlighted call in `checkout` to the declaration in `stock`. Select **Loosen the signature** with `2` and the arrows. The label comes from the SKU. The signature also ties its lifetime to the catalog, blocking the call that restocks it.

![The finding in checkout is selected. The Inspector shows the public change in stock and the warning about external callers.](workspace-primary.png)

Press `d`. Use Tab to change sides, the arrows to change alternatives and `v` to reveal equal rows. `Enter` selects a choice for review. It cannot apply an edit from this comparison.

![The local copy may allocate. The alternative changes the public lifetime. The comparison also shows which packages were checked and which tests ran.](compare-choices.png)

| Question to answer | Where to look |
| --- | --- |
| Can I keep the API? | The local copy changes `checkout` alone. It may allocate. |
| Can I avoid that copy? | Loosening the signature changes `stock`. Check both workspace consumers. External callers are unknown. |
| Why is the reorder withheld? | Select it, press `e` for the reason and `t` for the test that fails. The order of operations matters. |
| What does “no tests ran in stock” mean? | A library can compile with no cases of its own. Check the test targets and which consumers actually ran before trusting this change. |

In this workspace the public edit is marked **Read first**. The terminal requires the displayed choice number to confirm it. A review ID such as `r1` has no apply operation.

## Work through a larger report

Press `f` and choose **path** with the arrows and Enter. Select a file and press Enter again. The counts beside each path tell you how many findings it matches. Use `f` again to remove a filter or clear all of them.

![The path picker lists two files and the number of matching findings in each.](filter-path.png)

- To type a query, press `F`. Try `error:E0502 eligibility:read-first`. The count changes as you type. Enter accepts a highlighted field, then a value. Tab completes a suggestion. Press Esc to restore the previous selection or Ctrl+U and Enter to clear the query.
- Conditions for an alternative have to match the same choice. `b` starts with packages.
- Use `V` to save a structured view for this workspace. Open `v` on your next run. See [filters and saved views](../cli/README.md#search-filters-and-saved-views).
- For separate errors, mark compatible choices with Space. `m` shows all marks, including hidden ones. `a` previews the full set. `C` clears it. Reread the plan, since combining patches requires another check.
- After editing in your editor, `r` rechecks. On a live single-build review, `W` offers compiler checks on save. A check started by a save never runs project tests. A check can still run build scripts and procedural macros.
- Where offered, `y` agrees once. Shift+Y remembers a single choice for this workspace. Check, Audit and Watch are separate. Press `R` to review or forget those choices. Changes to the selection can bring the prompt back. Edits, undo and destructive cleanup keep their confirmations.
- During a run, the footer shows the current stage. Completed counts appear when the total is known. Estimates need several consistent trials and apply only to the current stage. Ctrl+C cancels the job.
- In a [feature comparison](../cli/README.md#compare-feature-builds), use `M` for sampled builds and `G` for unconfirmed sites. Comparison reports are read-only.

## Read a review-only suggestion

In Audit, **Replace &mut self with &self** means the method would accept a shared reference. Other code could keep a shared borrow at the same time. Changing the receiver can also change which method a caller invokes.

![Two audit findings. The highlighted change reads By hand, with a review ID and a one-line warning above the diff.](audit-by-hand.png)

**By hand** means you can inspect the patch but BorrowMap will leave the file alone. Press `e` for the reason and what to do, `y` for copy options or `H` for the guide. In the shell, use `cargo borrowmap show r1` with the displayed ID. Before editing by hand, check callers and repeat the relevant tests. In feature comparisons, look for failures in other builds at the same location.

![Contextual guide showing the reason for manual review and the preview command.](guide-review.png)

## Reclaim disk space

Press `K` to check how much of this workspace’s private build cache you can remove. `c` previews the cost. Confirm with `y` or cancel with `Esc`. This keeps reports, source, ordinary Cargo builds and undo. If the cache changed during preview, inspect it again.

The default keeps up to **256 MiB after each run**. Builds and tests may temporarily need more. Use `cargo borrowmap --low-storage` to keep no scratch or choose a [custom budget](../cli/README.md#manage-disk-use). These actions are also in `Ctrl+P` under **Inspect storage** and **Open full guide**.

![Storage for a sample project. The cache is reclaimable while reports and undo stay available.](cache-preview.png)

To remove BorrowMap's verified reports and working files from the checkout, inspect the preview first.

```sh
cargo borrowmap clean --all --dry-run
cargo borrowmap clean --all
```

If you still have an undo record, cleanup stops. Decide whether to [reverse the change or give up recovery](../cli/README.md#manage-disk-use). Unknown or modified files stay in place. This command leaves your ordinary Cargo builds alone.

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

The full report can contain private code and paths. HTML is a snapshot. Apply and undo use the local CLI. Use `1` or `2` to focus Findings or Inspector, `3` or `4` to see source or patch, and `z` to maximize or restore. In a limited terminal or screen reader, try `--plain`.
