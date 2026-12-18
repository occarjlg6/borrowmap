"""Exercise a large live report and rapid editor saves on a real POSIX PTY.

python3 -B bench/production/watch.py /path/to/cargo-borrowmap
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

COUNT = 500


def marker(i):
    return chr(ord("a") + i % 26) * 8


def source(revision):
    cases = []
    for i in range(COUNT):
        v = marker(i)
        cases.append(f"pub fn item_{revision}_{i}({v}: &mut Vec<u8>) {{\n"
                     f"    let held = &{v}[0];\n"
                     f"    {v}.push(1);\n"
                     "    std::hint::black_box(held);\n}\n")
    return "".join(cases)


def project(base):
    root = base / "shop"
    (root / "src").mkdir(parents=True)
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="shop"\nversion="0.1.0"\nedition="2021"\n'
    )
    main = root / "src/lib.rs"
    main.write_text(source(0))
    env = dict(XDG_STATE_HOME=str(base / "state"), CARGO_NET_OFFLINE="true")
    return root, main, env


def compare(base, prior, current):
    # Separate, identically generated checkouts avoid sharing state between
    # versions. Each binary warms its own cache, then the samples alternate.
    saved = None
    builds = []
    for tag, binary in (("before", prior), ("after", current)):
        root, _, env = project(base / tag)
        builds.append((tag, binary, root, env))
    for trial in range(4):
        for tag, binary, root, env in builds:
            start = time.monotonic()
            out = subprocess.run(
                [binary, "borrowmap", "--json", "--max-family", "0", "--offline"],
                cwd=root, env={**os.environ, **env}, stdout=subprocess.PIPE, timeout=180,
            )
            elapsed = time.monotonic() - start
            assert out.returncode == 1, out.returncode
            cases = json.loads(out.stdout)["cases"]
            assert len(cases) == COUNT and not any(c["fixes"] for c in cases)
            if saved is None:
                saved = cases
            assert cases == saved, "compiler findings changed"
            print(tag, trial or "cold", f"{elapsed:.3f}s", flush=True)


def exercise(base, binary):
    # Load the command-line PTY harness only after validating our own CLI.
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "cli/tests"))
    from tui import Session

    root, main, env = project(base)
    report = root / "target/borrowmap/latest.json"
    # Only diagnostics. Keep optional candidate generation out of this timing.
    argv = [binary, "borrowmap", "--max-family", "0", "--offline"]
    start = time.monotonic()
    with Session(root, argv=argv, size=(120, 36), **env) as ui:
        ui.wait("Findings", 180)
        first = json.loads(report.read_bytes())
        assert len(first["cases"]) == COUNT
        assert not any(c["fixes"] for c in first["cases"])
        # The review has tests on by default. Nothing builds here, so none ran.
        assert first["invocation"]["tests"] and "tests" not in first
        print(f"{COUNT} diagnostics, {report.stat().st_size} bytes, first frame "
              f"{time.monotonic() - start:.3f}s", flush=True)
        ui.send("W")
        ui.wait("start watch")
        ui.send("y")
        ui.wait("cancel", 5)
        # Navigate the previous result during refresh. Use the changed
        # identifier as a paint acknowledgement, not the animation tick.
        latency = []
        for i in range(1, 17):
            before = time.monotonic()
            ui.send("j")
            ui.wait(marker(i), 5)
            latency.append(time.monotonic() - before)
        print(f"16 key-to-paint samples during refresh, max {1000 * max(latency):.2f}ms", flush=True)
        # Editors replace files atomically. Change an actual diagnostic
        # each time so a new report ID alone cannot satisfy the assertion.
        for i in range(1, 17):
            next_file = root / ".save"
            next_file.write_text(source(i))
            next_file.replace(main)
            ui.drain(.03)
        last = time.monotonic()
        stamp = None
        while time.monotonic() - last < 180:
            ui.drain(.03)
            try:
                updated = report.stat().st_mtime_ns
                if updated == stamp:
                    continue
                stamp = updated
                saved = json.loads(report.read_bytes())
            except FileNotFoundError:
                continue
            if saved["report_id"] == first["report_id"]:
                continue
            # A check started by a save never runs tests.
            assert not saved["invocation"]["tests"] and "tests" not in saved
            if len(saved["cases"]) == COUNT and all(
                c["function"] == f"item_16_{i}" for i, c in enumerate(saved["cases"])
            ):
                break
        else:
            raise AssertionError(("stale result after rapid saves", ui.data[-300:]))
        print(f"16 saves, latest complete snapshot in {time.monotonic() - last:.3f}s", flush=True)
        end = time.monotonic() + 1.5
        while time.monotonic() < end:
            ui.drain(.05)
        assert json.loads(report.read_text())["report_id"] == saved["report_id"]
        status = Path(f"/proc/{ui.proc.pid}/status")
        if status.is_file():
            print(next(line for line in status.read_text().splitlines() if line.startswith("VmHWM:")))
        ui.send("W")
        ui.wait("Watch off", 5)
        ui.send("q")
        ui.done(1)
        assert main.read_text() == source(16)
    # A fresh job must handle cancellation while rendering an older report.
    with Session(root, argv=argv, size=(120, 36), **env) as ui:
        ui.wait("Findings", 180)
        before = report.read_bytes()
        ui.send("r")
        ui.wait("cancel", 5)
        now = time.monotonic()
        ui.send("\x03")
        ui.wait("Cancelled", 10)
        print(f"Cancelled in {time.monotonic() - now:.3f}s")
        ui.send("q")
        ui.done(130)
        assert before == report.read_bytes()
    subprocess.run([binary, "borrowmap", "clean", "--all"], cwd=root, check=True,
                   env={**os.environ, **env})
    assert not (root / "target").exists()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--baseline", type=Path, help="also compare an earlier local release binary")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="borrowmap-watch-") as temp:
        folder = Path(temp).resolve()
        executable = args.binary.resolve(strict=True)
        if args.baseline:
            compare(folder, args.baseline.resolve(strict=True), executable)
        exercise(folder, executable)
