"""Exercise interrupted writes on Linux, without filling a drive or touching a checkout."""
import argparse
import errno
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess as sp
import sys
import tempfile


SIZE = 16 * 1024 * 1024


def in_volume(binary, temp):
    """Only the new, size-limited memory filesystem can receive project writes."""
    bwrap = shutil.which("bwrap")
    if not bwrap:
        raise SystemExit("Install bubblewrap to use --full-volume")
    sp.run([bwrap, "--die-with-parent", "--unshare-user", "--unshare-net",
            "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc",
            "--size", str(SIZE), "--tmpfs", temp, "--chdir", temp,
            "--setenv", "TMPDIR", temp, "--", sys.executable, "-B",
            Path(__file__).resolve(), binary, "--inside-volume"], check=True)


def check_volume(temp):
    # Match the device number so whitespace in TMPDIR cannot confuse the check.
    device = temp.stat().st_dev
    number = f"{os.major(device)}:{os.minor(device)}"
    mounts = Path("/proc/self/mountinfo").read_text().splitlines()
    stats = os.statvfs(temp)
    if (not temp.is_mount() or any(temp.iterdir())
            or stats.f_blocks * stats.f_frsize != SIZE
            or not any(row.split()[2] == number and " - tmpfs " in row for row in mounts)):
        raise SystemExit("Expected an empty, private 16 MiB tmpfs")


def exercise(binary, temp, full=False):
    import resource

    if full:
        check_volume(temp)

    tutorial = Path(__file__).resolve().parents[2] / "cli/tutorial.py"
    sp.run([sys.executable, "-B", tutorial, temp / "projects"], check=True, stdout=sp.DEVNULL)
    root = temp / "projects/greeting"
    src = root / "src/main.rs"
    original = src.read_bytes()
    env = dict(os.environ, TERM="dumb", XDG_STATE_HOME=str(temp / "state"),
               LC_ALL="C", CARGO_NET_OFFLINE="true", BORROWMAP_UI="plain")
    for name in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
        env.pop(name, None)

    def snapshot():
        return {p.relative_to(temp): p.read_bytes() for p in temp.rglob("*") if p.is_file()}

    def run(*args, cap=None, status=0):
        def limit_child():
            # Let the single child observe a failed write instead of a fatal signal.
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (cap, cap))

        result = sp.run([binary, "borrowmap", *args], capture_output=True, cwd=root, env=env,
                        preexec_fn=limit_child if cap and not full else None, timeout=60)
        assert result.returncode == status, (args, result.returncode, result.stderr[-400:])
        if cap is not None:
            expected = errno.ENOSPC if full else errno.EFBIG
            assert f"os error {expected}".encode() in result.stderr, result.stderr[-400:]
        return result.stdout

    def refuse(cap, blocks, *args):
        before = snapshot()
        if full:
            fs = os.statvfs(temp)
            cap = blocks * fs.f_frsize
            with tempfile.TemporaryFile(dir=temp) as filler:
                os.posix_fallocate(filler.fileno(), 0, fs.f_bavail * fs.f_frsize - cap)
                assert os.statvfs(temp).f_bavail == blocks
                run(*args, cap=cap, status=2)
        else:
            run(*args, cap=cap, status=2)
        after = snapshot()
        assert before == after, [p for p in before.keys() | after.keys() if before.get(p) != after.get(p)]
        kind = "bytes free" if full else "bytes per file"
        print(f"{args[0]} at {cap} {kind} preserved all files")

    report = json.loads(run("--offline", "--json", "--low-storage", status=1))
    number = next(f["number"] for f in report["cases"][0]["fixes"]
                  if "&str" in f["patch"] and f.get("number"))
    apply = ("apply", str(number), "--report", report["report_id"])
    run("report", "--html")
    refuse(512, 1, "report", "--html")
    refuse(32, 0, *apply)
    refuse(len(original) + 128, 2, *apply)
    run(*apply)
    assert src.read_bytes() != original
    refuse(5, 0, "undo")
    if full:
        refuse(None, 1, "undo")
    run("undo")
    assert src.read_bytes() == original
    run("clean", "--all")
    assert not (root / "target").exists()
    print("Retry, undo and full cleanup passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--full-volume", action="store_true",
                        help="use a new 16 MiB tmpfs inside bubblewrap to force ENOSPC")
    parser.add_argument("--inside-volume", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if not __debug__ or not sys.platform.startswith("linux"):
        parser.error("Use Linux and enable Python assertions")
    exe = args.binary.resolve(strict=True)
    if args.inside_volume:
        exercise(exe, Path.cwd(), full=True)
    else:
        with tempfile.TemporaryDirectory(prefix="borrowmap-writes-") as tmp:
            (in_volume if args.full_volume else exercise)(exe, Path(tmp).resolve())
