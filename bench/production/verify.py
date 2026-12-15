"""Verify the synthetic workspace using independent, ordinary Cargo output.

python3 -B bench/production/verify.py cli/target/release/cargo-borrowmap
Add --repeats 3 for warm medians. Does not read the user's project or network.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import tempfile
import time

from workspace import BROKEN, FAIL, FILE, GRAPH, LANE, generate, write


def control(output):
    """Read plain Cargo target summaries, without using BorrowMap's parser."""
    targets = {}
    key = None
    for line in output.replace("\\", "/").splitlines():
        unit = re.fullmatch(r"\s*Running unittests (.+?) \((.+)\)", line)
        integration = re.fullmatch(r"\s*Running (tests/.+?\.rs) \(.+\)", line)
        doc = re.fullmatch(r"\s*Doc-tests (hub_\w+)", line)
        summary = re.match(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored;", line)
        if unit:
            rel, exe = unit.groups()
            package = Path(exe).name.split("-")[0].removesuffix("_admin")
            key = package, "unit", rel
        elif integration:
            rel = integration[1]
            package = "hub_cli" if rel == "tests/command.rs" else Path(rel).stem.rsplit("_", 1)[0]
            key = package, "integration", rel
        elif doc:
            key = doc[1], "doc", "src/lib.rs"
        elif summary:
            assert key and key[0].removeprefix("hub_") in GRAPH, (key, line)
            passed, ignored = targets.get(key, (0, 0))
            targets[key] = passed + int(summary[1]), ignored + int(summary[2])
    return targets


def compare(targets, result, packages):
    want = {k: v for k, v in targets.items() if k[0] in packages}
    got = {}
    for t in result["targets"]:
        package = t["package"]
        rel = t["file"].replace("\\", "/").removeprefix("packages/" + package[4:] + "/")
        key = package, t["kind"], rel
        assert key not in got and not t["failed"], t
        got[key] = t["passed"], t["ignored"]
    assert got == want, (got.items() - want.items(), want.items() - got.items())
    assert set(result["ran"]) == packages, result["ran"]
    for kind in ("unit", "integration", "doc"):
        rows = [v for k, v in want.items() if k[1] == kind]
        assert result["by_kind"][kind] == dict(
            passed=sum(p for p, _ in rows), failed=0, ignored=sum(i for _, i in rows)
        ), result["by_kind"]
    assert result["passed"] == sum(p for p, _ in want.values())
    assert result["ignored"] == sum(i for _, i in want.values())


def run(root, binary, repeats):
    times = {}

    def invoke(args, expected=0, measure=None):
        then = time.monotonic()
        result = subprocess.run(args, cwd=root, text=True, encoding="utf-8", timeout=240,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        elapsed = round(1000 * (time.monotonic() - then))
        if measure:
            times.setdefault(measure, []).append(elapsed)
            print(f"{measure}: {elapsed} ms", flush=True)
        assert result.returncode == expected, (args, result.returncode, result.stdout[-2400:])
        return result.stdout

    def plain(lane, measure):
        return control(invoke(["cargo", "test", "--offline", "--no-fail-fast", *lane], measure=measure))

    def bm(flags, measure, tests=True):
        args = [binary, "--offline"]
        if tests:
            args.append("--verify-tests")
        args.extend(flags)
        output = invoke(args, 1, measure)
        report = json.loads((root / "target/borrowmap/latest.json").read_bytes())
        assert len(report["cases"]) == 1 and report["cases"][0]["code"] == "E0502", output
        assert (root / FILE).read_text() == FAIL
        return report, output

    def verify(flags, measure, reference, scope="selected", drift=False):
        report, output = bm(flags, measure)
        fixes = {f["kind"]: f for f in report["cases"][0]["fixes"]}
        owned, signature, order = (fixes[k] for k in ("Owned", "Signature", "EffectOrder"))
        baseline = report["tests"]
        packages = {"hub_" + name for name in GRAPH}
        narrow = scope == "narrow"
        owned_set = packages
        if scope == "affected":
            packages = {"hub_" + name for name in
                        ("audit", "cash", "catalog", "cli", "facade", "ledger", "orders")}
            owned_set = BROKEN
        elif narrow:
            owned_set = packages = {"hub_orders"}
        assert set(baseline["skipped"]) == BROKEN & packages
        compare(reference, baseline, packages - BROKEN)
        compare(reference, owned["tests"], owned_set)
        assert owned["tests"]["lost_features"] == (["hub_routing/express"] if drift else [])
        assert owned.get("number") == (None if drift else 1), output
        if drift:
            next_step = report["cases"][0]["guidance"]
            assert owned["review_id"] in next_step and "hub_routing/express" in next_step
            assert "--test-scope selected" in next_step and "--test-scope selected" in output
        else:
            assert not report["cases"][0].get("guidance")
        assert not signature.get("number") and not order.get("number"), output
        if narrow:
            assert signature["tests"]["outside_selection"] == ["hub_catalog"]
        else:
            assert signature["tests"]["new_failures"] == 1, output
            failed_doc = signature["tests"]["new_failure_details"][0]
            assert failed_doc["kind"] == "doc" and failed_doc["package"] == "hub_audit"
            assert "negative_contract" in failed_doc["name"]
        errors = order["tests"]["new_failure_details"]
        assert Counter(e["kind"] for e in errors) == Counter(
            unit=18, integration=2, doc=1 if narrow else 2
        ), errors
        assert len({e["id"] for e in errors}) == len(errors)
        return report, output

    generate(root)
    print(f"{len(GRAPH)} crates, {len(list(root.rglob('*.rs')))} Rust files")
    cargo = plain(LANE, "cargo full first")
    assert sum(p for p, _ in cargo.values()) == 568 and sum(i for _, i in cargo.values()) == 3
    print(f"{len(cargo)} plain Cargo targets. Counts match the independent fixture inventory.")
    all_features = plain(["--workspace", "--all-features"], "cargo all features")
    assert sum(p for p, _ in all_features.values()) == 569
    affected = ["--workspace", "-F", "hub_orders/labels"]
    affected_args = [*affected, "--test-scope", "affected"]
    for _ in range(repeats):
        assert plain(LANE, "cargo full warm") == cargo
    # Compare a whole verification (baseline plus three alternatives) with the
    # union of the seven test packages exercised in the reduced scope.
    pflags = [part for p in ("audit", "cash", "catalog", "cli", "facade", "ledger", "orders")
              for part in ("-p", "hub_" + p)]
    for i in range(repeats + 1):
        subset = plain([*pflags, "-F", "hub_orders/labels"],
                       "cargo subset warm" if i else "cargo subset first")
        assert subset.items() <= cargo.items()
    normal_bytes = sum(p.stat().st_size for p in (root / "target").rglob("*") if p.is_file())
    write(root, FILE, FAIL)
    invoke(["cargo", "check", "--offline", *LANE], 101, "cargo check")
    bm(["--profile", "ci"], "check first", False)
    for _ in range(repeats):
        bm(["--profile", "ci"], "check warm", False)
    report, output = verify(["--profile", "ci"], "full first", cargo)
    assert "hub_audit" in "\n".join(line for line in output.splitlines()[:24] if "NEW" in line), output
    print(f"Normal target {normal_bytes} bytes. BorrowMap scratch {report['scratch_bytes']} bytes.")
    for _ in range(repeats):
        report, _ = verify(["--profile", "ci"], "full warm", cargo)
    receipt = ["--report", report["report_id"]]
    invoke([binary, "show", "r1", *receipt])
    invoke([binary, "apply", "1", *receipt])
    assert plain(LANE, "cargo after apply") == cargo
    invoke([binary, "undo", *receipt])
    assert (root / FILE).read_text() == FAIL
    for i in range(repeats + 1):
        verify(affected_args, "affected warm" if i else "affected first", subset, "affected")
    verify(["-p", "hub_orders", "-F", "labels"], "narrow", cargo, "narrow")
    verify(["--profile", "ci", "--test-scope", "affected"], "feature drift", cargo, "affected", True)
    for selector in ("--tests", "--all-targets"):
        verify(["--workspace", "--all-features", "--", selector], selector, all_features)
    print("All checks passed. Median elapsed milliseconds (includes Cargo builds and all candidates)")
    print(json.dumps({key: median(t) for key, t in times.items()}, indent=2))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be at least one")
    with tempfile.TemporaryDirectory(prefix="borrowmap-workspace-") as work:
        os.environ.update(CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never", NO_COLOR="1",
                          XDG_STATE_HOME=str(Path(work) / "state"))
        for key in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                    "GIT_WORK_TREE", "GIT_DIR", "GIT_INDEX_FILE"):
            os.environ.pop(key, None)
        run(Path(work) / "work", args.binary.resolve(strict=True), args.repeats)
