# Private installation kit

This directory prepares **local** installers and a static Cloudflare Pages site. It has no deploy step. The private workflow builds archives. It never uploads a website, changes DNS or creates a release.

## Check a build

Use Python 3.11+ in a trusted checkout. Start with the [private native archive](../docs/Private-preview.md). Use the inner ZIP and the SHA-256 printed by its trusted job, independently of the files you downloaded. Verify the commit of the workflow run. A checksum alone cannot authenticate its source.

```sh
python3 -B -m unittest discover -s distribution
python3 -B distribution/prepare.py --out /tmp/borrowmap-site \
  --artifact "$ZIP=$EXPECTED_SHA256"
```

Choose a **new** output directory. Repeat `--artifact` for more hosts from that same commit. The generator defaults to the current checkout's revision. To verify an earlier build of the same version, supply its full expected `--commit`. It validates the archive, revision, host, version, build label, executable digest and required notice files. It writes only the static page, scripts, stylesheet and Pages rules. An unsupported or unverified host stops before installation. Private scripts require a local ZIP and contain no download URL.

Review the generated script. For Linux with glibc or macOS run `sh /tmp/borrowmap-site/install.sh --archive "$ZIP"`. For Windows x64, choose a new output directory such as `$HOME\bm-site`, then use PowerShell 7 from that directory.

```powershell
.\install.ps1 -Archive $Zip
```

The version directory goes under `~/.local/borrowmap` or `%LOCALAPPDATA%\BorrowMap`. The scripts print the path to add to your user PATH. Neither script edits your profile, changes your toolchain or overwrites an existing version. Run `cargo borrowmap --version` and `cargo help borrowmap` from outside this checkout. To upgrade, install the new version and switch the PATH entry. To roll back, restore the previous entry. To remove an archive install, remove its PATH entry, then delete just that version's directory. Keep the ZIP for its guide and third-party notices.

The Apple build includes four crates from the objc2 workspace. Their crate archives omit the [upstream license](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md). The [packaging check](../.github/scripts/preview.py) pins each package version and source revision, includes the original workspace notice and supplies the MIT terms for the selected license. Review the upstream Apple SDK caveat before public distribution. A changed dependency with missing notices stops packaging until reviewed.

The private packaging job runs the native installer against a changed ZIP, a valid ZIP and an existing destination inside a temporary directory. It then verifies Cargo discovery, repair, the repaired program's output, undo and cleanup. The Windows test removes paths containing `dlltool.exe` before installation and use. The normal project's build still needs a working toolchain.

## Release checklist for the owner

- Keep previews private. Confirm distribution rights, signing, native compatibility, host requirements and authenticated, immutable download URLs before making anything public. No license or publishing permission is implied here.
- The release branch of the generator is exercised with inert fixtures only. It requires separately reviewed archives marked `release` in BUILD.txt for Windows x64 MSVC, macOS Apple Silicon and Linux x86-64 glibc. A preview ZIP cannot satisfy `--release`. Recheck every download against its trusted build log. Inspect the scripts and test in fresh user accounts. Check the versioned link to every binary, the source install, docs and notices before launch.
- After approval, use a dedicated Cloudflare Pages project with the generated directory as the static output. Attach both custom domains to Pages, verify DNS and certificate issuance, enforce HTTPS, and check the `www` redirect preserves paths. Pages serves `install.html` at `/install`. Check the CSP, MIME and no-store headers on both scripts. Do not cache installer scripts behind a separate cache rule. Verify downloads on all hosts again. Keep the previous verified site deployment for rollback.
- Begin with one archive per supported host. Consider WinGet and Scoop for Windows and a Homebrew tap for macOS/Linux only after download and upgrade behavior is proven. Reuse the public, versioned HTTPS ZIPs, immutable digests and notices. A portable manifest or formula must expose `cargo-borrowmap`, avoid changing Rust tooling, and pass clean install, upgrade, PATH precedence, rollback and removal tests. No channel has been adopted.
