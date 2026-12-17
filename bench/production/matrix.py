"""Cross-check per-build test evidence in a 12-crate office supplies workspace.

Run with an installed or release cargo-borrowmap path. Uses only the local toolchain.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from verify import compare, control
from workspace import GRAPH, LANE, generate


# Clone intentionally has a visible effect in only one build. A plain
# compiler probe accepts the removal in both builds. This is a real regression
# even though the default and feature-enabled code have the same signature.
EXTRA = """
struct Token(u32);
impl Clone for Token {
    fn clone(&self) -> Self { Token(self.0 + u32::from(cfg!(feature="admin"))) }
}
pub fn serial(value: u32) -> u32 {
    let item = Token(value);
    item.clone().0
}
#[test] fn serial_number() {
    assert_eq!(serial(17), if cfg!(feature="admin") {18} else {17});
}
"""


def check(binary, base):
    root = base / "store"
    generate(root)
    source = root / "packages/cli/src/lib.rs"
    original = source.read_text() + EXTRA
    source.write_text(original)
    env = dict(os.environ, NO_COLOR="1", CARGO_TERM_COLOR="never",
               CARGO_NET_OFFLINE="true", XDG_STATE_HOME=str(base / "state"))
    for key in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                "GIT_WORK_TREE", "GIT_DIR", "GIT_INDEX_FILE"):
        env.pop(key, None)

    def invoke(*cmd):
        start = time.monotonic()
        out = subprocess.run(cmd, cwd=root, env=env, text=True, encoding="utf-8",
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900)
        assert out.returncode == 0, (cmd, out.returncode, out.stdout[-1800:])
        print(Path(cmd[0]).name, " ".join(cmd[1:]), f"{time.monotonic()-start:.2f}s", flush=True)
        return out.stdout

    flags = ("audit", "--matrix", "--max-configs", "2", "--matrix-timeout", "720",
             "--verify-tests", "--json", "--offline", *LANE)
    plan = json.loads(invoke(binary, *flags, "--plan"))
    assert not (root / "Cargo.lock").exists() and not (root / "target").exists()
    assert len(plan["rows"]) == 2
    assert "hub_cli/admin" in plan["rows"][1]["check"]
    assert plan["test_plan"]["passes_at_most"] >= 4
    # Independent Cargo selections. Never execute a command from a report.
    references = [
        control(invoke("cargo", "test", "--offline", "--no-fail-fast", *LANE, *extra))
        for extra in [(), ("-F", "hub_cli/admin")]
    ]
    packages = {f"hub_{name}" for name in GRAPH}
    assert [sum(p for p, _ in t.values()) for t in references] == [569, 570]
    baseline = (root / "Cargo.lock").read_bytes()
    report = json.loads(invoke(binary, *flags))
    matrix = report["matrix"]
    assert not matrix["partial"] and matrix["review_only"] and matrix["completed"] == 2
    assert all("number" not in edit for c in report["cases"] for edit in c["fixes"])
    site, = (c for c in report["cases"] if c.get("function") == "serial")
    assert len(site["matrix_evidence"]) == 2
    assert len(site["fixes"]) == 2
    for index, row in enumerate(matrix["rows"]):
        compare(references[index], row["tests"], packages)
        fix, = (f for f in site["fixes"] if f["configuration"] == row["name"])
        assert fix["check"] == "ok" and fix["permission"] == "review-only"
        assert "item.clone()" in fix["patch"]
        tests = fix["tests"]
        if index:
            assert tests["new_failures"] == 1 and tests["by_kind"]["unit"]["failed"] == 1
            failure, = tests["new_failure_details"]
            assert failure["kind"] == "unit" and failure["package"] == "hub_cli"
            assert "serial_number" in failure["name"]
        else:
            compare(references[index], tests, packages)
        print(row["name"], len(row["tests"]["targets"]), "targets,",
              row["tests"]["passed"], "baseline passed,", tests["new_failures"], "new failures")
    assert (root / "Cargo.lock").read_bytes() == baseline
    assert source.read_text() == original
    first = site["fixes"][0]["review_id"]
    preview = invoke(binary, "show", first, "--report", report["report_id"])
    assert "m1 · compiled" in preview and "m2 · compiled" in preview
    assert "1 new test failure" in preview and "cargo borrowmap apply" not in preview
    invoke(binary, "clean", "--all")
    assert (root / "target/debug").is_dir() and not (root / "target/borrowmap").exists()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="borrowmap-matrix-") as tmp:
        check(args.binary.resolve(strict=True), Path(tmp))
