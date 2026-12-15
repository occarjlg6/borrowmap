"""Compare BorrowMap to the real tokio-util test suite in a disposable copy.

Run published.py first. This separate, opt-in exercise executes third-party
tests, including loopback socket tests. No changes to the W6 timing protocol.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

import published


def ordinary_targets(output):
    """Read Cargo's plain per-target summaries independently of the Rust parser."""
    targets = {}
    key = None
    for line in output.replace("\\", "/").splitlines():
        target = re.fullmatch(r"\s*Running (unittests )?(.+?\.rs) \(.+\)", line)
        summary = re.match(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored;", line)
        if target:
            key = ("unit" if target[1] else "integration"), target[2]
        elif line.strip() == "Doc-tests tokio_util":
            key = "doc", "src/lib.rs"
        elif summary:
            assert key, line
            passed, ignored = targets.get(key, (0, 0))
            targets[key] = passed + int(summary[1]), ignored + int(summary[2])
    assert len(targets) == 32, targets
    assert ("integration", "tests/_require_full.rs") in targets
    assert all(any(k == kind and p for (k, _), (p, _) in targets.items())
               for kind in ("unit", "integration", "doc"))
    return targets


def compare(targets, evidence):
    assert not evidence["incomplete"] and not evidence["new_failures"], evidence["errors"]
    assert evidence["edited_tested_after_only"] == ["tokio-util"]
    assert "full" in evidence["active_features"]["tokio-util"]
    actual = {}
    for t in evidence["targets"]:
        key = t["kind"], t["file"]
        assert t["package"] == "tokio-util" and not t["failed"] and key not in actual, t
        actual[key] = t["passed"], t["ignored"]
    assert actual == targets, (targets.items() - actual.items(), actual.items() - targets.items())
    for i, status in enumerate(("passed", "ignored")):
        assert evidence[status] == sum(row[i] for row in targets.values())
        for kind in ("unit", "integration", "doc"):
            expected = sum(row[i] for (k, _), row in targets.items() if k == kind)
            assert evidence["by_kind"][kind][status] == expected, (status, kind, expected)
    print(f'{len(targets)} targets matched, {evidence["passed"]} passed, '
          f'{evidence["ignored"]} ignored.', flush=True)


def exercise(binary, temp):
    project = temp / published.NAME
    source = published.unpack(project)
    original = published.inputs(project)
    env = dict(os.environ, XDG_STATE_HOME=str(temp / "state"), CARGO_NET_OFFLINE="true",
               CARGO_TERM_COLOR="never", NO_COLOR="1")
    for option in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
        env.pop(option, None)

    def invoke(*args, expected=0):
        print("$", *args, flush=True)
        result = subprocess.run(args, cwd=project, env=env, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, encoding="utf-8", timeout=600)
        assert result.returncode == expected, (result.returncode, result.stdout[-2400:])
        return result.stdout

    def inspect(feature):
        invoke(binary, "--locked", "--offline", "--features", feature, "--verify-tests", expected=1)
        report = json.loads((project / "target/borrowmap/latest.json").read_bytes())
        assert published.inputs(project) == broken, "Analysis modified the input"
        assert report["tests"]["skipped"] == ["tokio-util"]
        case, = report["cases"]
        assert case["code"] == "E0382" and case["package"] == "tokio-util"
        return case["fixes"], ("--report", report["report_id"])

    plain = ("cargo", "test", "--offline", "--locked", "--no-fail-fast", "--features")
    control = ordinary_targets(invoke(*plain, "full"))
    # The published suite deliberately requires "full". The first compiler
    # diagnostic can vary depending on which integration target builds first.
    narrow = invoke(*plain, "rt", expected=101)
    assert "tests/" in narrow.replace("\\", "/") and "could not compile" in narrow
    assert published.inputs(project) == original
    published.introduce_move(source)
    broken = published.inputs(project)
    fixes, pin = inspect("full")
    choice, = [f for f in fixes if f.get("number") == 1]
    compare(control, choice["tests"])
    invoke(binary, "apply", "1", *pin)
    assert published.inputs(project) == original, "The patch did not restore the upstream archive"
    assert ordinary_targets(invoke(*plain, "full")) == control
    invoke(binary, "undo", "--dry-run", *pin)
    assert published.inputs(project) == original
    invoke(binary, "undo", *pin)
    assert published.inputs(project) == broken
    print(f"Apply and undo restored all {len(original)} inputs in both directions.", flush=True)

    fixes, pin = inspect("rt")
    assert not any(f.get("number") for f in fixes)
    withheld, = [f for f in fixes if f.get("patch") == choice["patch"]]
    assert withheld["check"] == "ok" and withheld["tests"]["incomplete"]
    review = withheld["review_id"]
    text = invoke(binary, "show", review, *pin)
    assert "tests incomplete" in text and withheld["tests"]["after_errors"], text
    assert "tests/" in text.replace("\\", "/"), text
    invoke(binary, "apply", review, *pin, expected=2)
    assert published.inputs(project) == broken
    print("The same edit stayed review-only with the incomplete rt test configuration.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    if not __debug__:
        parser.error("Run with Python assertions enabled")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        exercise(args.binary.resolve(strict=True), Path(work))
