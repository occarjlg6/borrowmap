# A first session in BorrowMap 0.5

Run `cargo borrowmap` where you normally run `cargo check`. Use a project you trust. Cargo can run build scripts and procedural macros. To read a saved result without invoking a build, use `cargo borrowmap show`.

- **A borrow failed.** Follow the highlighted lines. Use `←` and `→` to switch between findings.
- **The build passed.** Click **Review working code** or press `Enter` to look for unnecessary copies and signatures that could accept a shared reference. To check a different build first, click **Check with …** or **Choose features…**.

In either case, use `↑` and `↓` to choose a change, `Enter` to read its diff and `Esc` to go back. Browsing leaves your source alone. Press `q` on the main screen to quit.

For more detail, press `Tab` to open the Inspector. Use `I` (Shift+I) to return to guided review. Press `Ctrl+P` to find an action, `L` for keys or `H` for the offline guide.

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

1. Find `log_name(user)`. That call gives away the string on line 7. The print on line 8 needs it again.
2. Select the change that moves the print earlier. Press `Enter` and read the diff. This would print `done` first. Press `Esc` to return.
3. Choose the change that makes `log_name` borrow the string. Press `Enter` again. The helper will read a string slice and the caller will pass `&user`. No copy is needed.

### Make one deliberate edit

Press `a` to preview applying the change. Verify the filename and both edits. Press `y` to confirm an ordinary edit or `Esc` to cancel. Riskier edits, batches and replacing an undo record require the [exact numbers shown](../cli/README.md#apply-undo-and-refresh).

Press `r` to recheck. If you applied the borrow, the original error is gone. You can press `u` to preview undo even after rechecking.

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

The label comes from the SKU, but its signature also ties its lifetime to the catalog. That blocks the call that restocks it. Three fixes compile. Select the one that changes the order of operations. `first_delivery` fails after that edit. Since the original checkout crate did not compile, its tests have no passing baseline.

![Guided review lists the copy, the public signature change and the failed reorder with their test outcomes.](guided-check.png)

Compare the two alternatives with passing consumer tests. Select the signature change and press `Tab` to open the advanced review. Press `s` and use `n` to follow the highlighted call in `checkout` to the declaration in `stock`. Press `p` to inspect the proposed library patch.

![The finding in checkout is selected. The Inspector shows the public change in stock and the warning about external callers.](workspace-primary.png)

Press `d`. Use Tab to change sides, the arrows to change alternatives and `v` to reveal equal rows. `Enter` selects a choice for review. It cannot apply an edit from this comparison.

![The local copy may allocate. The alternative changes the public lifetime. The comparison also shows which packages were checked and which tests ran.](compare-choices.png)

| Question to answer | Where to look |
| --- | --- |
| Can I keep the API? | The local copy changes `checkout` alone. It may allocate. |
| Can I avoid that copy? | Loosening the signature changes `stock`. Check both workspace consumers. External callers are unknown. |
| Why is the reorder withheld? | Select it, press `e` for the reason and `T` from the main screen for test detail. The order of operations matters. |
| What does “no tests ran in stock” mean? | A library can compile with no cases of its own. Check the test targets and which consumers actually ran before trusting this change. |

In this workspace the public edit shows **Review risk** in the diff and **Read first** in the Inspector. The terminal requires the displayed choice number to confirm it. A review ID such as `r1` has no apply operation.

## Check another feature

Quit the previous session. From `stockroom`, run `cd ../backends` and then `cargo borrowmap --offline`. The library implements `route` differently when the `remote` feature is on.

1. Highlight **Check with remote** using `↓`. Press `i` to inspect the command and `Esc` to return.
2. Click **Check with remote** or press `Enter`. The next check runs in the same terminal with `--offline` still in effect. Watch the footer for progress and use `Ctrl+C` to cancel.
3. Click **Choose features…** or press `A`. Toggle `remote` off and press `Enter` to check the original selection. Press `q` to quit and run `cd ../stockroom` to resume the walkthrough.

![A clean build with Check with remote highlighted between Review working code and Choose features.](choose-build.png)

To keep native terminal text selection, set [`BORROWMAP_MOUSE=0`](../cli/README.md#terminal-and-help) before starting.

## Review working code

From the practice workspace `stockroom`, try a library that already compiles.

```sh
cd ../audit
cargo borrowmap --offline
```

Press `Enter` on **Review working code**. Read the Audit prompt and confirm with `y`. You can also start here directly with `cargo borrowmap audit --offline`.

![Audit lists two improvements. The selected change removes a clone from label. A shared reference for width needs manual review.](guided-audit.png)

Select the change in `label` and press `Enter`. The function already owns the string, so it can return `name` directly. Press `Esc`, then choose the signature change in `width`. That suggestion needs manual review. Press `e` to see why.

To compare test results, close the evidence with `Esc` and press `t`. Review the scope and confirm with `y` only if it is safe to run the tests. Tests can change data and contact services. Here the only test exercises `label`. It tells you nothing about callers of `width`. Use `x` to switch back to Check.

## Work through a larger report

Use `Tab` to open the advanced review. Within that view, Tab switches between **Findings** and **Inspector**. Below 78 columns one pane appears at a time. With several alternatives, `B` and `D` pick the previous and next one. Press `I` to return to guided review.

![The advanced Inspector shows that the third attempt in greeting changes the output order.](review-effects.png)

The Inspector includes rejected attempts. **Choice 3/4** means the third attempt out of four. Only three of these have an apply number. The order can vary by compiler and project. See the [decision guide](../cli/README.md#what-can-i-apply).

Use `c` for context, `o` for the compiler message and `Esc` to close it. Long lines wrap by default. In the source or patch, use the left and right arrows to scroll sideways and `w` to restore wrapping. Lowercase `l` switches to a side-by-side diff when space permits.

Press `f` and choose **path** with the arrows and Enter. Select a file and press Enter again. The counts beside each path tell you how many findings it matches. Use `f` again to remove a filter or clear all of them.

![The path picker lists two files and the number of matching findings in each.](filter-path.png)

- To type a query, press `F`. Try `error:E0502 eligibility:read-first`. The count changes as you type. Enter accepts a highlighted field, then a value. Tab completes a suggestion. Press Esc to restore the previous selection or Ctrl+U and Enter to clear the query.
- Conditions for an alternative have to match the same choice. `b` starts with packages.
- Use `V` to save a structured view for this workspace. Open `v` on your next run. See [filters and saved views](../cli/README.md#search-filters-and-saved-views).
- For separate errors, mark compatible choices with Space. `m` shows all marks, including hidden ones. `a` previews the full set. `C` clears it. Combining patches requires another check. Apply or clear marks before switching back to guided review.
- After editing in your editor, `r` rechecks. On a live single-build review, `W` offers compiler checks on save. To include tests in a single run, press `t`. Filters only affect which results you see. Confirm the full Cargo selection before running tests. A check can still run build scripts and procedural macros.
- Where offered, `y` agrees once. Shift+Y remembers a single choice for this workspace. Check, Audit and Watch are separate. Press `R` to review or forget those choices. Changes to the selection can bring the prompt back. Tests, edits, undo and destructive cleanup keep their confirmations.
- During a run, the footer shows the current stage. Completed counts appear when the total is known. Estimates need several consistent trials and apply only to the current stage. Ctrl+C cancels the job.
- A [feature comparison](../cli/README.md#compare-feature-builds) opens in the advanced view. Use `M` for sampled builds and `G` for unconfirmed sites. Comparison reports are read-only.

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
