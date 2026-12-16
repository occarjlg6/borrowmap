# BorrowMap release backlog

**Current stage · Private preview (0.4.0)**
Use this file to track proposed improvements before a public release. Keep each item's ID stable as the idea evolves. Record the user impact, evidence, recommended severity, proposed change and how to verify it.

| Severity | Recommendation |
| --- | --- |
| Critical | Block public release until resolved. |
| High | Address before public release. A workaround exists but creates substantial friction or risk. |
| Medium | Schedule for the preview if practical. A reasonable workaround exists. |
| Low | Revisit after launch or when demand grows. |

## BM-001 · Install BorrowMap without compiling it from source

**Open · High · Recommended before public release**

**What happened.** A Windows user ran `cargo install --locked --path ./cli` and hit `error calling dlltool 'dlltool.exe': program not found` while compiling Windows dependencies. This is consistent with a GNU target missing a required tool on `PATH`. The active target was never confirmed.

**Why High.** The user could not reach the first report. Asking developers to change a working Rust setup just to try BorrowMap risks losing them at installation. A source build with the required tools is a workaround. We have one report so far and no estimate of how often this occurs.

**Proposed change.** Start with Windows x64, then cover macOS and Linux. Use GitHub Actions to build versioned binaries from the locked dependencies. During private preview, test them as private workflow artifacts. Once a release is approved, distribute the verified archives and SHA-256 checksums through GitHub Releases. Keep [installation from source](cli/README.md#install) available.

Prebuilt binaries remove the need to compile BorrowMap itself. Analyzing a project still requires Cargo, Rust and any build tools that project needs.

### Acceptance checks

- [ ] Document supported OS and CPU combinations. Package `cargo-borrowmap.exe` on Windows and `cargo-borrowmap` on macOS and Linux.
- [ ] Document download, checksum verification, user-level installation, upgrade and removal. Include Git Bash and PowerShell commands and guidance for the Windows `dlltool.exe` error.
- [ ] On Windows with Cargo available and `dlltool.exe` absent from `PATH`, install the archive and run `cargo borrowmap --version` and `cargo help borrowmap` without changing the default Rust toolchain.
- [ ] On each supported platform, verify the downloaded archive and run it outside the source checkout. In a working Rust environment, reproduce `E0382` in [greeting](cli/README.md#repair-a-moved-string), apply the borrowing fix, run the program and undo the edit.

## BM-002 · Offer package manager installs

**Proposed · Low · Revisit after BM-001**

Once the archives and update process are reliable, assess demand for WinGet, Scoop and Homebrew. Verified downloads would cover the immediate installation need. Each additional channel needs ongoing maintenance.

- [ ] For each adopted channel, verify that install, upgrade and removal work on a clean machine and that Cargo finds the expected version.

## BM-003 · Make terminal warnings clear without opening the guide

**Open · Medium** — Keep results easy to scan. When a fix needs review, use one short line to explain what could change. Put details in `show` and define the status labels in CLI help.

- [ ] In [greeting](cli/README.md#repair-a-moved-string), a user can tell from the terminal alone that fix 3 compiles but prints “done” before “logging”.

## BM-004 · Make terminal review interactive

**Open · High · Recommended before public release**

Use Lazygit as the interaction reference for an optional Ratatui view. Moving through findings and fixes should update the source, diff and test results together. Highlight the focused pane, show relevant shortcuts and let `Esc` return to the previous view.

- [ ] In `greeting`, use the keyboard to compare fixes, see why execution order matters and distinguish zero tests run from passing tests. Preserve plain text and JSON for scripts and CI.

## BM-005 · Open the saved report in the default browser

**Open · Medium**

In VS Code, Cmd-clicking the HTML path can open the report as source. Make `cargo borrowmap report` open the latest saved report directly in the system default browser. Keep `--open` for fresh analysis.

- [ ] From VS Code and Terminal, reopen the same report without rerunning checks or tests. If opening fails, print the path. If no report exists, suggest `cargo borrowmap --open`.
- [ ] For a misplaced `--report`, explain how to open the report and how to pin a fix with `--report ID`. Never suggest the rejected argument back to the user.

## BM-006 · Set up borrowmap.sh on Cloudflare

**Open · High · Recommended before public release**

`borrowmap.sh` is registered with Cloudflare. Give users one place to install BorrowMap without compiling it locally. Keep preview builds private until release.

- [ ] Configure hosting, DNS and HTTPS. Verify that `https://borrowmap.sh` loads and `www` redirects to it.
- [ ] Publish installation instructions at `/install` with links to the docs, Cargo instructions and verified binary downloads from BM-001.
- [ ] Serve inspectable `/install.sh` and `/install.ps1` scripts. Detect the OS and architecture, verify each download before installing, and test `cargo borrowmap --version` on clean macOS, Linux and Windows machines.

## BM-007 · Evaluate `clap` for the CLI

**Proposed · Medium**

BorrowMap defines argument parsing and help separately, which makes it easy for them to drift as commands grow. Explore using `clap` for parsing, validation and help, and `clap_complete` for Tab suggestions. Shell integration is still needed for `cargo borrowmap un` to complete to `undo`.

- [ ] Weigh clearer errors and simpler maintenance against build time and binary size. Preserve existing commands, Cargo flag forwarding after `--`, exit codes and scripts.

## BM-008 · Allow verified signature edits from `audit`

**Proposed · High · Recommended before public release**

In `serde_json`, changing the private method `f64_from_parts` from `&mut self` to `&self` compiled and 244 tests passed before and after the edit. BorrowMap still showed “Review only · r1” and “0 applicable”, leaving the developer to reproduce the patch manually.

- [ ] For private signatures, offer a numbered fix with a “Read first” warning when compilation and test verification pass. Support dry run, apply and undo. Require explicit confirmation for public API changes and warn about downstream callers outside the workspace.
- [ ] Block application on new test failures. Keep incomplete verification review-only. In the CLI and HTML report, explain the reason and the next step. Offer **Copy apply command** when eligible.
- [ ] Test a feature-gated method like `f64_from_parts` with and without `float_roundtrip`. Show which configurations were checked.
