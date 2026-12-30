# Installing the private preview

This page applies while the repository is private. In a public repository the workflow does not save these archives, and the [README](../README.md#install-and-try-it) has all that is needed.

**The supported way to try the latest code is a private [Git clone and local install](../README.md#install-and-try-it).** This works without an artifact link. You need repository access and a working Rust toolchain. BorrowMap installs for your user account. Your project does not need to declare a dependency.

```sh
git clone https://github.com/occarjlg6/borrowmap.git
cd borrowmap
cargo install --locked --path cli
cargo borrowmap --version
cargo help borrowmap
```

The commands above use the default branch. To try an unmerged change, clone with `--branch` and the branch name from the pull request. To upgrade an existing checkout, first save any local work, switch to the branch you want, run `git pull --ff-only` and repeat the install. Use `cargo uninstall cargo-borrowmap` to remove the Cargo-managed installation. This does not delete your projects or their saved reports.

## Using a private native archive when available

Use this route if building BorrowMap itself fails, for example if GNU Rust on Windows cannot find `dlltool.exe`. The executable skips compiling BorrowMap's dependencies. **Your project's usual Rust, Cargo, linker, SDK and external build tools are still required.**

A collaborator with repository access can check the **Actions → Check BorrowMap** page for a successful manual run on the intended commit. Download only a matching native preview artifact from this private repository. If none is available or the link has expired, use the Git path above. There is no public binary download in this preview.

| Host to look for | Archive suffix | Validation during development |
| --- | --- | --- |
| Linux x86-64 with glibc | `x86_64-unknown-linux-gnu.zip` | [Native install, repair and undo](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081503) |
| Apple Silicon macOS | `aarch64-apple-darwin.zip` | [Native install, repair and undo](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081356) |
| Windows x64 | `x86_64-pc-windows-msvc.zip` | [Native install, repair and undo without `dlltool.exe` on `PATH`](https://github.com/occarjlg6/borrowmap/actions/runs/50181143979/job/154754081312) |

The archive name follows the runner's actual Rust host, including architecture. Check it against `rustc -vV`. A Windows MSVC-built executable can drive Cargo for a GNU project on the same CPU. This does not supply any tools missing from the project's GNU build. Other hosts should use the source install until tested. The files are private test builds without platform signing or notarization. Respect any operating-system security warning.

**Verify before installing.** Extract the outer Actions download into its own empty directory. It should leave one `cargo-borrowmap-VERSION-HOST.zip` and a `SHA256SUMS` file. Compare the checksum to the one in the job log for the expected commit. A checksum from the same download detects corruption but cannot authenticate an untrusted source. Stop if the repository, run, digest, host or commit differs.

### macOS and Linux

From that directory, check and unpack the inner ZIP. Use a new destination for each build.

```sh
shasum -a 256 -c SHA256SUMS
unzip -q cargo-borrowmap-*.zip -d preview
cat preview/BUILD.txt
```

On Linux `sha256sum -c SHA256SUMS` also works. Check that the hash verification said `OK` and that `BUILD.txt` lists the expected commit. Then install to a separate folder and try it in this shell.

```sh
install -d "$HOME/.local/borrowmap-preview/0.5.0/bin"
install -m 755 preview/cargo-borrowmap "$HOME/.local/borrowmap-preview/0.5.0/bin/"
export PATH="$HOME/.local/borrowmap-preview/0.5.0/bin:$PATH"
command -v cargo-borrowmap
cargo borrowmap --version
cargo help borrowmap
```

### Windows PowerShell

From the directory with the inner ZIP, verify and inspect it.

```powershell
$archives = @(Get-ChildItem -File 'cargo-borrowmap-*-x86_64-pc-windows-msvc.zip')
if ($archives.Count -ne 1) { throw 'Expected one Windows x64 archive' }
$archive = $archives[0]
$expected = ((Get-Content -Raw .\SHA256SUMS).Trim() -split '\s+', 2)
if ($expected[1] -ne $archive.Name) { throw 'Unexpected archive name' }
if ((Get-FileHash $archive.FullName -Algorithm SHA256).Hash -ne $expected[0]) {
    throw 'Checksum mismatch'
}
Expand-Archive -LiteralPath $archive.FullName -DestinationPath .\preview
Get-Content .\preview\BUILD.txt
```

After checking the commit and host, install to an isolated user directory for this session.

```powershell
$bin = Join-Path $HOME '.local\borrowmap-preview\0.5.0\bin'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
Copy-Item .\preview\cargo-borrowmap.exe $bin
$env:Path = "$bin;$env:Path"
Get-Command cargo-borrowmap
cargo borrowmap --version
cargo help borrowmap
```

### Windows Git Bash

Git Bash can use the same Windows executable. Use the system archive extractor if `unzip` is unavailable, or open PowerShell for the steps above.

```sh
sha256sum -c SHA256SUMS
unzip -q cargo-borrowmap-*-x86_64-pc-windows-msvc.zip -d preview
cat preview/BUILD.txt
```

After verifying the checksum and commit, install in your own folder.

```sh
mkdir -p "$HOME/.local/borrowmap-preview/0.5.0/bin"
cp preview/cargo-borrowmap.exe "$HOME/.local/borrowmap-preview/0.5.0/bin/"
export PATH="$HOME/.local/borrowmap-preview/0.5.0/bin:$PATH"
command -v cargo-borrowmap
cargo borrowmap --version
cargo help borrowmap
```

If a terminal cannot provide interactive control, `cargo borrowmap --plain` still works. Try a Windows Terminal profile for full-screen review.

## Optional scripted installation

The [offline installer kit](../distribution/README.md) generates inspectable shell and PowerShell scripts for a verified native ZIP. It requires a matching revision and the checksum from the trusted build log. A private installer accepts a local archive only. It checks both the archive and executable, verifies the version, installs in a new revision-specific user directory and prints the PATH entry. Keep the ZIP for its guide and notices. No public install endpoint is active.

## Which version did Cargo run?

The expected output is `cargo-borrowmap 0.5.0`. Check the executable path above before testing. If a different version shadows this one, inspect `type -a cargo-borrowmap` in Bash or Zsh, or `Get-Command cargo-borrowmap -All` in PowerShell. You can run the full executable path directly from a project. The command accepts its flags with or without Cargo's leading `borrowmap` argument.

The temporary `PATH` change ends when you close the shell. To keep it, add only your verified bin directory to your user path. For the next upgrade, install into a fresh directory and change the path after checking the version. To roll back, point it at your previous executable. To remove an archive install, remove its path entry and delete only its dedicated installation folder. Keep the ZIP, build information and notices together for reference. Run a fresh analysis after switching versions.

[Start with the keyboard walkthrough](Terminal.md) · [Read how checks and undo work](../cli/README.md#undo-an-apply) · [Understand local data](../SECURITY.md)
