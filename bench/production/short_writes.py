"""Exercise interrupted writes on Linux, without filling a drive or touching a checkout."""
import argparse
import errno
import json
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import tempfile


def exercise(binary, temp):
    import resource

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
                        preexec_fn=limit_child if cap else None, timeout=60)
        assert result.returncode == status, (args, result.returncode, result.stderr[-400:])
        if cap:
            assert f"os error {errno.EFBIG}".encode() in result.stderr, result.stderr[-400:]
        return result.stdout

    def refuse(cap, *args):
        before = snapshot()
        run(*args, cap=cap, status=2)
        after = snapshot()
        assert before == after, [p for p in before.keys() | after.keys() if before.get(p) != after.get(p)]
        print(f"{args[0]} at {cap} bytes preserved all files")

    report = json.loads(run("--offline", "--json", "--low-storage", status=1))
    number = next(f["number"] for f in report["cases"][0]["fixes"]
                  if "&str" in f["patch"] and f.get("number"))
    apply = ("apply", str(number), "--report", report["report_id"])
    run("report", "--html")
    refuse(512, "report", "--html")
    refuse(32, *apply)
    refuse(len(original) + 128, *apply)
    run(*apply)
    assert src.read_bytes() != original
    refuse(5, "undo")
    run("undo")
    assert src.read_bytes() == original
    run("clean", "--all")
    assert not (root / "target").exists()
    print("Retry, undo and full cleanup passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    if not __debug__ or not sys.platform.startswith("linux"):
        parser.error("Use Linux and enable Python assertions")
    with tempfile.TemporaryDirectory(prefix="borrowmap-writes-") as tmp:
        exercise(args.binary.resolve(strict=True), Path(tmp).resolve())
