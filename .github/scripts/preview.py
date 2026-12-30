"""Build and exercise a private native ZIP. No publishing or installation on the host."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

REPO = Path(__file__).resolve().parents[2]
CLI = REPO / "cli"
NAME = "cargo-borrowmap" + (".exe" if os.name == "nt" else "")

# These Apple crates inherit the workspace license, which cargo package
# excludes from their individual archives. All four upstream LICENSE.md
# files at the reviewed revisions have Git blob 540ae4c81adb5f64a9f61e222b688880da24300e.
OBJC2 = {
    "block2-0.6.2": "b4167b582b2f75f9a1be75495c41b765344fd03c",
    "dispatch2-0.3.1": "8852b424193ca41602281b3d7540d7c8ed51e49a",
    "objc2-0.6.5": "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df",
    "objc2-encode-4.1.0": "8d214f5477365ffcbcbb7de058c86ed9a518efb7",
}


def run(*args, cwd=REPO, env=None, status=0):
    proc = subprocess.run(args, cwd=cwd, capture_output=True, env=env, timeout=120)
    if proc.returncode != status:
        raise RuntimeError(f"{args[0]} returned {proc.returncode}\n{proc.stderr.decode(errors='replace')}")
    return proc.stdout.decode().strip()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def workspace_notice(archive, p, key, root):
    rev = OBJC2.get(key)
    if (not rev or p["repository"] != "https://github.com/madsmtm/objc2"
            or p["license"] not in ("MIT", "Zlib OR Apache-2.0 OR MIT")
            or json.loads((root / ".cargo_vcs_info.json").read_bytes())["git"]["sha1"] != rev):
        raise RuntimeError(f"Review missing dependency notice for {key}")
    folder = REPO / "distribution/notices"
    original = (folder / "objc2-LICENSE.md").read_text("utf-8")
    if hashlib.sha256(original.encode()).hexdigest() != "7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54":
        raise RuntimeError("Review changed objc2 workspace license")
    prefix = f"notices/{key}/"
    archive.writestr(prefix + "LICENSE.md", original)
    archive.write(folder / "objc2-MIT.txt", prefix + "LICENSE-MIT.txt")
    archive.writestr(prefix + "SOURCE.txt", f"{p['repository']}/blob/{rev}/LICENSE.md\n"
                     f"Package authors: {', '.join(p['authors'])}\nMIT option selected.\n")


def notices(archive, host):
    meta = json.loads(run("cargo", "metadata", "--format-version=1", "--locked", "--offline",
                          "--filter-platform", host, cwd=CLI))
    summary = ["Build dependencies and third-party notices", ""]
    for p in sorted(meta["packages"], key=lambda p: p["id"]):
        if p["name"] == "cargo-borrowmap":
            continue
        if not p["source"] or not p["source"].startswith("registry+"):
            raise RuntimeError(f"Review notices for {p['name']}")
        root = Path(p["manifest_path"]).parent
        sources = [f for f in root.iterdir() if f.is_file() and not f.is_symlink()
                   and f.name.lower().startswith(("license", "copying", "copyright", "notice"))]
        key = p["name"] + "-" + p["version"]
        if not sources:
            workspace_notice(archive, p, key, root)
        summary.append(f"{key} · {p['license']}")
        for f in sorted(sources):
            archive.write(f, f"notices/{key}/{f.name}")
    archive.writestr("notices/DEPENDENCIES.txt", "\n".join(summary) + "\n")


def install(archive, tmp, checksum, version, rev):
    """Run the actual OS script with an isolated home, including its refusal paths."""
    kit = tmp / "site"
    run(sys.executable, "-B", REPO / "distribution/prepare.py", "--out", kit,
        "--artifact", f"{archive}={checksum}", "--commit", rev)
    home = tmp / "home"
    home.mkdir()
    env = dict(os.environ, HOME=str(home), TMPDIR=str(tmp), TEMP=str(tmp), TMP=str(tmp))
    if os.name == "nt":
        root = home / "BorrowMap"
        command = ["pwsh", "-NoProfile", "-File", kit / "install.ps1", "-InstallRoot", root, "-Archive"]
        env["PATH"] = os.pathsep.join(p for p in env["PATH"].split(os.pathsep)
                                      if not (Path(p) / "dlltool.exe").exists())
    else:
        root = home / ".local/borrowmap"
        command = ["sh", kit / "install.sh", "--archive"]
    invalid = tmp / archive.name
    invalid.write_bytes(archive.read_bytes() + b"changed")
    run(*command, invalid, cwd=tmp, env=env, status=1)
    if root.exists():
        raise RuntimeError("Installer touched the destination before rejecting changed bytes")
    run(*command, archive, cwd=tmp, env=env)
    directory = root / f"{version}-{rev[:12]}" / "bin"
    sentinel = directory / NAME
    before = sentinel.stat().st_mtime_ns
    run(*command, archive, cwd=tmp, env=env, status=1)
    if sentinel.stat().st_mtime_ns != before:
        raise RuntimeError("Installer replaced the existing executable")
    return directory


def smoke(archive, expected, checksum, version, rev):
    """Only the temporary bin directory receives the executable."""
    with tempfile.TemporaryDirectory(prefix="bm native preview ") as name:
        tmp = Path(name)
        directory = install(archive, tmp, checksum, version, rev)
        installed = directory / NAME
        if digest(installed) != expected:
            raise RuntimeError("Extracted binary digest mismatch")
        project = tmp / "hello project"
        (project / "src").mkdir(parents=True)
        (project / "Cargo.toml").write_text(
            '[workspace]\n[package]\nname="hello"\nversion="0.1.0"\nedition="2021"\n',
            encoding="utf-8",
        )
        original = (b'fn log_name(name: String) { println!("{name}"); }\n'
                    b'fn main() {\n    let user = String::from("Ada");\n'
                    b'    log_name(user);\n    println!("done: {user}");\n}\n')
        source = project / "src/main.rs"
        source.write_bytes(original)
        path = os.environ["PATH"].split(os.pathsep)
        if os.name == "nt":
            path = [p for p in path if not (Path(p) / "dlltool.exe").exists()]
        env = dict(os.environ, PATH=os.pathsep.join([str(directory), *path]),
                   CARGO_NET_OFFLINE="true", BORROWMAP_UI="plain", TERM="dumb",
                   XDG_STATE_HOME=str(tmp / "state"))
        env.pop("CARGO_TARGET_DIR", None)
        if os.name == "nt" and shutil.which("dlltool.exe", path=env["PATH"]):
            raise RuntimeError("Expected a Windows path without dlltool.exe")
        # A Windows temp directory can still use a short 8.3 spelling and
        # macOS can expose both /var and /private/var. Compare file identities.
        found = shutil.which("cargo-borrowmap", path=env["PATH"])
        if not found:
            raise RuntimeError("Installed cargo-borrowmap is missing from the test PATH")
        if not installed.samefile(found):
            raise RuntimeError(f"{found} shadows the installed executable {installed}")
        def cargo(*args, status=0):
            return run("cargo", *args, cwd=project, env=env, status=status)
        if "cargo-borrowmap " not in cargo("borrowmap", "--version") or "borrowmap undo" not in cargo("help", "borrowmap"):
            raise RuntimeError("Cargo did not find the installed command")
        report = json.loads(cargo("borrowmap", "--offline", "--json", status=1))
        if report["cases"][0]["code"] != "E0382":
            raise RuntimeError("Expected a moved string")
        fix = next(f for f in report["cases"][0]["fixes"]
                   if "&str" in f["patch"] and f.get("number"))
        pinned = [str(fix["number"]), "--report", report["report_id"]]
        cargo("borrowmap", "show", *pinned)
        cargo("borrowmap", "apply", "--dry-run", *pinned)
        if source.read_bytes() != original:
            raise RuntimeError("A preview changed the project")
        cargo("borrowmap", "apply", *pinned)
        cargo("check", "--offline")
        if cargo("run", "--quiet", "--offline").splitlines() != ["Ada", "done: Ada"]:
            raise RuntimeError("Unexpected repaired program output")
        cargo("borrowmap", "undo", "--report", report["report_id"])
        if source.read_bytes() != original:
            raise RuntimeError("Undo did not recover the original bytes")
        cargo("borrowmap", "clean", "--all", "--dry-run")
        cargo("borrowmap", "clean", "--all")
        if (project / "target/borrowmap").exists() or not (project / "target/debug").is_dir():
            raise RuntimeError("Workspace cleanup did not preserve the ordinary Cargo build")


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python .github/scripts/preview.py OUTPUT_DIRECTORY")
    out = Path(sys.argv[1]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise SystemExit("Choose an empty output directory")
    binary = CLI / "target/release" / NAME
    version = run(binary, "--version").split()[-1]
    host = re.search(r"^host: (.+)$", run("rustc", "-vV"), re.MULTILINE)[1].strip()
    rev = run("git", "rev-parse", "HEAD")
    if not re.fullmatch(r"[0-9a-f]{40}", rev) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Unexpected checkout or version")
    if os.environ.get("GITHUB_ACTIONS") == "true" and rev != os.environ.get("GITHUB_SHA"):
        raise RuntimeError("Checked out a different revision")
    archive = out / f"cargo-borrowmap-{version}-{host}.zip"
    with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED, compresslevel=9, strict_timestamps=False) as bundle:
        bundle.write(binary, NAME)
        bundle.write(CLI / "README.md", "GUIDE.md")
        bundle.write(REPO / "SECURITY.md", "SECURITY.md")
        for name in ("LICENSE-APACHE", "LICENSE-MIT"):
            bundle.write(CLI / name, name)
        bundle.writestr("BUILD.txt", (f"BorrowMap {version} · private preview only\n{rev}\n{host}\n"
                         f"{run('rustc','--version')}\n{run('cargo','--version')}\n"
                         f"SHA-256 {NAME}  {digest(binary)}\n"))
        notices(bundle, host)
    checksum = digest(archive)
    sums = out / "SHA256SUMS"
    sums.write_text(f"{checksum}  {archive.name}\n", encoding="ascii", newline="\n")
    if sums.read_text().split()[0] != digest(archive):
        raise RuntimeError("Archive changed after packaging")
    run(sys.executable, "-B", "-m", "unittest", "discover", "-s", "distribution")
    smoke(archive, digest(binary), checksum, version, rev)
    print(f"Checked {host} · {version} · {rev}\n{checksum}  {archive.name}")


if __name__ == "__main__":
    main()
