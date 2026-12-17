"""Build a static installer kit from separately authenticated native artifacts. No network."""
from __future__ import annotations

import argparse
import hashlib
from pathlib import Path
import re
import stat
import subprocess
import tomllib
import zipfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
GITHUB = "https://github.com/occarjlg6/borrowmap"
LINUX = "x86_64-unknown-linux-gnu"
APPLE = "aarch64-apple-darwin"
WINDOWS = "x86_64-pc-windows-msvc"
HOSTS = {LINUX: "Linux x86-64 (glibc)", APPLE: "macOS Apple Silicon",
         WINDOWS: "Windows x64", "x86_64-apple-darwin": "macOS Intel"}
VERSION = tomllib.loads((REPO / "cli/Cargo.toml").read_text("utf-8"))["package"]["version"]


def verify(artifact, commit, release):
    filename, _, expected = artifact.rpartition("=")
    path = Path(filename)
    if not filename or not re.fullmatch("[0-9a-f]{64}", expected):
        raise ValueError("Provide ZIP=SHA256 using the digest from the trusted build log.")
    if not path.is_file() or path.is_symlink() or path.stat().st_size > 128 << 20:
        raise ValueError("Expected a regular native ZIP under 128 MiB.")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError("Archive SHA-256 mismatch.")
        with zipfile.ZipFile(stream) as z:
            seen = set()
            total = 0
            for entry in z.infolist():
                name = entry.filename
                total += entry.file_size
                if (name.casefold() in seen or name != entry.orig_filename or "\\" in name
                        or ":" in name or any(part in ("", ".", "..") for part in name.split("/"))
                        or stat.S_ISLNK(entry.external_attr >> 16) or total > 256 << 20):
                    raise ValueError("Unexpected ZIP layout or size.")
                seen.add(name.casefold())
            if z.getinfo("BUILD.txt").file_size > 4096:
                raise ValueError("Unexpected build record.")
            build = z.read("BUILD.txt").decode("utf-8").splitlines()
            kind = "release" if release else "private preview only"
            if (len(build) != 6 or build[0] != f"BorrowMap {VERSION} · {kind}"
                    or build[1] != commit or build[2] not in HOSTS):
                raise ValueError("Unexpected version, preview status, revision or host.")
            host = build[2]
            exe = "cargo-borrowmap.exe" if host == WINDOWS else "cargo-borrowmap"
            if path.name != f"cargo-borrowmap-{VERSION}-{host}.zip":
                raise ValueError("Archive name does not match the recorded host.")
            for member in ("GUIDE.md", "SECURITY.md", "notices/DEPENDENCIES.txt"):
                if not z.getinfo(member).file_size:
                    raise ValueError(f"Missing content in {member}.")
            binary_hash = hashlib.sha256(z.read(exe)).hexdigest()
            if build[-1] != f"SHA-256 {exe}  {binary_hash}" or not z.getinfo(exe).file_size:
                raise ValueError("Executable SHA-256 mismatch.")
    return host, (expected, binary_hash)


def prepare(out, artifacts, commit, release=False):
    if not re.fullmatch("[0-9a-f]{40}", commit) or not re.fullmatch(r"\d+\.\d+\.\d+", VERSION):
        raise ValueError("Expected a full Git commit and a numeric version.")
    verified = {}
    for arg in artifacts:
        host, hashes = verify(arg, commit, release)
        if host in verified:
            raise ValueError("Supply only one ZIP per target.")
        verified[host] = hashes
    if not verified or release and not {APPLE, LINUX, WINDOWS}.issubset(verified):
        raise ValueError("Missing native archives.")
    base = f"{GITHUB}/releases/download/v{VERSION}" if release else ""
    rows = []
    downloads = []
    for host, (digest, binary) in sorted(verified.items()):
        if host != WINDOWS:
            rows.append(f"    {host}) zip_sha='{digest}'; bin_sha='{binary}' ;;")
        name = f"cargo-borrowmap-{VERSION}-{host}.zip"
        link = f'<a href="{base}/{name}">{HOSTS[host]}</a>' if release else HOSTS[host]
        downloads.append(f"<li>{link}<code>{digest}</code></li>")
    win_zip, win_bin = verified.get(WINDOWS, ("", ""))
    fields = {
        "VERSION": VERSION, "COMMIT": commit, "BASE": base, "GITHUB": GITHUB,
        "STATUS": "Release" if release else "Private preview · local archives only",
        "HASHES": "\n".join(rows), "ZIP": win_zip, "BIN": win_bin,
        "DOWNLOADS": "\n".join(downloads),
        "ARCHIVE": "" if release else " --archive &quot;$ZIP&quot;",
        "PSARCHIVE": "" if release else " -Archive $Zip",
    }
    out.mkdir(parents=True, exist_ok=False)
    for name in ("install.sh", "install.ps1", "index.html", "install.html"):
        source = (HERE / (name + ".in")).read_text("utf-8")
        rendered = re.sub("@([A-Z]+)@", lambda m: fields[m[1]], source)
        (out / name).write_text(rendered, encoding="utf-8", newline="\n")
    for name in ("style.css", "_headers", "_redirects"):
        (out / name).write_bytes((HERE / name).read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New directory for static files only")
    parser.add_argument("--artifact", action="append", required=True, metavar="NATIVE.ZIP=SHA256")
    parser.add_argument("--commit", help="Expected Git revision, defaults to this checkout")
    parser.add_argument("--release", action="store_true", help="Require a complete set of release builds")
    args = parser.parse_args()
    commit = args.commit or subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip()
    try:
        prepare(args.out, args.artifact, commit, args.release)
    except (OSError, KeyError, ValueError, zipfile.BadZipFile) as e:
        parser.error(str(e))


if __name__ == "__main__":
    main()
