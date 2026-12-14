# Local data and trust

This repository is a private preview. If a change could damage a checkout or expose private data, stop using that build, keep a local copy of the affected files and tell the maintainer privately. Use an anonymized minimal reproduction, the BorrowMap commit, OS, toolchain and command. Do not post source, reports, tokens or local paths in public issues. Only the current private branch receives fixes.

## What runs

Use BorrowMap only in a checkout you trust to build. It invokes your Cargo, rustc and Git, reads your Cargo configuration and runs build scripts and procedural macros as your user. Cargo may fetch dependencies. Use `--offline` when the necessary dependencies are cached. `--verify-tests` executes project tests, potentially several times. Tests can contact external services or alter state outside the project. A private copy of a workspace provides file isolation for proposed edits. It supplies **no execution sandbox**.

BorrowMap has no account, upload service or telemetry. Its HTML is a self-contained snapshot. It uses inline JavaScript and CSS with a policy that blocks external resources, network requests and forms. A user action can copy a command to the clipboard. Review the command in your terminal before executing it. Open only reports you trust. Never execute strings from diagnostic text or an imported snapshot.

## What stays on disk

| Location | Data and lifetime |
| --- | --- |
| `target/borrowmap/latest.json` and `index.html` | Local paths, command flags, diagnostics, snippets, diffs, hashes and possibly test names or errors. Replaced on the next completed analysis. |
| `target/borrowmap/scratch/` | May contain **whole files**, including non-Rust assets. Cargo outputs and private trial workspaces can survive across runs. Temporary dependency copies normally disappear when the command exits. |
| `target/borrowmap/workspace.lock` | Serializes cooperating BorrowMap commands in this checkout. Other programs can still edit the project. |
| `$XDG_STATE_HOME/borrowmap/` | A file named by a digest of the absolute workspace path, containing a `v4:` prefix followed by the latest report’s SHA-256. The fallback is `$HOME/.local/state/borrowmap/` or `%LOCALAPPDATA%/borrowmap/` on Windows. The directory must be outside the workspace. |

Keep `target/` out of version control and CI uploads. Do not publish or sync reports as static assets. After stopping all runs you can discard the workspace’s `target/borrowmap/` directory. Removing a local receipt disables application until a new analysis. Protect the checkout, build output and state directory with normal OS permissions. The receipt detects an edited or mismatched report. Anyone who controls your account could replace both the data and the receipt.

[Cache maintenance](cli/src/cache.rs) may remove unfinished `dep-graph.part.bin` files in BorrowMap’s own trial targets. It requires the known debug directory layout and exclusive access to the Cargo and incremental session locks. Busy, linked and unfamiliar directories are skipped. This cleanup leaves the developer’s build tree and completed incremental graphs alone. Other cache files may accumulate.

## Boundaries of a checked patch

- The baseline may run `cargo check --locked` on your workspace. Cargo writes ordinary build products. Unlocked builds and workspace build scripts or procedural macros use the scratch path. Trial edits always target private files. Relative paths outside the workspace, generated inputs and unusual Cargo target layouts can limit what the mirror reproduces.
- The [mirror](cli/src/workspace.rs) caps copied source and assets at 512 MiB, prioritizes Cargo-declared paths, skips common unrelated caches and refuses linked inputs. Temporary registry copies have a separate 512 MiB budget. Compiler outputs can be larger. A plain hardlinked source is replaced by name, leaving other aliases with their old bytes. A symlink or junction in an edit path is refused.
- The [apply path](cli/src/apply.rs) rechecks the local receipt, source byte ranges and the recorded hashes of Rust files, manifests, locks and project configuration. A pinned `--report` also checks the run ID. There is a 64 MiB limit on reading a saved report for preview or apply. The snapshot cannot account for every environment variable, newly created file, external dependency, toolchain change, generated asset or unsaved buffer.
- Keep a recoverable working tree. Pause concurrent saves and builds when applying. Files are staged and renamed individually. Rollback attempts to restore earlier files if a later commit fails and their contents still match. A crash, filesystem failure or simultaneous edit can leave a partial change. Review `git diff` and run the original checks after every apply.
- The compiler can establish that a diagnostic disappeared in a specific invocation. Only relevant tests and review can establish whether business behavior, synchronization, performance and external API contracts remain acceptable. See the [verification model](docs/Protocol.md).
