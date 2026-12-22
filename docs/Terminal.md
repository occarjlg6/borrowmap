# A first session in BorrowMap

This walkthrough uses the practice projects. Nothing in it touches your own code. From a [clone of this repository](../README.md#install-and-try-it) with the CLI installed and Python 3.10+ available, create them once. On Windows you can use `py -3` in place of `python3`.

```sh
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/greeting
cargo borrowmap
```

## Fix your first error

![One problem on screen. The variable user is gone after line 7, but line 8 needs it. The recommended fix lets log_name borrow the name.](step-choose.png)

Read the screen from top to bottom.

- **What went wrong.** Line 7 gives `user` to `log_name`, which doesn't give it back. Line 8 needs it again.
- **What to do about it.** `log_name` only prints the name, so it can look at it without taking it. The lines with `-` go away and the lines with `+` replace them.
- **What it costs.** Nothing is listed here, because this fix is free. Press `→` to see two others. The second one makes a copy. The third one changes the order of the two messages, and the yellow line says so.

Go back to the first fix with `→` and press `Enter`.

![BorrowMap saved one fix. The code compiles. The screen names the changed file and offers to finish, look for copies or undo.](step-saved.png)

Press `U` if you want to bring the error back and try something else. `Q` ends the session. You can also undo later with `cargo borrowmap undo`.

## See what your tests are for

Two fixes can both compile while only one of them does what you want. The `order` project has a test that knows the difference.

```sh
cd ../order
cargo borrowmap
```

The recommended fix keeps a copy of the old status. To see a test at work, press `→` and take the second fix instead. It closes the ticket first and reads its status afterwards.

![One test fails with this fix. Nothing has been saved yet. The first choice is to choose another fix.](step-test-fails.png)

BorrowMap ran your tests on the private copy, so your file is still as it was. Press `Enter` to choose another fix. If you know that the test is wrong, you can save anyway.

Your tests run before every save. Use `--no-tests` if they contact a real service or take too long, or [leave out single tests](../cli/README.md#decide-which-tests-can-run).

## Clean up code that already works

```sh
cd ../audit
cargo borrowmap
```

This project compiles. BorrowMap says so and goes on to look for copies and write access that the code doesn't need.

![An idea instead of a problem. The function label makes a copy it does not need.](step-idea.png)

`Enter` takes the idea. If a test fails afterwards, BorrowMap leaves out the idea that broke it and saves the rest. Some ideas are for you to do. BorrowMap shows them but doesn't write them, because a test may not notice everything they change.

That was the whole tour. [All keys](../cli/README.md#the-three-steps) · [Limitations](../cli/README.md#limits-and-local-data) · [Plain output](../cli/README.md#terminal-and-help)

---

# The Inspector

**You can stop reading here.** The rest is for large projects, careful reviews and people who want to see all the evidence. Open the Inspector with `cargo borrowmap show` for the last result or with `--inspector` for a new check.

**Start with the highlighted pane.** In **Findings**, use the arrows to choose an issue and `Enter` to inspect it. The **Inspector** opens on annotated source in Check and on a proposed change in Audit. Use `s` for source, `p` for the patch and `c` for context. With several choices, `B` and `D` select the previous and next one.

**Get back to where you were.** `Esc` goes back one step. Tab switches panes. A narrow terminal shows one pane at a time. `q` leaves the main screen. Browsing changes nothing in your source.

**Find a command.** Press `L` for keys or `Ctrl+P` to search for an action. `H` opens the offline manual at the topic for your selection. Press `b` inside the guide for a browser copy. Uppercase keys mean Shift plus the letter. [All keys](../cli/README.md#find-the-next-action)

![In a 94-column terminal, the third choice moves the final print above log_name. Read first explains the changed output order above the diff.](review-effects.png)

Here **Choice 3/4** means you are inspecting the third of four attempts. Only three have an apply number. The fourth shows why the compiler rejected it. The number and order of proposals can vary by compiler and project. Choose by description, and use the [decision guide](../cli/README.md#what-can-i-apply) for the labels.

## Compare the costs

Move to the three-crate project. Its `ci` profile is defined in the practice workspace. `--verify-tests` **tests every fix during the check**, including repeated passes in trial copies. Use it only where the project and any services it can reach are safe to test.

```sh
cd ../stockroom
cargo borrowmap --inspector --profile ci --verify-tests --offline
```

Press `s` and use `n` to follow the highlighted call in `checkout` to the declaration in `stock`. Select **Loosen the signature** with `2` and the arrows. The label comes from the SKU. The signature also ties its lifetime to the catalog, blocking the call that restocks it.

![The finding in checkout is selected. The Inspector shows the public change in stock and the warning about external callers.](workspace-primary.png)

Press `d`. Use Tab to change sides, the arrows to change alternatives and `v` to reveal equal rows. `Enter` selects a choice for review. It cannot apply an edit from this comparison.

![The local copy may allocate. The alternative changes the public lifetime. The comparison also shows which packages were checked and which tests ran.](compare-choices.png)

| Question to answer | Where to look |
| --- | --- |
| Can I keep the API? | The local copy changes `checkout` alone. It may allocate. |
| Can I avoid that copy? | Loosening the signature changes `stock`. Check both workspace consumers. External callers are unknown. |
| Why is the reorder withheld? | Select it, press `e` for the reason and `T` from the main screen for test detail. The order of operations matters. |
| What does “no tests ran in stock” mean? | A library can compile with no cases of its own. Check the test targets and which consumers actually ran before trusting this change. |

In this workspace the public edit is marked **Read first**. The terminal requires the displayed choice number to confirm it. A review ID such as `r1` has no apply operation.

## Work through a larger report

Press `f` and choose **path** with the arrows and Enter. Select a file and press Enter again. The counts beside each path tell you how many findings it matches. Use `f` again to remove a filter or clear all of them.

![The path picker lists two files and the number of matching findings in each.](filter-path.png)

- To type a query, press `F`. Try `error:E0502 eligibility:read-first`. The count changes as you type. Enter accepts a highlighted field, then a value. Tab completes a suggestion. Press Esc to restore the previous selection or Ctrl+U and Enter to clear the query.
- Conditions for an alternative have to match the same choice. `b` starts with packages.
- Use `V` to save a structured view for this workspace. Open `v` on your next run. See [filters and saved views](../cli/README.md#search-filters-and-saved-views).
- For separate errors, mark compatible choices with Space. `m` shows all marks, including hidden ones. `a` previews the full set. `C` clears it. Reread the plan, since combining patches requires another check.
- After editing in your editor, `r` rechecks. On a live single-build review, `W` offers compiler checks on save. Project tests stay off until you request them explicitly with `t`. A check can still run build scripts and procedural macros.
- Where offered, `y` agrees once. Shift+Y remembers a single choice for this workspace. Check, Audit and Watch are separate. Press `R` to review or forget those choices. Changes to the selection can bring the prompt back. Tests, edits, undo and destructive cleanup keep their confirmations.
- During a run, the footer shows the current stage. Completed counts appear when the total is known. Estimates need several consistent trials and apply only to the current stage. Ctrl+C cancels the job.
- In a [feature comparison](../cli/README.md#compare-feature-builds), use `M` for sampled builds and `G` for unconfirmed sites. Comparison reports are read-only.

## Read a review-only suggestion

In Audit, **Replace &mut self with &self** means the method would accept a shared reference. Other code could keep a shared borrow at the same time. Changing the receiver can also change which method a caller invokes.

![Two audit findings. The highlighted change has a manual review ID and a one-line warning above the diff.](review/after-audit.png)

**Manual review** means you can inspect the patch but BorrowMap will leave the file alone. Press `e` for evidence, `y` for copy options or `H` for an explanation. In the shell, use `cargo borrowmap show r1` with the displayed ID. Before editing by hand, check callers and repeat the relevant tests. In feature comparisons, look for failures in other builds at the same location.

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
