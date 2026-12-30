# BorrowMap

**Rust says that you can't use a value any more. BorrowMap shows you why and fixes it with you.**

**0.5 preview.** Go to a Cargo project that you trust, save your files and run

```sh
cargo borrowmap
```

1. **Check.** Your own Rust compiler finds what is wrong. BorrowMap tries fixes on a private copy of the project.
2. **Choose.** You see one problem at a time, with a short explanation and the best fix. Press `Enter` to take it, `→` for another one or `S` to skip the problem.
3. **Save.** Your choices are checked together and your tests run. Then your files change. Press `U` to take it back.

Nothing in your files changes before step 3. If nothing is broken, BorrowMap looks for copies and write access that your code doesn't need. That is all you have to know. Try it in the [five-minute exercise](#repair-a-moved-string).

| I want to… | Command |
| --- | --- |
| Check my code and fix it | `cargo borrowmap` |
| Take back the last save | `cargo borrowmap undo` |
| Save without running my tests | `cargo borrowmap --no-tests` |
| Stop after the check, without cleanups | `cargo borrowmap check` |
| See every command and option | `cargo borrowmap help all` |

| I want to… | Start here |
| --- | --- |
| Get a first result | [Install](#install) · [Repair a moved string](#repair-a-moved-string) · [The three steps](#the-three-steps) · [Undo](#undo-an-apply) |
| Understand a specific diagnostic | [Find an error code](#find-an-error-code) · [Moves and temporaries](#moves-and-temporaries) · [Mutable borrows and collections](#mutable-borrows-and-collections) · [Lifetimes](#lifetimes) · [Closures](#closures-and-callbacks) · [Threads and async](#threads-and-async) |
| Fix a real project | [Test behavior](#test-the-behavior) · [Test scope](#decide-which-tests-can-run) · [Combine fixes](#combine-independent-fixes) · [Three-crate workspace](#follow-a-borrow-across-crates) · [Short commands](#save-a-workspace-selection) |
| Clean up working code or use other tools | [Audit](#audit-a-clean-build) · [Cargo options](#match-your-cargo-check) · [All commands](#all-commands) · [JSON and exit codes](#use-the-json-report) |
| See every detail | [The Inspector](#the-inspector) · [Read the report](#read-the-report) |
| Decide when to take over | [Two counterexamples](#when-to-fix-it-yourself) · [Limits](#limits-and-local-data) · [Troubleshooting](#troubleshooting) |

## Install

Build with stable Rust **1.89 or newer** and Cargo. The project you inspect uses its own selected toolchain, which can be older. The practice projects are checked with Rust 1.75 and newer. Git is useful for reviewing edits and required for `audit --diff`.

Run this once. If you already have a checkout, pull the latest `main` there and start at the install command.

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
```

```sh
cargo install --locked --path cli
cargo borrowmap --version
```

From an unpacked crate with BorrowMap’s `Cargo.toml` in the current directory, use `cargo install --locked --path .`. By default, Cargo installs the executable `cargo-borrowmap` in your user account’s `.cargo/bin`. Keep that directory on `PATH`. You can then run `cargo borrowmap` in any project without adding a dependency. Check the installation with `cargo help borrowmap`. To remove the executable, use `cargo uninstall cargo-borrowmap`.

**Trust the checkout before running it.** Cargo can execute build scripts and procedural macros. Your tests run before a save, and `--verify-tests` can repeat them many times. A private copy isolates proposed source edits. It does not sandbox project code. Reports can include private source.

**If Cargo stops with** `lock file version 4 was found`, `edition2024 is required` or a list of packages that need a newer rustc, your Rust is too old to build BorrowMap. Run `rustup update stable` and install again. The Rust packages of a Linux distribution are often older, so use [rustup](https://rustup.rs/) there.

On **macOS**, install the Xcode command line tools with `xcode-select --install` if a linker is missing. On **Windows**, run `rustc -vV` to see the host. A GNU source build may need MinGW-w64 binutils including `dlltool.exe` on `PATH`. The MSVC toolchain uses the Visual Studio C++ build tools and Windows SDK. Installing a prebuilt CLI skips compiling BorrowMap. Your own project still needs its regular build tools.

**Upgrading from 0.4.** Review any pending undo first. The new executable requires a fresh analysis before reading or applying an older report. The one-step recovery record is independent. Plain terminal output is available with `--plain`, and the two-pane screen of earlier previews with `--inspector`. Use `--html` or `--open` if another workflow needs a fresh `index.html`.

## Shell completion

The shell handles Tab before the command runs. After installing BorrowMap, enable completion in your **current** terminal with the line for your shell. Run it after any other Cargo completion setup.

```sh
# Zsh (the default on recent macOS releases)
source <(cargo borrowmap completions zsh)
```

```sh
# Bash, including Git Bash
source <(cargo borrowmap completions bash)
```

Type the text in the first column and press Tab. You can try these outside a Rust project. Leave the suggested command on the prompt until you intend to run it.

| Typed | Completed |
| --- | --- |
| `cargo borrowmap un` | `cargo borrowmap undo` |
| `cargo borrowmap apply --dr` | `cargo borrowmap apply --dry-run` |
| `cargo borrowmap --veri` | `cargo borrowmap --verify-tests` |
| `cargo borrowmap --verify-tests --test-scope af` | `cargo borrowmap --verify-tests --test-scope affected` |
| `cargo borrowmap help pro` | `cargo borrowmap help profiles` |

For future terminals, put the matching `source` line at the end of `~/.zshrc` or `~/.bashrc`. To avoid starting Cargo at shell startup, save the script once instead. For Zsh, run `cargo borrowmap completions zsh > ~/.borrowmap.zsh` and add `source ~/.borrowmap.zsh` to `~/.zshrc`. Regenerate the saved file after upgrading. Remove the startup line and start a fresh terminal to disable it.

Completion also works for `cargo-borrowmap` directly. Suggestions cover commands, common flags and fixed values. Tab never analyzes the workspace, runs tests or suggests a particular fix number. Package names, profiles and report IDs still come from your project and report. After `--` the suggestions are common Cargo options. In particular, `-- --tests` compiles test targets, while `--verify-tests` executes tests.

## Repair a moved string

**Have the practice kit?** Enter its `greeting` directory and skip the creation step. Otherwise, start outside any existing workspace. This exercise needs no dependencies.

```sh
cargo new --edition 2021 --vcs none greeting
cd greeting
```

Use this program in `src/main.rs`. The kit already has it. The goal is to print **logging first, done second**, without copying the name.

**`greeting/src/main.rs`**

```rust,compile_fail,E0382
fn log_name(name: String) {
    println!("logging: {name}");
}

fn main() {
    let user = String::from("Ada");
    log_name(user);
    println!("done: {user}");
}
```

Run each command separately. Both find the same problem.

```sh
cargo check --offline
cargo borrowmap --offline
```

BorrowMap shows it as one card. `log_name(user)` takes the name on line 7 and does not give it back, but line 8 needs it again.

1. The recommended fix lets `log_name` look at the name instead of taking it. The lines with `-` go away and the lines with `+` replace them.
2. Press `→` to see the second fix. It gives away a copy and keeps the original. That works too, but it makes a copy that nobody needs.
3. Press `→` again. The third fix uses the value first and gives it away afterwards. It compiles, but `done` would come **before** `logging`. The yellow line below the change tells you that the order is different. That is not the goal of this exercise.
4. Press `→` once more to get back to the first fix, then `Enter`. BorrowMap saves it and tells you which file changed.

Press `Q` and run `cargo run --quiet --offline`. You should see

```text
logging: Ada
done: Ada
```

**You have repaired your first borrow error.** The rest of this section does the same with separate commands. For that, first bring the error back with `cargo borrowmap undo`.

### The same in plain text

`cargo borrowmap --plain --offline` prints everything and changes nothing. Pipes and CI get this version by themselves. Here is an excerpt from 0.5.0 with rustc 1.100.1.

```text
Checking greeting · default features

error[E0382] borrow of moved value: `user`
  log_name takes ownership of user on line 7. Line 8 tries to use it again.
  --> src/main.rs:8:22
   6 │ let user = String::from("Ada");   `user` has type `String` · no Copy
   7 │ log_name(user);   value moved here
   8 › println!("done: {user}");   value borrowed here after move
   1 │ fn log_name(name: String) {   in this function

    1  Let log_name borrow name as &str · Can apply
       signature change · rustc ok
    2  Clone the moved value · Can apply
       clone · may allocate · rustc ok
    3  Use the value before moving it · Read first
       order of effects changes · rustc ok
       ↳ Runs println!("done: {user}") before log_name(user)
```

The arrow marks the failing line. The choices below it have separate **fix numbers**. All three numbered choices passed the compiler check. Only two preserve the required output order. An additional attempt may appear with a dash and **Not offered**. It has no apply number.

| Fix | What changes | How to decide |
| --- | --- | --- |
| 1 · Let `log_name` borrow | Change both the private helper and its caller. | The helper only reads text. This keeps the original order and avoids a second string. |
| 2 · Clone | Give the helper a copy. | A separate owned value costs a copy here. Useful if the helper really must keep it. |
| 3 · Use the value earlier | Move the last print before the call. | This compiles and prints the lines backwards. Reject it for this task. |

Inspect the alternatives. `show` reads the saved result without re-running Cargo. `diff` is an alias.

```sh
cargo borrowmap show 1 2
cargo borrowmap diff 3
```

The two important changes in the first diff are

```diff
-fn log_name(name: String) {
+fn log_name(name: &str) {
     println!("logging: {name}");
 }
@@
-    log_name(user);
+    log_name(&user);
```

Check the **number in your own report**. Numbers can change with the code, toolchain and flags. If `1` is the two-part edit above, preview and apply it in this practice project.

```sh
cargo borrowmap apply --dry-run 1
cargo borrowmap apply 1
cargo check --offline
cargo run --quiet --offline
```

You should see

```text
logging: Ada
done: Ada
```

On your code, save all buffers before applying. Inspect `git diff`, run `cargo fmt --check` and rerun your original project checks. If a number came from another terminal or an earlier analysis, use the full command with `--report`.

### Undo an apply

After a save, press `U` on the last screen or run `cargo borrowmap undo` later. Your files go back to what they were before that save.

Try this in `greeting` after the repair. You can inspect the applied diff even though that report can no longer write files.

```sh
cargo borrowmap show 1
cargo borrowmap undo --dry-run
cargo borrowmap undo
cargo borrowmap
```

The last command should find the original `E0382` again. **Undo has one step.** A new analysis keeps the recovery record. Another successful apply replaces it. Use `cargo borrowmap undo --report ID` to specify the analysis that made the edit. Use `cargo borrowmap undo --forget` to discard the record and leave your code as it is.

Undo can preserve an unrelated edit, such as a comment appended to the file. It requires an unambiguous exact match for each changed region. It refuses overlapping or ambiguous edits across the entire selection. When a region conflicts, the error shows its saved reverse edit for manual review. Inspect `target/borrowmap/last-apply.patch` for the forward diff and use your editor or version control. Removing the whole `target/borrowmap` directory, including via `cargo clean` with the normal target directory, removes the local recovery files.

## The three steps

One thing is on screen at a time. The first button is what BorrowMap recommends, and `Enter` presses it. You can also click.

| Key | What it does |
| --- | --- |
| `Enter` | Do what the screen recommends |
| `→` or `←` | See another fix for this problem |
| `S` | Skip this problem |
| `Esc` | Go back, or stop what is running |
| `U` | Undo, after a save |
| `Q` | Quit |
| `↑` or `↓` | Move in a list, or scroll a long page |
| `?` | More |

### Check

BorrowMap runs `cargo check` with your compiler and your options. Then it tries fixes on a private copy in `target/borrowmap`. If your code compiles, it goes on to look for small cleanups, such as a copy that nobody needs. Press `Enter` to stop looking and see what it found so far. `cargo borrowmap check` ends after the check. `cargo borrowmap audit` goes straight to the cleanups.

### Choose

A card shows what happened to the value, on which lines, and one fix. Problems that have a fix come first. Every fix on a card has compiled on the copy. Below the change you can read what it costs, if it costs something. It may make a copy each time it runs, or change the order in which things happen.

If BorrowMap has no fix, the card tells you what to change yourself. Some cleanups are also for you to do. BorrowMap shows the change but doesn't write it, because [a test may not notice what else it changes](#why-is-this-review-only).

### Save

After the last card, BorrowMap compiles all your choices together and runs your tests on the copy. Your files change only when that is done.

| What happens | What BorrowMap does |
| --- | --- |
| The tests pass | It saves, and tells you how many tests passed. |
| A test fails after you fixed an error | It asks you. Choose another fix, save it anyway or quit. |
| A test fails after you chose cleanups | It finds the cleanup that breaks the test, leaves it out and saves the rest. |
| Your files changed in the meantime | It checks the new version and shows you the card again. |
| The project has no tests | It saves, and says so. |
| The tests take too long | Press `T` to save without them, or `Esc` to stop. |

Tests can do whatever they were written to do. If yours use a real service, start with `--no-tests` or [leave those tests out for good](#decide-which-tests-can-run).

### More

Press `?` for the extras. You can read the compiler's own words, copy a change to the clipboard, turn the tests on or off, or open [the Inspector](#the-inspector).

| I want to… | Do this |
| --- | --- |
| Print text instead | Use `cargo borrowmap --plain`, or set `BORROWMAP_UI=plain` for every project |
| Always start in the Inspector | Set `BORROWMAP_UI=inspector` |
| Select text with the mouse | Hold Shift (Option on a Mac), or set `BORROWMAP_MOUSE=0` to turn clicks off |
| Turn colors off | Set `NO_COLOR=1` |

## The Inspector

**You don't need the Inspector to fix your code.** It shows everything that BorrowMap knows, for large projects and careful reviews. There are filters, comparisons, all attempts, test results and builds with other features. Open it with `cargo borrowmap show` for the last result, with `cargo borrowmap --inspector` for a new check, or with `?` and then `I` during the three steps.

Press `L` or `?` for keys or **`H` (Shift+H)** for the full offline guide. The guide opens at a topic for your selection. `Ctrl+P` also offers **Open full guide**. Use `Tab` for contents, `F` or `/` to search across the crate guide and Cargo help, and `Enter` to open a result. Press `n` or `N` for the next or previous match. Scroll with the arrows or Page Up and Page Down. Use `←` and `→` to change topic. `Esc` backs out one level. In a text field, `H` is ordinary text.

Press `b` while reading to open the same manual in your browser. This writes one HTML file for this version to the BorrowMap user state directory. It contains no workspace data, scripts or external resources. Reading inside the terminal requires no file export, browser, network or Cargo command.

**Findings** lists one item per issue. The description and location move together. `1 of 2` means the first of two findings. Press Enter to inspect it. With a single finding you start in the **Inspector**. Use Tab to switch focus and Esc to go back. The `▸` marks the focused pane. Below 78 columns you see one pane at a time. The minimum size is 44 × 11.

**Check** opens at the cause. **Audit** opens at the proposed change. Press `s` for source, `p` for the patch, `c` for context and `e` for evidence. With several choices, `2` focuses the selector. Use the arrows to compare proposals in place and Enter to scroll the patch. The count includes rejected attempts. Only a numbered patch can be applied. If there is no change to try, read the guidance and press `o` for the diagnostic.

**During work**, the bottom line shows the current stage. A moving indicator means the total is unknown. A bar counts completed patches, test passes or builds. A time estimate appears only for a steady sequence of comparable trials. It covers that stage alone. Press Ctrl+C to cancel. The top row shows the mode of the displayed result until fresh results arrive.

**A run with nothing to list ends on a short result screen.** It says what happened in one line, names what the run did not cover and offers the next steps as a list. After a clean check the first choice is **Audit working code**. Move with the arrows and press Enter, or press the key shown beside a choice.

**Choose your entry point.**

| Situation | Command | What runs |
| --- | --- | --- |
| You just saved an edit | `cargo borrowmap --inspector` | Cargo checks the selected build and tries candidate changes. |
| The build already passes | `cargo borrowmap audit --inspector` | Extra trials explore copies and signatures. |
| You want to keep reviewing | `cargo borrowmap show` | Reads the latest local report and checks its freshness. |
| You want ordinary scrollback | `cargo borrowmap --plain` or `cargo borrowmap show --plain` | Fresh analysis or a saved summary, respectively. |

Both input and output need an interactive terminal. Piping, redirection, CI, `TERM=dumb` and machine formats preserve ordinary output. Set `BORROWMAP_UI=plain` for a persistent preference, or use `NO_COLOR=1` for monochrome. `show 1`, `apply`, `undo` and explicit exports remain direct shell operations.

### Find the next action

Start with `L` for keys or `Ctrl+P` and type part of an action, such as `compare`. Uppercase letters mean Shift plus the letter. A key typed in a search field becomes text. Press `Esc` to leave that field first.

| Goal | Keys |
| --- | --- |
| Look up a key, command or label | `L` or `?` for keys, `H` for the offline guide. Inside the guide press `F` to search or `b` for the browser. |
| Review storage | `K` shows the trial cache. Press `c` to preview cleanup or `Esc` to leave it alone. |
| Move through a list or scroll | `↑` and `↓`, or `k` and `j`. Use Page Up, Page Down, Home and End for distance. |
| Switch panes | Tab or Shift+Tab switches between Findings (`1`) and Inspector (`2`). `3` and `4` open source and patch. Use `g` for an ID. |
| Follow the selection | Enter opens the next detail. `Esc` closes one level, restores a maximized pane, clears an active query or goes back. |
| See original lines | `s` opens source, `c` toggles context, `n` and `N` move forward and back through locations, `o` shows rustc's message. |
| Read the change | `p` opens the patch. `n` and `N` move forward and back through hunks (also `]` and `[`). Lowercase `l` switches to side by side (also the vertical bar). A split needs 68 columns. |
| Change the proposal | `B` and `D` select the previous and next matching choice (also `<` and `>`). |
| Make room | `z` maximizes or restores a pane. Long lines wrap by default. `w` toggles wrapping. `←` and `→` turn off wrapping and scroll source or patch sideways. |
| Compare two choices | `d` opens the comparison. Tab changes sides. Up and Down change that side when there are further choices. `v` or `=` toggles equal rows. Enter selects, `Esc` returns. |
| Inspect evidence | `i` shows the workspace, `e` the selected change. `T` searches test targets and failures. `G` inspects audit gaps. `M` inspects configuration builds. |
| Jump or sort | `g` then a fix ID, file, location or error code. `S` sorts by package, path, code, category, risk or tests. Risk puts **Read first** at the top. Sorting by tests shows failures with an edit, even on a later matching choice. |
| Export without rerunning | `h` offers HTML. `y` offers location, patch or command copy via OSC 52 when the terminal allows it. |
| Stop work or leave | Ctrl+C cancels a running operation. From the main screen `q` quits. During a run, `q` requests cancellation before exit. |

### Review a large workspace

Try this on the [three-crate stockroom project](#follow-a-borrow-across-crates). From its root run `cargo borrowmap --profile ci`. Press `i` to check package selection, then `Esc`. Press `b` and select `checkout`. Press `s` and step through the evidence with `n`. Compare a local edit with a library change using `d`. Inspect the checked consumers and API risk with `e` before choosing.

Press `t` to see the proposed test command. Use Tab to cycle through selected, affected and workspace scope. Press `i` in this prompt for unit tests only. Press `y` only when the project and its services are safe to exercise. The result replaces the previous report. `T` opens a searchable list of recorded test targets and failures. Press Enter for detail and `Esc` to go back to the same search.

**The proposed pass count is an upper bound on executions.** Cargo may start a harness containing zero tests. `No tests ran` means there was no passing test evidence for that selection. `Tests not requested` means execution was off. A failing test without a comparable baseline cannot establish a regression. Check [test coverage and exclusions](#decide-which-tests-can-run).

### Search, filters and saved views

**Pick without typing.** Press `f`, select `path` with the arrows and press Enter. Pick a file and press Enter to include it or Ctrl+E to exclude it. Use `f` again to remove a term or clear all. Press `b` to start with packages.

**Type a query.** Press `F` (also `/`) and try `error:E0382`. Watch the count as you type. With an empty search, Enter picks the highlighted field, then Enter picks a value. Tab completes a suggestion for further editing. Enter keeps a valid query. Esc restores the previous selection. To remove an existing query use Ctrl+U then Enter, or Esc from Findings.

| Question | Query |
| --- | --- |
| Which moves in these crates have an applicable choice? | `package:api,worker error:E0382 eligibility:can-apply` |
| Which findings are in a subdirectory with spaces? | `path:"crates/shared types/**"` |
| Which proposals touch a library file? | `edits:**/lib.rs` |
| Where did a candidate fail tests? | `tests:new-failure,failed-after` |
| Which options have a passing test result and reorder effects? | `tests:passed effects:reorders` |
| Where did we see no explicit copy and no test run? | `allocation:no-explicit-copy tests:none-ran` |
| Which choices need manual review? | `eligibility:review-only` |
| Which diagnostics have no verified fix? | `status:no-verified-fix` |
| Which audit suggestions may move work into a function? | `impact:indirect` |
| Which observations come from the second feature build? | `config:m2` |

Different fields must match **the same alternative in the same build**. Use commas or repeat a field for alternatives. Prefix a term with `-` to exclude it. Bare words search case-insensitively. Use quotes for phrases, `~text` for fuzzy matching, `*` and `?` within a path, `**` across folders. `path` refers to the primary location. `edits` refers to changed files. `allocation:no-explicit-copy` cannot establish zero allocation. Missing evidence is never a passing test.

The Inspector, jump menu and comparison stay within matching choices. Clear the filter to see every alternative. The HTML export includes all alternatives of a matching finding. Check the eligibility, files and warnings on the selected patch. Use `V` to save a named structured query and sort order locally. `v` opens built-in and saved views. Ctrl+R renames and Ctrl+D deletes the selected local view. Literal searches, fix IDs and configuration IDs are specific to a report and cannot be saved.

```sh
cargo borrowmap show --filter 'package:checkout error:E0502'
cargo borrowmap show --plain --filter 'eligibility:read-first'
cargo borrowmap help filters
```

### Apply, undo and refresh

- `a` previews the selected change. Check filenames, changed lines and any commands that will run. Press `y` to confirm an ordinary choice. **Read first**, marked batches, hidden selections and replacing an existing undo record require typing the exact numbers displayed and pressing Enter. `Esc` cancels.
- For a set, press Space on each numbered choice. `m` lists marks and `C` clears them. **When marks exist, `a` previews the entire set**, including marks outside a filter. Check the list. BorrowMap refuses incompatible edits and rechecks combinations before writing. Requested tests can run again.
- `u` previews the last undo, even after reanalysis. Verify the reverse patch and press `y`. There is [one recovery step](#undo-an-apply). A stale or already consumed report cannot authorize another edit.
- `r` starts a new compiler-only check or audit. `x` offers to switch between those modes. A saved report opens without running Cargo. Starting fresh from it uses current defaults. Recorded command text is never executed automatically.
- `W` offers watch mode after a live, single-configuration run. Confirm to check immediately and then after saves settle. The watcher polls tracked input metadata, ignores build output, and starts **no project tests** on save. Cargo can still run build scripts and procedural macros. `W` again stops it. Review edits and use `r` to refresh after a mutation.
- **Remember a prompt.** Where offered, `y` approves once. Shift+Y remembers only that action in this workspace. Switching to Check, switching to Audit and starting Watch are separate choices. Press `R` or use `Ctrl+P` → **Remembered confirmations** to restore one or all prompts. Changes to the build selection, manifests, lockfile, tracked build scripts or Cargo configuration can bring a prompt back. Saved reports, tests, applying edits, undo and cleanup always keep their safeguards. Remembering a choice does not sandbox project code.

Press `q` to exit. After a completed live check, the shell shows how to reopen that exact snapshot with `cargo borrowmap show --report <ID>`, or how to preview undo after applying. Keep the printed ID when sharing a terminal between runs. Only the latest snapshot is retained.

A session exits with the status of its last analysis. A successful apply leaves the previous diagnostic status until a new check. `show` alone exits successfully when the saved report opened. See [exit codes](#use-the-json-report).

## Read the report

The browser viewer is optional and read-only. A completed analysis normally saves `target/borrowmap/latest.json`. Choose when to export HTML.

| Goal | Command |
| --- | --- |
| Open the last saved result without rerunning Cargo | `cargo borrowmap report` |
| Explicitly request the default browser | `cargo borrowmap report --open` |
| Write the saved page and print its location | `cargo borrowmap report --html` |
| Export matching findings with every alternative | `cargo borrowmap report --html --filter 'error:E0382'` |
| Export counts without source, paths or test logs | `cargo borrowmap report --html --redacted` |
| Run a new check and open it, or print the path | `cargo borrowmap --open` or `cargo borrowmap --html` |

On an interactive terminal, `report` asks your operating system to open the page. In the VS Code terminal use `report --open` to avoid the editor's file-link handling. In automation use `--html`. If the opener fails, use the printed path. With no display, open the file in a browser on a trusted machine.

The managed files are `index.html`, `filtered.html` and `redacted.html` inside `target/borrowmap/`. Fresh analysis, apply or undo may remove or replace them. An already open tab continues showing old information. Export again after checking your edits. Copy a page outside that directory if you need a permanent record. **Filtering does not redact private material.** Inspect any file before sharing it.

### Browser controls

These keys apply to the exported HTML page. The full-screen terminal has its own [key guide](#the-inspector).

1. **Find the cause.** Follow **A**, **B**, **C** in **Source trace**. They mark compiler evidence such as a move, a borrow and a later use. Choose **+ Context** for nearby lines or **Original compiler diagnostic** for rustc’s wording. A signature can explain why a returned reference keeps an argument borrowed.
2. **Choose a change.** Fixes in **Checked fixes** have numbers. Review-only alternatives have IDs such as `r1`. Read the actual changed files and the lines beginning with `-` and `+`. **Compare alternatives** puts two fixes side by side, or stacks them on a narrow screen. Each menu selects one alternative. Press `Esc` to return.
3. **Check the evidence.** Look at the packages checked, tests, possible allocation, effect order, public API, synchronization and panic risk. A checked change can leave unrelated errors. A borrowed value can be cheaper but impose a different API contract.
4. **Return to your terminal.** Copy a patch to inspect it or copy the apply command. The HTML snapshot cannot edit your files. Check its age and Git revision. A star indicates tracked changes at analysis time. Save and analyze again after editing.

| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous diagnostic |
| `←` / `→` | Previous / next source location |
| `↑` / `↓` | Previous / next fix in the list |
| `1` through `9` | Jump to a numbered fix |
| `g` | Enter any ID such as `12` or `r1` |
| `/` | Search when there are at least four findings. Combine with package, error and status filters. |
| `Enter` / `Esc` while searching | Return to the selected finding and keep or clear the search text, respectively. |
| `d` / `Esc` | Compare alternatives / return to the fix list |
| `c` | Copy the apply command for a numbered fix or the preview command for a review ID |
| `?` | Show or hide shortcuts |

Use the light or dark mode button to switch themes. The page URL remembers the selected finding, location, fix and comparison for this report. After an edit, regenerate the page before refreshing it. Leave a menu or scrollable code pane if it has captured the arrow keys.

### What can I apply?

| Result | What it establishes |
| --- | --- |
| Can apply | A lower-risk option. Copies, destructors and user-defined methods still deserve review. |
| Read first | A numbered choice can affect publicly visible types, order, locking or panic conditions. Read the full diff. |
| Review only (Manual review in the Inspector) | There is no apply number. Examples include an incomplete test comparison, a new failure or an advisory API suggestion. |
| Not offered / Other attempts | An edit may have exposed a related error, failed a compiler trial or lacked evidence. Read the reason. |
| No verified fix (terminal) or No verified repair (HTML) | The bounded search did not produce an applicable edit. Use the source evidence and guidance to make a manual change. |

A successful compiler trial means **the targeted diagnostic disappeared without a newly observed error in the checked scope**. This says nothing conclusive about output, performance or callers outside that scope.

### Why is this review only?

A review ID like `r1` is for manual edits. A signature can compile and still affect other callers. A test failure or a feature comparison can also rule out automatic application.

Press `e` for the reason, `p` for the patch or `y` for copy options. In a shell, use the ID on screen.

```sh
cargo borrowmap show r1
```

Check callers, tests and features before editing. A numbered **Read first** fix can be applied after you review the risk and confirm its number.

### Keep the right report

- Copy the entire suggested command, including `--report` and its 16-character ID, when switching terminals. The ID guards against using the same number from a newer run. `show`, `diff`, `apply` and `undo` also accept `--manifest-path PATH`.
- Only a completed analysis replaces the earlier selection. `Ctrl-C` during analysis preserves the previous report. Applying makes that report read-only. After an edit, a stale-report message or an upgrade from 0.4 or earlier, analyze again and choose again.
- `show 1 2` can display competing alternatives. `apply --dry-run 1 2` checks selection and recorded inputs together. It refuses incompatible choices and writes no source. Neither command compiles the combination.
- Actual application of multiple choices or a member of a batch rechecks that selection in a private copy, including requested test verification. A solo choice already checked individually can use the saved evidence.

If you are scripting a preview, read the ID from the local analysis. In a POSIX shell at the workspace root with Python 3 installed, run

```sh
id=$(python3 -c 'import json; print(json.load(open("target/borrowmap/latest.json"))["report_id"])')
cargo borrowmap show 1 --report "$id"
cargo borrowmap apply --dry-run 1 --report "$id"
```

An ID mismatch means the report changed. Check the new diff before deciding again.

## How to run the projects

The examples below are **independent projects**. Pick one by [error code](#find-an-error-code) or work through them in order. Their paths start in a common practice directory. Return there before creating the next one. For a name like `titles`, run `cargo new --edition 2021 --vcs none titles`, replace its `src/main.rs` and run the commands inside that project. Skip creation if you already have the kit. The audit, journal and stockroom projects use libraries. They have no binary for `cargo run`. Use `cargo test` after fixing them. Workspace exercises supply their own manifests.

If you have the BorrowMap sources, Python 3.10+ can write all the starting projects to a new directory. This is optional. From the repository root, run

```sh
python3 cli/tutorial.py ../borrowmap-practice
cd ../borrowmap-practice/titles
```

From an unpacked crate, the script is `tutorial.py`. It only creates files. Source distributions include the generator and all the example code. A normal `cargo install` installs just the executable. Most programs **start broken**. For each short example, begin with

```sh
cargo borrowmap --offline
cargo borrowmap show 1
```

If the diff does what the example asks, apply **the matching number** and verify with `cargo run --quiet --offline`. Some exercises call for tests or manual edits instead. Rust compiler versions can change the diagnostics, available hints and order. The examples describe observed choices. A similar program may have no suggested fix.

### Find an error code

| Diagnostic | Exercises |
| --- | --- |
| `E0596` · immutable binding | [Add a vector entry](#start-with-an-immutable-binding) |
| `E0382` · moved value | [Helper takes a string](#repair-a-moved-string) · [For loop](#keep-a-vector-after-a-loop) · [Partial move](#avoid-a-partial-move) · [Reborrow](#pass-an-optional-mutable-reference-twice) · [Mutable alias](#lend-a-mutable-reference-to-a-local-binding) · [Lock snapshot](#read-a-value-before-releasing-a-lock) · [Joint fix](#repair-a-library-and-check-its-consumer) |
| `E0716` · dropped temporary | [Owner of a slice](#keep-the-owner-of-a-temporary-alive) · [Formatted fallback](#keep-a-formatted-fallback-alive) |
| `E0506` · assignment during a borrow | [Old value](#remember-a-value-before-a-write) · [Optional value](#fill-an-empty-option-once) |
| `E0502` · overlapping read and write | [Fields](#borrow-one-field-after-reading-another) · [Split slices](#split-a-mutable-slice-at-one-boundary) · [Map traversal](#remove-entries-while-traversing-a-map) · [Library signature](#follow-a-borrow-across-crates) · [Disjoint access](#update-a-disjoint-field) · [Other callers](#compare-a-field-edit-when-the-helper-still-has-callers) · [Argument order](#separate-a-side-effect-from-an-argument) · [Callback](#use-the-callback-argument) |
| `E0499` · overlapping mutable accesses | [Indices](#check-two-runtime-indices) · [Map entry](#resolve-two-diagnostics-with-one-map-entry) · [Parser](#let-a-parser-advance-while-a-token-is-in-use) · [Take an option](#take-a-value-out-of-an-option) · [Two closures](#create-a-second-closure-after-the-first-call) |
| `E0503` · using a mutably borrowed value | [Mutable lookup](#find-a-slot-and-return-a-mutable-reference) · [Macro call](#follow-an-error-into-a-macro-call) |
| `E0521` · escaping reference | [Deferred job](#read-a-value-before-building-a-deferred-job) · [Visitor](#keep-references-passed-through-a-visitor) |
| `E0597` · owner drops too early | [Box a value](#move-the-value-into-a-trait-object) |
| `E0106` or `E0515` · returning a reference | [Choose an input](#return-one-of-two-inputs) · [Return owned text](#return-a-locally-built-string) |
| `E0373`, `E0277` or `E0505` | [Return a closure](#return-a-closure-that-owns-its-input) · [Thread scope](#join-a-thread-while-its-inputs-are-alive) · [Shared ownership](#share-ownership-between-threads) · [Lock guard](#release-a-lock-before-consuming-its-owner) |
| Message without a code | [Trait object lifetime](#return-a-borrowed-trait-object) · [Non-`Send` future](#keep-a-guard-out-of-a-suspended-future) |

## Moves and temporaries

Follow the value from its owner to its last use. These examples show when to lend it, move it later or give a temporary a name.

### Start with an immutable binding

**`binding/src/main.rs`**

```rust,compile_fail,E0596
fn main() {
    let events = Vec::new();
    events.push("start");
    println!("{events:?}");
}
```

`push` takes mutable access to the vector. `E0596` points to the call, but the edit belongs at the binding. Look for `let mut events`. The output should be `["start"]`. This changes what the owner may do. It cannot remove a competing live borrow or make an immutable reference writable.

### Keep a vector after a loop

`E0382` here comes from the loop itself. The implicit call to `into_iter` consumes the vector.

**`titles/src/main.rs`**

```rust,compile_fail,E0382
fn main() {
    let titles = vec![String::from("Dune"), String::from("Emma")];
    for title in titles {
        println!("{title}");
    }
    println!("books: {}", titles.len());
}
```

Look for `for title in &titles`. The loop borrows each element. After the loop, the program prints `books: 2`. Cloning the vector would duplicate both strings to get the same output. If the body needs to take ownership of each string, borrowing changes what it receives.

### Avoid a partial move

**`partial/src/main.rs`**

```rust,compile_fail,E0382
struct Account {
    email: String,
    id: u32,
}

fn print_id(account: &Account) {
    println!("id: {}", account.id);
}

fn main() {
    let account = Account { email: "ada@example.org".into(), id: 7 };
    let email = account.email;
    println!("{email}");
    print_id(&account);
}
```

Moving `account.email` prevents borrowing the entire `account` later, even though `print_id` only reads a number. Look for `let email = &account.email;`. The output ends with `id: 7`. When you need to move the field, consider whether the helper could take only the ID.

### Keep the owner of a temporary alive

**`trim/src/main.rs`**

```rust,compile_fail,E0716
fn main() {
    let city = String::from("  Lima  ").trim();
    println!("{city}");
}
```

`E0716` points to the temporary `String`. The slice returned by `trim` still needs that string after the statement ends. In the diff, find the new binding for the **owner** and check that `trim()` uses it. Expect `Lima`. Changing a lifetime annotation alone cannot keep a destroyed value alive.

### Keep a formatted fallback alive

**`fallback/src/main.rs`**

```rust,compile_fail,E0716
fn label(id: u32, cached: &Option<String>) -> String {
    let text = cached.as_ref().unwrap_or(&format!("row {id}"));
    text.to_uppercase()
}

fn main() {
    println!("{}", label(4, &None));
    println!("{}", label(4, &Some("spare".into())));
}
```

Even on a cache hit, `unwrap_or` evaluates the fallback. The reference returned on a miss must point to a string that survives until `to_uppercase`. Follow the call to `format!` if the compiler starts in the macro. Look for `let fallback = format!("row {id}");` followed by `unwrap_or(&fallback)`. Expect `ROW 4` and `SPARE`.

This repair keeps eager formatting on every call. If hits are frequent and constructing the fallback is expensive, a branch computing the final result only when needed may suit the application better.

### Remember a value before a write

**`snapshot/src/main.rs`**

```rust,compile_fail,E0506
fn main() {
    let mut count = 10;
    let before = &count;
    count = 20;
    println!("{before} -> {count}");
}
```

`E0506` protects the reference across the assignment. The desired output is `10 -> 20`. For this `Copy` integer, `let before = count;` keeps the old value without borrowing it. For a large type, check the cost of a snapshot.

Run `cargo borrowmap show 1 r1`. Moving the print above the write would give `10 -> 10`. Rust now warns that nothing reads the assignment of `20`. BorrowMap keeps the diff available as `r1` and withholds its apply number.

## Mutable borrows and collections

Look for overlapping access to the same data. The examples below separate reads from writes, split independent fields and change how a collection is traversed.

### Lend a mutable reference to a local binding

**`append/src/main.rs`**

```rust,compile_fail,E0382
fn append(values: &mut Vec<i32>) {
    let first = values;
    first.push(1);
    values.push(2);
}

fn main() {
    let mut list = Vec::new();
    append(&mut list);
    println!("{list:?}");
}
```

Moving the `&mut` into `first` leaves the original binding unusable. Look for `let first = &mut *values;`. The shorter borrow ends after `first.push(1)` and the next line can use `values` again. Expect `[1, 2]` with no cloned vector. If the two uses must overlap, this edit alone cannot help.

### Pass an optional mutable reference twice

**`reborrow/src/main.rs`**

```rust,compile_fail,E0382
fn append(out: Option<&mut String>, suffix: &str) {
    if let Some(text) = out {
        text.push_str(suffix);
    }
}

fn main() {
    let mut title = String::from("Rust");
    let out = Some(&mut title);
    append(out, "!");
    append(out, "?");
    println!("{title}");
}
```

Passing `out` by value moves the option on the first call. Look for both `let mut out` and `append(out.as_deref_mut(), "!")`. The first call gets a short reborrow. The second can consume the original option. Expect `Rust!?`.

### Borrow one field after reading another

**`fields/src/main.rs`**

```rust,compile_fail,E0502
struct Inbox {
    unread: usize,
    messages: Vec<String>,
}

impl Inbox {
    fn count(&self) -> usize {
        self.unread
    }
}

fn main() {
    let mut inbox = Inbox { unread: 2, messages: vec![] };
    let messages = &mut inbox.messages;
    println!("unread: {}", inbox.count());
    messages.push("Welcome".into());
}
```

Although the fields are distinct, `count(&self)` asks to borrow the receiver while `messages` holds a mutable reference into it. Compare the ordering choices with `cargo borrowmap show 1 2`. Taking `&mut inbox.messages` immediately **after** the count keeps the log before the push. Check the effect order when an accessor does more than read a field.

### Update a disjoint field

**`document/src/main.rs`**

```rust,compile_fail,E0502
struct Document {
    title: String,
    views: u32,
}

impl Document {
    fn visit(&mut self) {
        self.views += 1;
    }
}

fn show(doc: &mut Document) {
    let title = &doc.title;
    doc.visit();
    println!("{title} · {}", doc.views);
}

fn main() {
    let mut doc = Document { title: "News".into(), views: 0 };
    show(&mut doc);
}
```

`visit` takes the whole document mutably while `title` is still borrowed. Compare `cargo borrowmap show 1 r1`. The first choice copies the title. The review-only diff uses `doc.views += 1;` directly. The title and view count are separate fields.

Read the full method. This particular method only increments the count. If it also enforced permissions, updated a timestamp or notified listeners, bypassing it would lose that behavior. Even here, two copies of the increment could drift as the program changes. Consider a narrower helper if multiple callers need the same policy.

In this example `visit` loses its last caller. Rust reports `dead_code` at the method. BorrowMap leaves that design decision to you and gives the field edit no apply number. To try the first alternative, preview it with `cargo borrowmap apply --dry-run 1`. Apply it with the report ID shown on your machine, then run `cargo run --quiet --offline`. Expect `News · 1`. This option keeps the method at the cost of copying the title.

### Compare a field edit when the helper still has callers

**`hits/src/main.rs`**

```rust,compile_fail,E0502
struct Page {
    path: String,
    hits: usize,
}

impl Page {
    fn record(&mut self) {
        self.hits += 1;
    }
}

fn log_request(page: &mut Page) {
    let path = &page.path;
    page.record();
    println!("{path} · {}", page.hits);
}

fn main() {
    let mut page = Page { path: "/docs".into(), hits: 0 };
    page.record();
    log_request(&mut page);
}
```

The first request updates the counter silently. The second also prints the path and the updated count. The required output is `/docs · 2`. Moving the print earlier would report only one hit.

Run `cargo borrowmap show 1 3`. Choice `3` increments `page.hits` while the reference to `page.path` stays live. It avoids copying the path. Here `main` still calls `record`, so the compiler has no unused-method warning. BorrowMap marks the direct update **Read first** because it duplicates the helper’s logic.

In this exercise, preview `cargo borrowmap apply --dry-run 3` before applying the command with the current report ID. Run `cargo run --quiet --offline` to check the output. A helper taking just `&mut page.hits` can keep the increment in one place. If recording also changes the path, decide whether to log the old or the new path first.

### Split a mutable slice at one boundary

**`halves/src/main.rs`**

```rust,compile_fail,E0502
fn add_prefix(v: &mut [i32], mid: usize) {
    let left = &v[..mid];
    let right = &mut v[mid..];
    for (x, y) in right.iter_mut().zip(left) {
        *x += *y;
    }
}

fn main() {
    let mut data = [1, 2, 3, 4];
    add_prefix(&mut data, 2);
    println!("{data:?}");
}
```

The two ranges do not overlap. Separate indexing expressions still borrow the same slice. Look for

```diff
-    let left = &v[..mid];
-    let right = &mut v[mid..];
+    let (left, right) = v.split_at_mut(mid);
```

`split_at_mut` supplies disjoint slices. Expect `[1, 2, 4, 6]`. Also try a split at zero and at the length. In either case one side is empty. An out-of-bounds split panics.

### Check two runtime indices

**`positions/src/main.rs`**

```rust,compile_fail,E0499
fn transfer(v: &mut [i32], i: usize, j: usize) {
    assert_ne!(i, j);
    let from = &mut v[i];
    let to = &mut v[j];
    *from -= 1;
    *to += 1;
}

fn main() {
    let mut data = [5, 7, 9];
    transfer(&mut data, 2, 0);
    transfer(&mut data, 0, 1);
    println!("{data:?}");
}
```

`E0499` arises because rustc cannot infer disjoint mutable accesses from the assertion. For a suitable toolchain, one review choice uses `v.get_disjoint_mut([i, j]).expect(...)`. Check the panic path. For untrusted indices, handle the error explicitly. The slice API requires Rust 1.86 or later. Respect the target package’s minimum Rust version. The two transfers should produce `[5, 8, 8]`. It matters that one transfer uses decreasing indices and the other uses increasing indices.

### Separate a side effect from an argument

**`nested/src/main.rs`**

```rust,compile_fail,E0502
fn grow(values: &mut Vec<u8>) -> Option<u8> {
    values.get({
        values.push(0);
        1
    }).copied()
}

fn main() {
    let mut values = vec![8];
    println!("{:?}", grow(&mut values));
    println!("{values:?}");
}
```

`values.get(…)` starts a shared borrow before its argument pushes a new element. Look for an edit that evaluates the argument block once in a local variable, then calls `values.get(argument).copied()`. The output is `Some(0)` followed by `[8, 0]`.

Count the writes. The example must push exactly once before the lookup. Pulling an argument out of a conditional, a short-circuited expression or a call with another effectful argument can change whether it runs and in what order.

### Find a slot and return a mutable reference

**`vacancy/src/main.rs`**

```rust,compile_fail,E0499
fn find(slots: &mut [Option<u16>]) -> &mut Option<u16> {
    for (pos, item) in slots.iter_mut().enumerate() {
        let Some(n) = item else { return item };
        assert!(*n != 0, "Invalid entry at {pos}");
    }
    &mut slots[0]
}

fn main() {
    let mut slots = [Some(1), None];
    *find(&mut slots) = Some(2);
    *find(&mut slots) = Some(3);
    println!("{slots:?}");
}
```

This function returns the first empty slot, or the first slot when full. On this compiler the early return from `iter_mut` can keep the borrow alive across the fallback. You may see both `E0499` and `E0503` with the same numbered fix. Look for `slots.iter()` during the search and `return &mut slots[pos]` only at the return.

The first call fills slot 1. The second replaces slot 0. Expect `[Some(3), Some(2)]`. The fallback indexes `slots[0]`. It still panics for an empty slice. If empty input is legal, decide how to represent failure in the API. A future compiler may accept the original loop directly.

### Resolve two diagnostics with one map entry

**`scores/src/main.rs`**

```rust,compile_fail,E0499
use std::collections::HashMap;

fn score(map: &mut HashMap<String, u32>, key: String) -> &mut u32 {
    if let Some(value) = map.get_mut(&key) {
        return value;
    }
    map.insert(key.clone(), 0);
    map.get_mut(&key).unwrap()
}

fn main() {
    let mut map = HashMap::from([("Ada".into(), 5)]);
    *score(&mut map, "Ada".into()) += 1;
    *score(&mut map, "Lin".into()) += 1;
    println!("{} {}", map["Ada"], map["Lin"]);
}
```

A returned mutable reference can keep the earlier lookup live across insertion. The same patch can appear under two `E0499` diagnostics. Look for one shared fix number replacing the whole lookup sequence with `map.entry(key).or_insert(0)`. Select it **once**. Check both the hit and miss paths. The expected output is `6 1`.

This function already owns `key`. In a different lookup, constructing an owned key for `entry` could allocate even on hits. If computing the value is expensive or has effects, consider lazy initialization.

### Remove entries while traversing a map

**`prune/src/main.rs`**

```rust,compile_fail,E0502
use std::collections::HashMap;

fn clean(map: &mut HashMap<String, u32>) {
    for key in map.keys() {
        if key.starts_with("tmp-") {
            map.remove(key);
        }
    }
}

fn main() {
    let mut map = HashMap::from([("tmp-1".into(), 2), ("keep".into(), 7)]);
    clean(&mut map);
    assert_eq!(map.get("keep"), Some(&7));
    assert!(!map.contains_key("tmp-1"));
    println!("{} left", map.len());
}
```

Calling `map.remove` needs mutable access while the iterator holds a shared borrow. The `retain` predicate says which entries to **keep**. Verify that `tmp-1` disappears and `keep` survives. The output is `1 left`. Counting the entries alone would miss a reversed predicate.

### Fill an empty option once

**`slot/src/main.rs`**

```rust,compile_fail,E0506
fn hostname(value: &mut Option<String>) -> &str {
    if let Some(s) = value.as_ref() {
        return s;
    }
    *value = Some("localhost".into());
    value.as_ref().unwrap()
}

fn main() {
    let mut name = None;
    println!("{}", hostname(&mut name));
}
```

Inspect the proposed `value.get_or_insert_with(|| "localhost".into())`. It initializes only the empty case and returns a reference into the slot. The output is `localhost`. Try `Some(String::from("cache"))` as the initial value and verify that the existing name wins.

### Take a value out of an option

**`parcel/src/main.rs`**

```rust,compile_fail,E0499
fn consume(slot: &mut Option<Vec<u8>>) -> usize {
    if let Some(bytes) = slot {
        slot.take();
        bytes.len()
    } else {
        0
    }
}

fn main() {
    let mut slot = Some(vec![1, 2, 3]);
    println!("{}", consume(&mut slot));
    assert!(slot.is_none());
    println!("{}", consume(&mut slot));
}
```

The pattern borrows the bytes inside `slot`, then `slot.take()` asks to change that same option. Look for `if let Some(bytes) = slot.take()` and removal of the second call. The branch now owns the vector. The first call should print `3` and leave `None`. The second prints `0`. If the bytes must remain available, reject this change and read through a shared reference.

## Lifetimes

Start with the owner. A lifetime annotation can express how long a reference is valid. It cannot keep a local value alive after a function returns.

### Return one of two inputs

**`choose/src/main.rs`**

```rust,compile_fail,E0106
fn longer(first: &str, second: &str) -> &str {
    if first.len() >= second.len() {
        first
    } else {
        second
    }
}

fn main() {
    println!("{}", longer("map", "borrow"));
}
```

`E0106` asks where the result comes from. It can come from either input. Look for

```diff
-fn longer(first: &str, second: &str) -> &str {
+fn longer<'a>(first: &'a str, second: &'a str) -> &'a str {
```

Both inputs must be valid for the time the result is used. Their owners may have different lifetimes. The result prints `borrow` here. Try swapping the arguments to exercise the other branch. If the caller must keep the result after both owners are gone, consider returning owned data.

### Return a locally built string

**`badge/src/main.rs`**

```rust,compile_fail,E0515
fn badge(prefix: &str, id: u32) -> &str {
    let label = format!("{prefix}-{id}");
    label.as_str()
}

fn main() {
    println!("{}", badge("news", 7));
}
```

This is `E0515`. The formatted label belongs to the function and is dropped on return. Compare `cargo borrowmap show 1 2`. Look for `-> String` and returning `label` directly. Reusing the string avoids an extra copy. Expect `news-7`. Changing a public return type would require checking downstream callers.

### Let a parser advance while a token is in use

**`parser/src/main.rs`**

```rust,compile_fail,E0499
struct Parser<'s> {
    input: &'s str,
    at: usize,
}

impl<'s> Parser<'s> {
    fn next(&'s mut self) -> &'s str {
        let i = self.at;
        self.at += 1;
        &self.input[i..i + 1]
    }
}

fn main() {
    let mut p = Parser { input: "ab", at: 0 };
    let a = p.next();
    let b = p.next();
    println!("{a}{b}");
}
```

The receiver borrow lasts for `'s`, the lifetime of the input. The first token then blocks the second call. Inspect the proposed receiver change.

```diff
-    fn next(&'s mut self) -> &'s str {
+    fn next(&mut self) -> &'s str {
```

The token borrows from the original input. The mutable access to the cursor only has to last through the call. The output is `ab`. This tiny parser assumes two ASCII bytes. A production parser needs bounds and UTF-8 boundary checks. If a method returns a reference into a buffer it can later overwrite, the same change may be invalid.

### Return a borrowed trait object

**`boxes/src/main.rs`**

```rust,compile_fail
fn display<'a>(s: &'a str) -> Box<dyn std::fmt::Display> {
    Box::new(s)
}

fn main() {
    let name = String::from("Ada");
    println!("{}", display(&name));
}
```

The diagnostic may have a title without an error code. This return type defaults to a `'static` object bound. Look for `Box<dyn std::fmt::Display + 'a>`. The box owns its contents, but those contents still include a borrowed string. Expect `Ada`.

### Move the value into a trait object

**`boxed/src/main.rs`**

```rust,compile_fail,E0597
use std::fmt::Display;

fn main() {
    let label: Box<dyn Display + '_> = {
        let text = String::from("cache");
        Box::new(&text)
    };
    println!("{label}");
}
```

The outer box would hold a reference to a string dropped at the inner brace. Look for `Box::new(text)`. The box now owns the original string and displays `cache`. This works because the inner block has no later use for `text`. Boxing still allocates. The edit avoids cloning the string.

## Closures and callbacks

Check what each closure captures and when the caller can invoke it. A closure may borrow a value for longer than its body suggests.

### Return a closure that owns its input

**`capture/src/main.rs`**

```rust,compile_fail,E0373
fn make(prefix: String) -> impl Fn(&str) -> String {
    |name| format!("{prefix} {name}")
}

fn main() {
    let greet = make("Hello".into());
    println!("{}", greet("Ada"));
}
```

Adding `move` before `|name|` transfers the owned prefix into the returned closure. It can still implement `Fn` because formatting only reads the prefix. Expect `Hello Ada`. The same keyword on a borrowed prefix would transfer a reference and retain a lifetime constraint.

### Create a second closure after the first call

**`actions/src/main.rs`**

```rust,compile_fail,E0499
fn main() {
    let mut events = Vec::new();
    let mut start = || events.push("start");
    let mut stop = || events.push("stop");
    start();
    stop();
    println!("{events:?}");
}
```

Both closures capture `events` mutably. Move the declaration of `stop` below the last call to `start`. Check that the **calls** still occur in their original order. Expect `["start", "stop"]`. If both callbacks must remain available, pass the collection into each callback explicitly instead of storing two mutable captures.

### Use the callback argument

**`observer/src/main.rs`**

```rust,compile_fail,E0502
struct Counter(u32);

impl Counter {
    fn edit(&mut self, f: impl FnOnce(&mut Self)) {
        f(self);
    }

    fn trace(&mut self) {
        self.edit(|current| println!("counter = {}", self.0));
    }
}

fn main() {
    Counter(7).trace();
}
```

The closure captures `self` at the same time that `edit` needs mutable access to it. In this implementation `edit` passes the very same counter as `current`. Reusing `current.0` inside the closure prints `counter = 7`. Check the callback contract. A method could pass a temporary copy or a different object.

### Read a value before building a deferred job

**`jobs/src/main.rs`**

```rust,compile_fail,E0521
fn job(f: impl FnOnce() -> usize + 'static) -> Box<dyn FnOnce() -> usize> {
    Box::new(f)
}

fn later(items: &[usize]) -> Box<dyn FnOnce() -> usize> {
    job(move || items[0])
}

fn main() {
    let task = {
        let items = vec![7, 9];
        later(&items)
    };
    println!("{}", task());
}
```

The `move` closure still captures a borrowed slice. Moving a reference does not extend the life of its referent. Look for `let element = items[0];` before the closure, then `job(move || element)`. The task owns a `usize` and prints `7` even after the vector has been dropped.

This changes **when** the index is read. An empty slice would panic while creating the job, even if nobody calls it. If that timing matters, validate the input first or let the task own the data it needs.

### Keep references passed through a visitor

**`visitor/src/main.rs`**

```rust,compile_fail,E0521
fn each(ids: &[u16], mut read: impl FnMut(&u16)) {
    for id in ids {
        read(id);
    }
}

fn collect(ids: &[u16]) -> Vec<&u16> {
    let mut out = vec![];
    each(ids, |id| out.push(id));
    out
}

fn main() {
    println!("{:?}", collect(&[3, 5]));
}
```

The original callback must accept a reference of any call duration. That contract gives `collect` no reason to believe a saved reference can outlive the callback. Inspect the proposed change to `each`.

```diff
-fn each(ids: &[u16], mut read: impl FnMut(&u16)) {
+fn each<'items>(ids: &'items [u16], mut read: impl FnMut(&'items u16)) {
```

Now the visitor receives references with the lifetime of the input slice. The vector in `collect` stores those references and prints `[3, 5]`. This works because every element comes from `ids`. A visitor implementation that also hands out references to temporary values could not honor the new promise.

### Follow an error into a macro call

**`capacity/src/main.rs`**

```rust,compile_fail,E0503
macro_rules! capacity {
    ($buf:expr) => { $buf.limit.max(2) };
}

struct Buffer {
    limit: usize,
}

impl Buffer {
    fn grow(&mut self, limit: usize) {
        self.limit = limit;
    }

    fn prepare(&mut self) {
        let buf = &mut *self;
        buf.grow(capacity!(self));
    }
}

fn main() {
    let mut buf = Buffer { limit: 1 };
    buf.prepare();
    println!("{}", buf.limit);
}
```

A location in the macro definition may be the compiler’s primary evidence. Find the call inside `prepare` as well. The mutable reborrow already exists as `buf`. Look for `buf.grow(capacity!(buf))` at that call site. The limit becomes `2`.

Review the expansion before accepting this kind of change. This macro reads one field once. BorrowMap can sometimes follow a compiler-provided call site. Arbitrary macro expansions and generated files can still produce guidance without a patch. An error in `OUT_DIR` points back to the generator. A checked-in source file can be edited. A leading `// @generated` marker triggers a review warning because regeneration may overwrite the edit. Unmarked generated files can look like handwritten code.

## Threads and async

Follow captured data through the point where work completes. These examples cover scoped threads, shared ownership and lock guards held across a suspension.

### Join a thread while its inputs are alive

**`threads/src/main.rs`**

```rust,compile_fail,E0373
use std::thread;

fn main() {
    let data = vec![1, 2, 3];
    let task = thread::spawn(|| data.iter().sum::<i32>());
    let sum = task.join().unwrap();
    println!("{sum} from {} values", data.len());
}
```

An ordinary spawned thread can outlive the stack frame. Forcing a `move` into it would lose the vector needed for `data.len()`. Inspect the change to `thread::scope` and `scope.spawn`. Verify where the join happens and what happens on panic. Expect `6 from 3 values`.

### Share ownership between threads

**`sharing/src/main.rs`**

```rust,compile_fail,E0277
use std::rc::Rc;

fn main() {
    let name = Rc::new(String::from("ready"));
    let worker = Rc::clone(&name);
    let task = std::thread::spawn(move || worker.len());
    println!("{} {}", name, task.join().unwrap());
}
```

`Rc` uses a non-atomic reference count. BorrowMap can recognize this `E0277` as a thread-safety issue and propose `Arc`. Review **all** changed uses, including the import. Expect `ready 5`. Atomic reference counting has a cost. An `Arc` alone cannot make arbitrary inner data safe to share.

### Release a lock before consuming its owner

**`guard/src/main.rs`**

```rust,compile_fail,E0505
use std::sync::Mutex;

fn finish(lock: Mutex<Vec<i32>>) -> Vec<i32> {
    lock.into_inner().unwrap()
}

fn main() {
    let lock = Mutex::new(vec![1, 2]);
    let mut writer = lock.lock().unwrap();
    writer.push(3);
    let data = finish(lock);
    println!("{data:?}");
}
```

The guard still borrows `lock` at the move. Compare the explicit `drop(writer)` and the shorter block with `cargo borrowmap show 1 2`. Both can produce `[1, 2, 3]`. Check exactly when unlocking is allowed, especially if other threads can observe intermediate state.

### Read a value before releasing a lock

**`meter/src/main.rs`**

```rust,compile_fail,E0382
use std::sync::Mutex;

fn sample(meter: &Mutex<i32>) -> i32 {
    let mut first = meter.lock().unwrap();
    *first += 1;
    drop(first);
    let mut next = meter.lock().unwrap();
    *next += 10;
    *first + *next
}

fn main() {
    println!("{}", sample(&Mutex::new(1)));
}

#[test]
fn includes_both_readings() {
    assert_eq!(sample(&Mutex::new(1)), 14);
}
```

```sh
cargo borrowmap --verify-tests --test-timeout 30
cargo borrowmap show 1
```

The intended readings are 2 before releasing the guard and 12 after reacquiring the lock. Look for `let first_value = *first;` immediately before `drop(first);`. BorrowMap can save a scalar or a collection’s length there. A change to `drop(&first)` would keep the guard alive and could hang the next lock attempt. The earlier read still needs review. Other threads may change the meter between the two acquisitions.

After applying the matching change, `cargo test --offline` should pass and `cargo run --quiet --offline` should print `14`. A single-threaded test cannot establish absence of concurrency bugs.

### Keep a guard out of a suspended future

**`suspend/src/main.rs`**

```rust,compile_fail
use std::sync::Mutex;

async fn update(n: &Mutex<u32>) {
    let mut guard = n.lock().unwrap();
    *guard += 1;
    async {}.await;
}

fn needs_send(_: impl Send) {}

fn main() {
    let n = Mutex::new(0);
    needs_send(update(&n));
}
```

`needs_send` forces the compiler to check `Send`. The guard would be stored across `.await`. Look for a block around the lock and increment that ends **before** the await. Try `cargo check --offline` after applying.

This is a compile-time exercise. The program creates and drops a future without polling it. It prints nothing and performs no increment. A real application needs an executor and tests for the concurrency contract. If a later access must hold the same lock, shortening the scope may change correctness.

## Test the behavior

The ticket must close and report its **old** status. Two different edits can compile. Use the test to distinguish them.

**`order/src/main.rs`**

```rust,compile_fail,E0502
struct Ticket {
    status: String,
}

impl Ticket {
    fn status(&self) -> &str {
        &self.status
    }

    fn close(&mut self) {
        self.status = "closed".into();
    }
}

fn close_and_report(ticket: &mut Ticket) -> String {
    let before = ticket.status();
    ticket.close();
    format!("was {before}")
}

fn main() {
    let mut t = Ticket { status: "open".into() };
    println!("{}", close_and_report(&mut t));
}

#[test]
fn remembers_old_status() {
    let mut t = Ticket { status: "open".into() };
    assert_eq!(close_and_report(&mut t), "was open");
    assert_eq!(t.status, "closed");
}
```

Run these before changing the source. Each analysis produces a fresh report.

```sh
cargo borrowmap --offline
cargo borrowmap --verify-tests --offline
```

| Proposal | Compiler | `remembers_old_status` | Decision |
| --- | --- | --- | --- |
| Own the result with `.to_owned()` before closing | Accepted | Passes with `was open` | Numbered. Decide if the extra allocation is appropriate. |
| Close before reading the status | Accepted | Fails with `was closed` | Review only. No apply number after verification. |

The initial ticket program cannot compile, so its baseline tests are **skipped**. The first passing test is evidence for the changed program only. The terminal names the affected package and adds `tested only after the edit`. To inspect the rejected edit and its failing test, use `cargo borrowmap show r1`. A review ID never works with `apply`. When every compiled alternative is withheld, look for `Review r1 manually` and the next step for that diff. Each alternative can have a different blocker.

```sh
cargo borrowmap show 1
cargo borrowmap apply 1
cargo test --offline
cargo run --quiet --offline
```

Expect one passing test and `was open`. With more tests, look for **new failures**, **existing failures**, **skipped** packages and **incomplete** runs. New failures and incomplete comparisons block application. Existing failures may remain. Zero tests mean zero behavioral coverage. Flaky tests, custom runners and external services need separate review.

### Decide which tests can run

**On a terminal, your tests run before every save.** Use `--no-tests` to leave them out once, or the policy below to leave some of them out for good. Text, JSON, HTML and the Inspector only run tests with `--verify-tests`, which tests every fix during the check. The options in this section work for both.

First, review any build scripts, procedural macros, test setup, credentials and service endpoints in the workspace. A scratch directory isolates edits to source. **It provides no network, filesystem or database sandbox.** A verified run can execute tests once for the baseline and again for each eligible edit. A patch already blocked by a compiler warning skips this test pass. A later combined apply can rerun them too. Use disposable fixtures, test accounts and local mocks. Run destructive or stateful suites separately under your own controls.

| Need | Command |
| --- | --- |
| Compile test targets only | `cargo borrowmap -- --tests` |
| Save without running tests | `cargo borrowmap --no-tests` |
| Test every fix during the check | `cargo borrowmap --verify-tests` |
| Restrict each trial to affected packages in the selection | `cargo borrowmap --workspace --verify-tests --test-scope affected` |
| Check a package and test the workspace | `cargo borrowmap -p checkout -F labels --verify-tests --test-scope workspace` |
| Run only library and binary unit tests | `cargo borrowmap --verify-tests --unit-only` |
| Stop a long test command after 60 seconds | `cargo borrowmap --verify-tests --test-timeout 60` |

- **Selection.** The default `selected` scope preserves the requested Cargo selection. `affected` intersects it with the edited packages and their workspace dependents. It uses their union for the baseline. `workspace` includes other members, respecting explicit exclusions. Only request this wider scope when those tests are safe to run. Use exact package names for verification.
- **Targets.** Ordinary verification includes unit, integration and documentation tests. With `--verify-tests -- --tests` or `--verify-tests --all-targets`, BorrowMap adds a separate `cargo test --doc` for eligible libraries. Specific target selectors such as `-- --test checkout_api` restrict coverage. A workspace containing examples can use separate test and doctest commands to avoid building unrelated examples. Use `--all-targets` to include example builds. `--unit-only` omits integration tests and doctests. A custom harness can report a successful exit without individual case counts.
- **Evidence.** A broken package and its transitive workspace dependents are skipped before the edit. The report names newly failing tests by package and target, separates earlier failures and counts ignored cases. A package with no executed cases supplies no direct passing tests. Inspect which packages ran. A skipped baseline cannot establish whether a failure was present before the fix.
- **Limits.** The default timeout is 300 seconds per Cargo test command, including compilation. Choose 1 to 86400 seconds. A timeout ends that command, stops later test passes and withholds affected edits. Control-C cancels the analysis. Earlier external side effects may remain.

To exclude sensitive suites from BorrowMap, add a policy in the **workspace root** `Cargo.toml`. Substitute actual package and target names. These example names are illustrative.

```toml
[workspace.metadata.borrowmap.tests]
exclude-packages = ["live-payments"]
exclude-targets = ["gateway/remote_db"]
```

Cargo has no general negative selector for one test binary. BorrowMap conservatively omits the entire containing package. With `--unit-only`, a listed integration test, example or bench already falls outside the selection, so eligible units can still run. Unknown names stop verification. Excluding an affected package withholds its patch. This policy does not stop builds or tests in other packages from contacting services.

## Combine independent fixes

Two functions fail for different reasons. The first moves its vector. The second keeps a slice of a temporary.

**`batch/src/main.rs`**

```rust,compile_fail,E0382,E0716
fn names(v: Vec<String>) {
    for name in v {
        println!("{name}");
    }
    println!("names: {}", v.len());
}

fn city() {
    let place = String::from("  Lima ").trim();
    println!("{place}");
}

fn main() {
    names(vec!["Ada".into()]);
    city();
}
```

```sh
cargo borrowmap --offline
cargo borrowmap show 1 2 3
```

In this run, `1` borrows the vector, `2` clones the same vector, and `3` names the string before trimming. **1 and 2 compete. 1 and 3 address different errors.**

A message like `target resolved in batch · 1 other baseline error` means that independent changes shared a compiler trial. The count describes original errors outside that function. It cannot predict the exact result of applying that change alone.

First try an incompatible selection. This command should refuse it with status `2`, leaving both functions unchanged.

```sh
cargo borrowmap apply --dry-run 1 2
```

After confirming the numbers in the report, use

```sh
cargo borrowmap apply --dry-run 1 3
cargo borrowmap apply 1 3
cargo run --quiet --offline
```

The dry run prints the individual diffs. The actual apply checks the combination before writing. Expect `Ada`, `names: 1` and `Lima` on separate lines. Repeated numbers, overlapping edits and competing fixes for one diagnostic are refused. When the same patch resolves multiple errors, as in [the map entry example](#resolve-two-diagnostics-with-one-map-entry), select its number only once.

### Repair a library and check its consumer

When two functions block compilation of one crate, checking a single change may never reach the caller. BorrowMap can try a joint patch for independent functions. This exercise also shows why the smallest diff can be unsafe.

**`journal/Cargo.toml`**

```toml
[workspace]
members = ["entries", "consumer"]
resolver = "2"
```

**`journal/entries/Cargo.toml`**

```toml
[package]
name = "entries"
version = "0.1.0"
edition = "2021"
```

**`journal/entries/src/lib.rs`**

```rust,compile_fail,E0382
use std::sync::Mutex;

pub fn post(entries: &mut Vec<String>, line: String, sink: &dyn Fn(&str)) {
    entries.push(line);
    sink(&line);
}

pub fn close(m: &Mutex<Vec<String>>, sink: &dyn Fn(usize)) -> usize {
    let guard = m.lock().unwrap();
    drop(guard);
    sink(guard.len());
    guard.len()
}
```

**`journal/consumer/Cargo.toml`**

```toml
[package]
name = "consumer"
version = "0.1.0"
edition = "2021"

[dependencies]
entries = { path = "../entries" }
```

**`journal/consumer/src/lib.rs`**

```rust,ignore
#[test]
fn append_and_notify() {
    let mut log = Vec::new();
    entries::post(&mut log, "paid".into(), &|s| assert_eq!(s, "paid"));
    assert_eq!(log, ["paid"]);
    let lock = std::sync::Mutex::new(log);
    let count = entries::close(&lock, &|size| {
        assert!(lock.try_lock().is_ok());
        assert_eq!(size, 1);
    });
    assert_eq!(count, 1);
}
```

Run these in `journal`.

```sh
cargo borrowmap --workspace --verify-tests
cargo borrowmap show 1
```

Both `E0382` diagnostics share one number in the verified report. The joint patch copies `line` to keep it available for the callback, then saves `guard.len()` before releasing the guard in `close`. Review the extra allocation in `post`. An alternative design could read back the newly appended entry. In `close` the callback must be able to acquire the lock. The test checks that explicitly with `try_lock`.

After reading both hunks, apply the shared number **once**. Run `cargo test --workspace --offline`. Expect `append_and_notify` to pass. Use `cargo borrowmap undo --dry-run` to inspect the two reverse changes. This is a library workspace. It has no executable for `cargo run`.

## Follow a borrow across crates

**Task.** A warehouse application must print the full SKU on first delivery and a shorter label thereafter. A feature enables the failing code in `checkout`. The label function lives in `stock`. Another package, `worker`, also uses `stock`.

```text
checkout  ──uses──▶  stock  ◀──uses──  worker
   │                   │
   └─ receive()        └─ label()
```

Use the generated `stockroom` project or create the seven files below. Start in an empty directory outside another Cargo workspace. All dependencies are local.

**`stockroom/Cargo.toml`**

```toml
[workspace]
members = ["stock", "checkout", "worker"]
resolver = "2"

[workspace.metadata.borrowmap.profiles.ci]
args = ["--workspace", "--all-features"]
```

**`stockroom/stock/Cargo.toml`**

```toml
[package]
name = "stock"
version = "0.1.0"
edition = "2021"
```

**`stockroom/stock/src/lib.rs`**

```rust
pub struct Catalog(pub bool);

impl Catalog {
    pub fn restock(&mut self) {
        self.0 = true;
    }
}

pub fn label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str {
    if catalog.0 {
        sku.split('-').next().unwrap_or(sku)
    } else {
        sku
    }
}
```

**`stockroom/checkout/Cargo.toml`**

```toml
[package]
name = "checkout"
version = "0.1.0"
edition = "2021"

[dependencies]
stock = { path = "../stock" }

[features]
labels = []
```

**`stockroom/checkout/src/lib.rs`**

```rust,ignore
#[cfg(feature = "labels")]
pub fn receive(catalog: &mut stock::Catalog, sku: &str) -> String {
    let before = stock::label(catalog, sku);
    catalog.restock();
    format!("received {before}")
}

#[cfg(feature = "labels")]
#[test]
fn first_delivery() {
    let mut c = stock::Catalog(false);
    assert_eq!(receive(&mut c, "PEN-04"), "received PEN-04");
    assert_eq!(receive(&mut c, "PEN-04"), "received PEN");
}
```

**`stockroom/worker/Cargo.toml`**

```toml
[package]
name = "worker"
version = "0.1.0"
edition = "2021"

[dependencies]
stock = { path = "../stock" }
```

**`stockroom/worker/src/lib.rs`**

```rust,ignore
pub fn short_sku(sku: &str) -> String {
    stock::label(&stock::Catalog(true), sku).to_owned()
}

#[test]
fn known_item() {
    assert_eq!(short_sku("PEN-04"), "PEN");
}
```

### Reproduce the exact build

In `stockroom`, run

```sh
cargo check --offline -p checkout
cargo check --offline -p checkout --features labels
cargo borrowmap --verify-tests -p checkout -F labels --offline
cargo borrowmap show 1 r1
```

The first check succeeds because `receive` is absent. The second fails with `E0502`. With the same feature enabled, BorrowMap follows the call from `checkout/src/lib.rs` into `stock/src/lib.rs`. The signature gives both inputs and the output the same lifetime. As long as `before` is used later, the caller must keep the shared borrow of `catalog` valid. That prevents `restock` from borrowing it mutably.

### Decide which package should change

| Choice | Checked packages in this run | Consequence |
| --- | --- | --- |
| 1 · Own the result | `checkout` | A local `.to_owned()` saves the original label. It may allocate. Useful if the library cannot change. |
| r1 · Loosen the signature | `checkout`, `stock`, `worker` | The edit belongs to `stock`. Only `checkout` was selected for tests. BorrowMap withholds the edit and preserves the diff. |
| r2 · Move the operation first | `checkout` | The first delivery now looks like a repeat. `first_delivery` fails. No number when tests are requested. |

The signature change in `r1` is

```diff
-pub fn label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str {
+pub fn label<'a>(catalog: &Catalog, sku: &'a str) -> &'a str {
```

The catalog still determines **which** slice to return. The characters always come from `sku`. If a later implementation returns text stored in the catalog, it will have to respect this new contract.

### Check the other consumer

The compiler can check affected callers beyond the packages selected for tests. The `-p checkout` run executed only the checkout test after each accepted change. Ask for the full selection before deciding.

```sh
cargo borrowmap --profile ci --verify-tests --html --offline
cargo borrowmap show 2
```

`--profile ci` uses the workspace selection in the root manifest above. Open the printed file. The baseline has one passing worker test and a skipped checkout. For choice `1`, `checkout tested only after the edit` explains that the repaired checkout could run its own tests. Both numbered options have two passing consumer tests after the change. The earlier `r1` signature edit is now choice `2`. The `stock` crate itself defines no tests. Read the package names and counts separately from the list of compiler checks. Select the signature edit only if you control that API. With the numbering above, finish with

```sh
cargo borrowmap apply --dry-run 2
cargo borrowmap apply 2
cargo check --workspace --all-features --offline
cargo test --workspace --all-features --offline
```

Only `stock/src/lib.rs` should change. Both `first_delivery` and `known_item` should pass. Compile any external users separately. Other target triples and feature combinations remain untested.

### Save a workspace selection

The stockroom example defines a **BorrowMap profile**. After checking that all features work together in your project, put this table in the root `Cargo.toml`. The generated stockroom kit already includes it.

```toml
[workspace.metadata.borrowmap.profiles.ci]
args = ["--workspace", "--all-features"]
```

```sh
cargo borrowmap --profile ci
cargo borrowmap --profile ci --verify-tests --open
```

The second command is the shorter equivalent of `cargo borrowmap --open --verify-tests -- --workspace --all-features`. For projects with conflicting features, use an explicit list such as `args = ["--workspace", "-F", "checkout/labels"]`. Profiles only set Cargo selectors and build constraints. They cannot request tests, open the report or edit files. An explicit member, feature or target selection replaces the corresponding profile settings. Check the echoed command. Cargo build profiles go after the separator, for example `cargo borrowmap -- --profile release`.

For the shortest command in a **trusted workspace**, put a Cargo alias in `.cargo/config.toml`. This one explicitly opts in to running the tests every time you use it.

```toml
[alias]
bm-check = "borrowmap --profile ci --open --verify-tests"
```

Run `cargo bm-check` for that workflow. Use `cargo borrowmap show 1` and `cargo borrowmap undo` as usual. Ordinary `cargo borrowmap` still respects the usual Cargo defaults.

## Audit a clean build

`audit` is experimental. It looks for potentially unnecessary copies and opportunities to relax borrowing requirements. On a terminal, `cargo borrowmap` does this by itself once your code compiles. The three steps only ask you about changes that are likely to help. The rest waits behind **See smaller ideas**. Start with a library. Create it with `cargo new --lib --edition 2021 --vcs none audit` or use the generated `audit` directory.

**`audit/src/lib.rs`**

```rust,test_harness
pub fn label(name: String) -> String {
    name.clone()
}

fn width(text: &mut String) -> usize {
    text.len()
}

pub fn size(text: &mut String) -> usize {
    width(text)
}

pub fn length(text: &mut String) -> usize {
    text.len()
}

#[test]
fn label_round_trip() {
    assert_eq!(label("Ada".to_owned()), "Ada");
}
```

Run these in `audit`. The build already works.

```sh
cargo check --offline
cargo borrowmap audit --offline
cargo borrowmap audit --public --verify-tests --offline
cargo borrowmap show 1
```

- **Copy.** Returning `name` moves the original `String`. The `.clone()` removal has a diff and can be numbered. `label_round_trip` should still pass.
- **Private signature.** `width` only reads the string. The suggested shared access is advisory. Inspect the saved patch with `cargo borrowmap show r1`.
- **Public API.** `--public` includes additional decisions such as relaxing `length`. Signature findings have no apply number.

Changing `&mut self` to `&self` lets the method use a shared reference. This can change method resolution or invalidate assumptions in unsafe code. Review callers before making a manual edit. A passing test suite only covers the cases it ran.

Audit orders direct suggestions first, then indirect conversions and low-impact cases such as unused inputs. Removing `.to_owned()` from a function argument may just move the allocation into that function. Use `e` for evidence or filter with `impact:direct`, `impact:indirect` or `impact:low`. This ranking estimates usefulness. Eligibility and compiler evidence are separate.

The summary distinguishes inspected sites from findings and unconfirmed attempts. Check conversion costs, the semantics of `Clone` and drop timing. A user-defined clone can run arbitrary work. Approval by the compiler does not establish that removing it leaves effects unchanged.

### Review only a Git change

In a trusted Git checkout with a commit, `audit --diff HEAD` limits the scan to changed lines in **tracked** Rust files relative to `HEAD`. To try it locally, first commit the example with `name` instead of `name.clone()` in `label`. Restore the `.clone()` in your working copy, then run

```sh
cargo borrowmap audit --diff HEAD --verify-tests --offline
```

The unchanged signatures are outside the diff. Untracked files are excluded. Check the tracked-only notice and count before interpreting a clean result. `audit --diff HEAD` selects lines for analysis. `cargo borrowmap diff 1` displays a previously checked patch. If the project fails to compile, first use normal `cargo borrowmap`.

### Compare feature builds

When features select different implementations, `--all-features` can hide code behind a negative condition. Use `audit --matrix` to sample separate builds. Try this in the kit's `backends` library.

**`backends/Cargo.toml`**

```toml
[workspace]

[package]
name = "backends"
version = "0.1.0"
edition = "2021"
publish = false

[features]
remote = []
```

**`backends/src/lib.rs`**

```rust,test_harness
#[cfg(not(feature = "remote"))]
pub fn route(key: String) -> String {
    key.clone()
}

#[cfg(feature = "remote")]
pub fn route(key: String) -> String {
    key.to_owned()
}

pub fn label(name: String) -> String {
    name.clone()
}

#[test]
fn same_text() {
    assert_eq!(label(route(String::from("A1"))), "A1");
}
```

From the `backends` directory, preview the selections. Then run the comparison.

```sh
cargo borrowmap audit --matrix --plan --offline
cargo borrowmap audit --matrix --verify-tests --offline
```

**Read the evidence.** The first build, `m1`, uses the requested defaults. The second, `m2`, enables `backends/remote`. The two implementations of `route` are distinct findings because their source locations differ. The shared `label` appears once with a separate observation for each build. Press `M` to inspect commands, `e` for the selected site, `T` for tests or `G` for gaps. An unconfirmed site can be inactive or beyond the probe's reach.

After quitting, use `cargo borrowmap show r1` with an ID from your results. It lists evidence for that source location across builds and the command for the selected build. Look for a test that fails in only one build, even if every build compiled. A missing probe leaves the outcome unknown.

The first two commands below read the same saved result. The last starts a new, single-build audit that replaces it.

```sh
cargo borrowmap show --plain --filter 'config:m2 feature:remote'
cargo borrowmap show --gaps
cargo borrowmap audit -F remote --verify-tests --offline
```

**Every comparison patch is review only.** Review a single build to obtain a number for an eligible change. After editing, check the other builds again. A successful trial of one patch in one configuration cannot establish that a combination is safe elsewhere. Press `M` to inspect builds, `G` to review gaps and `T` for recorded tests. The offline HTML export also lists evidence by build.

- `--plan` reads metadata, manifests and source hints. It does no builds, tests or report writes. Add `--verify-tests` to estimate a provisional upper bound on test passes, including baselines and eligible edits. A pass may contain zero tests. Add `--json` for `test_plan` when requested, ordered selections, commands and omitted proposals. Run the same options without `--plan` to execute.
- Defaults are at most eight builds, 512 Cargo checks and 180 seconds. Narrow a run with `--max-configs 3 --max-trials 80 --matrix-timeout 90`. The check count includes probes and retries. Tests have their own per-command timeout and share the elapsed budget.
- Explicit package, feature and target selections stay in place. `--all-features` requests one build. The planner uses declared features, target requirements and source hints. When a feature appears in both positive and negative conditions, an early sample can combine up to eight such features. Inspect the commands before running them. Features interact and one combined build cannot substitute for individual checks. The planner does not enumerate all feature combinations, platforms, macro expansions or build-script conditions.
- A failed build or exhausted budget gives exit `2`. Completed builds can still be inspected. If none completed, or the operation was cancelled, the previous report remains. Builds excluded by the plan limit are marked omitted.

## Match your Cargo check

Run from the same directory with the toolchain, package selection, features and targets of the failing build. Read the scope line before interpreting a clean check. A feature shown as available can still be inactive. Cargo does not enable every feature by default.

Use `-p` or `--package`, `--workspace`, `--exclude`, `-F` or `--features`, `--all-features`, `--no-default-features`, `--all-targets`, `--lib`, `--bin`, `--bins`, `--example`, `--examples`, `--test`, `--bench`, `--benches`, `--target`, `--offline`, `--locked` and `--frozen` directly. Pass additional `cargo check` arguments after `--`. BorrowMap handles the manifest, adds `--keep-going` and reserves the build directory and JSON message stream. Do not pass `--target-dir` or `--message-format`.

Use the [stockroom workspace](#follow-a-borrow-across-crates) before repair to try these commands. Each completed analysis replaces your current selection.

| Question | Command |
| --- | --- |
| What does the checkout package see? | `cargo borrowmap -p checkout -F labels` |
| Start in a member from the workspace root | `cargo borrowmap --manifest-path checkout/Cargo.toml -F labels` |
| Check every package and target | `cargo borrowmap --workspace --all-features --all-targets` |
| Omit a member from the initial check | `cargo borrowmap --workspace --exclude worker --all-features` |
| Check one library with defaults disabled | `cargo borrowmap -p stock --no-default-features --lib` |
| Check an installed cross target | `cargo borrowmap -p stock --target wasm32-unknown-unknown` |
| Require a lockfile and cached dependencies | `cargo borrowmap --profile ci --locked --offline` |
| Use Cargo’s frozen mode | `cargo borrowmap --profile ci --frozen` |
| Compile test targets without executing tests | `cargo borrowmap -p checkout -F labels -- --tests` |
| Execute selected tests for candidate edits | `cargo borrowmap --verify-tests -p checkout -F labels` |
| Group findings by package and code | `cargo borrowmap --profile ci --summary` |
| Print one line per issue | `cargo borrowmap --format short -p checkout -F labels` |
| Print the local report path | `cargo borrowmap --html -p checkout -F labels` |

Use `cargo generate-lockfile --offline` first in a fresh dependency-free practice project when trying `--locked` or `--frozen`. Install any cross target first. The target option selects the code being checked. BorrowMap itself runs on the host.

**The position of `--tests` matters.** Before the separator, `cargo borrowmap --tests` is a deprecated alias that **executes tests**. Use `--verify-tests` to request execution explicitly. After the separator, `cargo borrowmap -- --tests` tells Cargo which targets to compile.

For errors that appear only in a release build, use `cargo borrowmap -- --release`. Pick a single example with `cargo borrowmap --example NAME` or a single integration target with `cargo borrowmap --test NAME`. Use `--verify-tests` only if the selected flags and test runner also work with `cargo test`. Some targets require a separate runner.

### All commands

| Task | Command |
| --- | --- |
| Check, choose and save step by step | `cargo borrowmap` |
| Open every detail of a new check | `cargo borrowmap --inspector` |
| Reopen the saved result without running Cargo | `cargo borrowmap show` |
| List results as ordinary text | `cargo borrowmap --plain` |
| Narrow the saved findings | `cargo borrowmap show --filter 'error:E0382'` |
| Open the saved result in a browser | `cargo borrowmap report` |
| Inspect clean code for unnecessary copies | `cargo borrowmap audit` |
| Preview alternative feature builds | `cargo borrowmap audit --matrix --plan` |
| Inspect two fixes without writing | `cargo borrowmap show 1 2` |
| Read a withheld diff and the reason | `cargo borrowmap show r1` |
| Check whether a saved fix still fits | `cargo borrowmap apply --dry-run 1` |
| Apply a fix | Use the printed `cargo borrowmap apply 1 --report ID` with its actual ID |
| Preview the reverse diff | `cargo borrowmap undo --dry-run` |
| Restore the last change | `cargo borrowmap undo` |
| Check retained storage | `cargo borrowmap cache status` or `K` in the terminal |
| Preview cache cleanup | `cargo borrowmap clean --dry-run` |
| Preview removal of all BorrowMap files in the project | `cargo borrowmap clean --all --dry-run` |
| Enable Tab in Zsh or Bash | [Shell completion](#shell-completion) · `cargo borrowmap help completions` |
| Look up a command | `cargo borrowmap help all` or `cargo borrowmap help tests` |

### Terminal and help

In text mode long runs report progress on stderr, including periodic updates in pipes. Short format and JSON omit progress. Set `NO_COLOR=1` to disable terminal colors and links.

Try `cargo borrowmap --format short --offline` inside the original `greeting` project. The terminal prints one line per finding. The beginning of this one is

```text
src/main.rs:8:22: E0382 borrow of moved value: `user`  | Let log_name borrow name as &str
```

Use the path in your editor to jump to line 8, column 22. Read the rest of the line for the trade-off and a suggested command. A review decision may point to a preview. With no patch, look for guidance instead. Never automatically execute a line of output.

Use JSON for program logic. Choose one of `--json`, `--summary` and `--format short`. `--json` cannot be combined with `--open`. For command-specific help run

```sh
cargo help borrowmap
cargo borrowmap help all
cargo borrowmap help check
cargo borrowmap help tui
cargo borrowmap help inspector
cargo borrowmap help filters
cargo borrowmap help report
cargo borrowmap help matrix
cargo borrowmap help tests
cargo borrowmap help profiles
cargo borrowmap help show
cargo borrowmap apply --help
cargo borrowmap undo --help
cargo borrowmap audit --help
cargo borrowmap --version
```

## Use the JSON report

`cargo borrowmap --json --offline` writes one UTF-8 object to stdout on a completed analysis. Read the exit status before parsing. In a shell with `set -e`, handle the expected nonzero status explicitly.

| Exit | Meaning for analysis | What to do |
| --- | --- | --- |
| `0` | The original compiler check passed. Audit findings or failing tests can still exist. | Check `cases` in audit mode. Keep `cargo test` as a separate CI gate. |
| `1` | Ownership findings, possibly alongside other errors. | Inspect both `cases` and `other`. The original code still fails. |
| `2` | Tool error or a partial configuration comparison. | Inspect stderr. A partial matrix emits JSON with `matrix.partial` set. Other errors may have no JSON. |
| `3` | Only other compiler errors were observed. | Inspect `other`. Resolve those errors and try again. |
| `130` | Analysis interrupted. | Check the previous report ID before using saved evidence. |

Direct `show`, `diff`, `report`, `apply` and `undo` commands use `0` for success or `2` for refusal or failure. A successful apply does not mean every diagnostic is gone. Test outcomes are separate from exit status.

The three steps on a terminal use the same numbers for the state you leave behind. `0` means that your code compiles or that you ended with an undo, `1` that a borrow problem is still open, `3` that only other errors are left, `2` that your code could not be checked and `130` that you stopped the check.

### A read-only integration

Run this Python script from a practice project before applying a change. With the generated kit, run `python3 ../inspect_report.py` inside `scores`. It analyzes the saved files, lists each applicable patch once and preserves the analysis exit status. It never requests an edit. It expects Cargo and BorrowMap on `PATH`.

```python
import json
import subprocess
import sys

run = subprocess.run(
    ["cargo", "borrowmap", "--json", "--", "--offline"],
    stdout=subprocess.PIPE,
)
if run.returncode not in (0, 1, 3):
    sys.exit(run.returncode)
report = json.loads(run.stdout)
if report.get("schema") != 4:
    sys.exit("Unsupported BorrowMap report schema")

print("Report", report["report_id"])
seen = set()
for case in report["cases"]:
    print(case.get("code") or case["kind"], case["title"])
    for fix in case["fixes"]:
        n = fix.get("number")
        if not n or fix["check"] != "ok" or fix["tier"] not in ("local", "review"):
            continue
        if n in seen:
            continue
        seen.add(n)
        print(n, fix["tier"], fix["title"], fix["proof"])
        print("  files", ", ".join(fix["modified_files"]))
    if case.get("guidance"):
        print(case["guidance"])
for error in report["other"]:
    print(error["title"])
sys.exit(run.returncode)
```

In `scores`, expect a fresh report ID, then two errors and a single numbered patch.

```text
E0499 cannot borrow `*map` as mutable more than once at a time
1 local Use one map entry for lookup and insertion rustc ok
  files src/main.rs
E0499 cannot borrow `*map` as mutable more than once at a time
```

The script exits `1` because the original project fails. For the feature-enabled workspace, run it from `stockroom` and replace the arguments after `"--"` with `"-p", "checkout", "--features", "labels", "--offline"`.

### Fields worth reading

| Field | How to use it |
| --- | --- |
| `schema`, `version`, `report_id` | Both numeric fields are 4 for this format. Get the CLI version with `--version`. The ID pins one report. |
| `by`, `selection`, `invocation`, `trace` | Inspect the compiler, actual baseline command, package and feature scope, selected options and individual checks with durations. A failed trial in the trace can be an intentional probe. |
| `cases[].pins`, `lens`, `guidance` | Follow the source locations, optional call signature evidence and fallback advice. Locations are one-based. Some compiler messages have no code. |
| `cases[].fixes[]` | Read `number`, `review_id`, `check`, `tier`, `risks` and `dimensions` together. Only a numeric `number` is eligible for `apply`. A compiling fix can be blocked by tests. Unnumbered attempts may be `partial`, `rejected` or `unverified`. |
| `patch_id`, `addresses`, `patch`, `edits` | A shared choice can address several findings. Edit offsets are zero-based, half-open UTF-8 byte ranges. Prefer the CLI’s preview and apply checks over writing bytes yourself. |
| `verified_solo`, `batch`, `remaining_basis` | Distinguish an individual trial from a grouped one. `remaining` may include unchecked baseline errors. `batch_remaining` describes the group. |
| `verified_dependents`, `unchecked_dependents` | Check which affected workspace members had compiler evidence. An absent package is no assurance about it. |
| `tests`, `cases[].fixes[].tests` | Compare `by_kind`, `targets`, `ran`, `exercised` and `skipped` at baseline. For candidates inspect `new_failure_details`, `existing_failure_details`, `errors`, `missing`, `lost_features` and `incomplete`. Test data can be absent or null. |
| `configuration_checks`, `new_warnings` | Look for extra checks under default features and newly visible lints. They can come from code that previously failed to compile. |
| `permission`, `reasons`, `summary_warning` | Per choice. Explain the decision and risk. The live apply gate still checks the local report and input files. |
| `tests_verdict`, `tests_label` | Per choice. Use the verdict code for scripts and show the label to a person. |
| `cases[].impact`, `impact_reason` | Optional audit ranking and its rationale. |
| `matrix.site_attempts` | Number of inspected sites summed across builds. The same site can count more than once. |
| `audit_gaps`, `matrix.rows`, `cases[].matrix_evidence` | Inspect unsuccessful sites, completed builds and per-site observations. Match the fix's `configuration` to the row's `name` to find baseline tests. |
| `application` | A saved report can become read-only after applying, undoing or discarding a recovery record. |

Treat reports as private data. Never execute commands extracted from untrusted JSON or HTML. The supported integration surface for these examples is the CLI and its versioned JSON. The Rust modules implement the command.

## When to fix it yourself

Review the intended behavior first. Passing a compiler check cannot decide which items a loop should visit or which side effects may change order.

### A loop that grows its own input

**`unresolved/src/main.rs`**

```rust,compile_fail,E0502
fn append(rows: &mut Vec<u8>) {
    for &row in rows.iter() {
        if row > 0 {
            rows.push(0);
        }
    }
}

fn main() {
    let mut data = vec![2, 0, 3];
    append(&mut data);
    println!("{data:?}");
}
```

Run `cargo borrowmap`. In this example the tool explains `E0502` and offers **no local fix**. It cannot decide whether newly appended rows should be visited in this pass. If the requirement is one zero for each **original** positive row, replace the function body yourself.

```diff
-    for &row in rows.iter() {
-        if row > 0 {
-            rows.push(0);
-        }
-    }
+    let extra = rows.iter().filter(|&&row| row > 0).count();
+    rows.extend(std::iter::repeat_n(0, extra));
```

Rerun `cargo borrowmap` and `cargo run --quiet --offline`. Expect `[2, 0, 3, 0, 0]`. This manual repair assumes the original rows determine the count. It would be wrong for a queue that must process new entries immediately.

### A compiling change that misses the point

**`mixed/src/main.rs`**

```rust,compile_fail,E0382,E0308
fn main() {
    let note = String::from("Archive");
    drop(note);
    println!("{note}");
}

fn total() -> u32 {
    false
}
```

Here `cargo borrowmap` exits `1` and reports both `E0382` and `E0308`. BorrowMap leaves `drop(note)` intact. Changing it to `drop(&note)` would leave the string alive. For a lock guard the same mistake can deadlock the next attempt to acquire that lock. Save any needed value before releasing the guard.

If the intention is to print and let the string be destroyed at the end of the function, delete the explicit `drop(note);` yourself. Rerun BorrowMap. It should now exit `3` because `total` still returns a boolean. Decide what number `total` should return, fix that separately and check again. A repair can remove its target and still leave a broken program.

## Manage disk use

Press `K` to inspect this workspace. Press `c` to preview cleanup, then `y` to confirm or `Esc` to cancel. The same operations work without a full-screen terminal.

```sh
cargo borrowmap cache status
cargo borrowmap clean --dry-run
cargo borrowmap clean
```

Ordinary cleanup removes only the verified trial copy at `target/borrowmap/scratch`. Your normal build, sources, reports, HTML, saved views and undo record stay in place. The next check may need to rebuild dependencies. If BorrowMap cannot verify the tree or another command holds the lock, it refuses cleanup. Run at the workspace root or pass `--manifest-path path/to/Cargo.toml`.

The default keeps up to **256 MiB of scratch per workspace**. Try `cargo borrowmap audit --cache-mib 512` to favor reuse. Use `cargo borrowmap --low-storage` to remove the previous trial copy, turn off incremental compilation for trials and keep no scratch after the run. Zero MiB has the same effect. Set `BORROWMAP_CACHE_MIB` for a persistent shell preference. A command-line limit takes precedence.

The budget applies after a run. Builds and tests may temporarily need more space. BorrowMap warns below 512 MiB of free space when measurable. Reported sizes count logical file bytes once, excluding directory overhead, normal Cargo artifacts, reports and saved state. Compression and open files can change the space the OS actually releases.

A forced process kill can leave temporary files. Inspect them again with `K` or `cache status`. If a moved or older workspace has an unverified cache, stop builds and inspect the directory yourself. Keep anything you need before moving the old `scratch` directory aside. Avoid `cargo clean` if you want to keep recovery data.

### Remove BorrowMap files from the project

Use this when you are finished with the saved report. Quit BorrowMap and other runs in this workspace first.

```sh
cargo borrowmap clean --all --dry-run
cargo borrowmap clean --all
```

Inspect the preview before the second command. Full cleanup removes verified files under `target/borrowmap/`, including reports, HTML, scratch and locks. It removes an empty `target/` only when BorrowMap recorded creating it. Your source edits, other builds, global Cargo caches, saved views and remembered prompts stay in place.

**If an undo record exists, cleanup stops.** Use `cargo borrowmap undo --dry-run` to inspect it. To reverse the change run `cargo borrowmap undo` before cleanup. To keep the change and permanently discard recovery, explicitly run `cargo borrowmap clean --all --forget-undo`.

A busy workspace, an unknown file, an unsafe link, a modified report or missing proof of ownership can prevent removal. Inspect the named leftovers and keep anything you need. A second run on a clean project reports zero bytes.

## Limits and local data

- **Scope.** BorrowMap reads saved files in a Cargo workspace. It does not see unsaved buffers, accept a loose Rust snippet or draw a complete lifetime graph. A clean run means the selected targets passed that check. Try other features, platforms and downstream clients separately.
- **Search.** It uses structured rustc diagnostics and targeted source transformations. It tries up to six candidates per finding. Independent edits can share a batch of up to 32. For blocked consumers, a joint attempt can combine 2 to 16 independent functions and at most 16 edits. It does not search all combinations. Macros, generated code, complex trait bounds, conditional compilation and dependencies outside the workspace can limit the evidence or leave only guidance.
- **Behavior.** A trial does not prove equivalent output, lock order, drop order, API compatibility, zero allocation or the cheapest repair. Rustc warnings can survive. BorrowMap blocks specific hazards such as a new `dropping_references` lint. It protects explicit `drop` and `forget` calls and checks for known guard types in move diagnostics. A helper can take a lock guard by value and release it as it returns. Borrowing the guard instead could leave the lock held. When available, inspect the alternative that saves a scalar before the transfer. Arbitrary destructors, aliases and methods with side effects can escape these checks. Test coverage is only as good as the selected tests. Use your normal checks, Clippy, tests and review.
- **Disk and time.** Cargo may fetch or build dependencies and update its normal cache. A locked check can reuse an existing ordinary build directory when eligible. Fresh builds and low-storage trials use private scratch. On eligible builds BorrowMap copies selected registry build products into its private cache. Cargo can still rebuild them. Analysis of failures can require many compiler calls and extra disk space. Source access for an edit is limited to regular workspace Rust files up to 2 MiB. The source mirror has a 512 MiB budget, separate from compiler outputs. Audit limits unique source data to 128 MiB. Saved reports over 64 MiB cannot be previewed or applied.
- **Privacy.** BorrowMap has no account, upload service or telemetry. `--offline` restricts Cargo dependency access. Build scripts, macros and tests can still access the network. The HTML works offline with JavaScript enabled. `target/borrowmap/` can contain paths, source, tests, patches and whole files in `scratch/`. Keep it out of version control and public CI artifacts.
- **Writing files.** The CLI checks a separate local receipt plus recorded inputs such as Rust files, manifests, Cargo locks and configuration. It cannot detect every new file, environment variable or external change. It refuses linked edit paths through symlinks. Replacing a hardlinked file by name leaves its other names pointing to the previous contents. Replacement is atomic per file. A crash or concurrent edit can interrupt a multi-file update. Stop simultaneous saves and keep a backup.

## Troubleshooting

| Symptom | Next step |
| --- | --- |
| I prefer plain text or use a screen reader | Run `cargo borrowmap --plain` or `cargo borrowmap show --plain`. Set `BORROWMAP_UI=plain` in your shell for future sessions. |
| I miss the screen with two panes | Press `?` and then `I`, start with `--inspector`, or set `BORROWMAP_UI=inspector` to always get it. |
| I can't select text with the mouse | Hold Shift while you select, or Option on a Mac. `BORROWMAP_MOUSE=0` turns clicks off for good. |
| No full-screen interface appears | Try `--tui` in a real terminal with no pipe, no CI flag and no explicit format. In Git Bash try a Windows Terminal profile if terminal detection fails. |
| I only see part of the patch | Scroll with `↓`. In the Inspector, press `p` then `z` to maximize. If you scrolled sideways, `w` restores wrapping. `Esc` restores the layout. |
| My HTML page disappeared | Run `cargo borrowmap report --open` to export the latest result again. Use `--html` on the original check to generate a page each time. |
| I cannot find a finding in the Inspector | Clear the filter with `Esc`, inspect the selected scope with `i` and check unconfirmed audit sites with `G`. |
| `no such command: borrowmap` | Confirm `cargo-borrowmap` is on `PATH`. Check the Cargo installation directory, typically `$HOME/.cargo/bin` or `%USERPROFILE%\.cargo\bin`. |
| I see no error in a broken project | Save all files. Match the directory, Rust toolchain, target, features and package selection. Inspect the actual command in `by.check`. |
| No patch or no number | Read the guidance, trial failures and test result. Edit the owning file or generator if the reported location cannot be changed. |
| A number was valid a moment ago | Every completed analysis, including `--json` or `audit`, replaces the selection. Rerun and use the fresh, pinned command. |
| Apply or preview is unavailable | Check that the local state directory is writable and outside the workspace. It uses `$XDG_STATE_HOME/borrowmap` or a platform fallback such as `$HOME/.local/state/borrowmap` or `%LOCALAPPDATA%\borrowmap`. |
| A dependency or cross target is missing | First make the corresponding Cargo command work. Populate the cache before using `--offline`. |
| No browser on this machine | A launcher failure leaves the analysis status intact. Use `--html` to locate the snapshot or stay in the terminal with `show`. Open only reports from trusted sources. |
| I need to clear cached analysis | Preview `cargo borrowmap clean --dry-run`, then use `cargo borrowmap clean`. Removing all of `target/borrowmap` also loses the saved preview and undo. |
| `cargo run` needs a binary | Library workspaces such as stockroom use `cargo test --workspace`. For a project with a binary, select it with `cargo run -p PACKAGE --bin NAME`. |
| Undo refuses a later edit | Check `target/borrowmap/last-apply.patch`, then use an editor or version control to reverse just the lines you intend to change. |

## License

BorrowMap is available under either the Apache License 2.0 or the MIT license, at your option. Both texts are in the package as `LICENSE-APACHE` and `LICENSE-MIT`.
