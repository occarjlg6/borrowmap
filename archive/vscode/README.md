# BorrowMap for VS Code

Follow a borrow across crates, inspect a failing test or compare edits without leaving the editor. This extension uses your local Cargo workspace and the same view as the offline BorrowMap report.

## Install

1. Install Rust and run `cargo install --locked --path cli` from the BorrowMap directory. Make sure `cargo-borrowmap --version` works on the extension host’s PATH. Restart the editor if it was open while PATH changed.
2. Install the VSIX using **Extensions → Install from VSIX**. Use desktop VS Code 1.90 or later with a trusted folder containing a Cargo workspace. If you use Remote Development, the extension and the command run on the workspace host.
3. For quick fixes and the signature hint, use a Rust language server that supplies diagnostics and definitions, such as rust-analyzer. The case view also works without a language server.

## Inspect

- Run **BorrowMap: Open the Case View** from the Command Palette, or select the status count. Hover a function call to see which parameters are tied to the return lifetime in its signature. An ambiguous signature gets no hint. This is a syntactic hint based on Rust’s [lifetime elision rules](https://doc.rust-lang.org/reference/lifetime-elision.html). It cannot tell which argument reaches a particular run.
- On a Rust ownership diagnostic, choose **Explain this borrow** or **Compare fixes** in Quick Fix. The editor keeps focus. Select a step’s **Open** button to go to its source. Move the editor cursor to a marked line to select the corresponding step in the panel.
- The extension reads the workspace metadata on request. **Check only** runs a local workspace check. **Check, compare and test** also runs the lab on scratch copies under `target/borrowmap`. Only check trusted projects. Cargo can run build scripts, procedural macros and tests with your account’s permissions. The command uses Cargo’s offline mode. Project code can still access the network. You can decline before the check begins. Once started, the editor waits for the command to finish and clean up its scratch copies.
- Checks use saved files. To compare your unsaved Rust edits against the saved baseline, use **Compare Fixes**. The editor passes those edits directly to the local command as another candidate. Preview compares against the saved source. A candidate already in the editor cannot be applied twice. Review it, save and check again.
- Place the cursor on a `.clone()` call and run **BorrowMap: Why Is This Clone Here?**. The command checks a copy without the call. It also recognizes `Rc::clone(&name)`, `Arc::clone(&name)` and `Clone::clone(&name)`. A successful trial only means the changed code compiles. It may still change object identity, side effects or behavior.
- **Preview** opens a diff. **Apply** asks before making an editor edit and rejects a changed source snapshot. It does not call save. Your own Auto Save setting still applies. Review the changed files, save and select **Check again** to verify. Use **Undo edit** or **BorrowMap: Undo Last BorrowMap Edit** to restore unchanged edited buffers. Undo refuses to overwrite later changes. The special undo is kept only for the last edit in the current workspace session. VS Code’s ordinary edit history still works.

A compiler error can prevent further diagnostics from appearing. Passing a scratch check does not establish that the edited program behaves as intended. A failed or skipped test run cannot establish correctness either.

## Build and test

In the root of the site repository first run `npm ci`. In this directory run `npm test` and `npm run build`. The build bundles the Rust grammar and the shared CLI view. Open this folder as an extension development project, or package it with `npx --yes @vscode/vsce@3.6.1 package --no-dependencies --allow-missing-repository --skip-license`. The package does not include Rust binaries.

For the extension-host smoke test, open a disposable copy of `../cli/fixtures/store-workspace` using the following command from this directory. The test supplies a definition and diagnostic in the actual host, checks the actions and hover, and verifies that the panel stays closed.

```sh
code --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/tests/host.cjs" \
  --user-data-dir="$(mktemp -d)" --disable-extensions /path/to/store-workspace
```

The optional Linux panel check needs Playwright and a headless-compatible Electron build. First build the local CLI with `cargo build --locked --manifest-path ../cli/Cargo.toml`, then build the extension. Run `node tests/panel.cjs /absolute/path/to/codium` using the desktop executable. It uses a fresh profile and a disposable copy of the bundled Rust fixture. It accepts the test workspace prompt, runs Cargo, opens the cross-crate definition, applies an edit to a VS Code buffer and undoes it.
