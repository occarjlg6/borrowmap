"""Compare the primary review problems using commands shared by both builds."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

if __package__:
    from . import run
else:
    import run


# Compare observable results before the normal suite checks any schema-4 labels.
# C06 has two failures. Its output is not meaningful after only one edit.
MIXED = ["C06", "C49"]
OUTPUTS = sorted(set(run.EXPECTED) - set(MIXED))
LIBRARIES = ["C45d", "R14"]


class Measured(Exception):
    """Stop the fixture before its ordinary assertions or a second analysis."""


def has_edit(message):
    """Any structured replacement counts, even a deletion or an untested hint."""
    return (any(span.get("suggested_replacement") is not None for span in message.get("spans", []))
            or any(has_edit(child) for child in message.get("children", [])))


def compiler_edits(root, before, flags, command):
    # Reproduce the same dependency-free input in a fresh project. Running Cargo
    # in the measured checkout could create a lockfile between inspect and apply.
    with tempfile.TemporaryDirectory() as other:
        path = Path(other)
        (path / "Cargo.toml").write_bytes((root / "Cargo.toml").read_bytes())
        (path / "src").mkdir()
        (path / "src/main.rs").write_bytes(before)
        proc = command(path, "cargo", "check", "--offline", "--message-format=json", *flags)
        messages = [item["message"] for item in map(json.loads, proc.stdout.splitlines())
                    if item["reason"] == "compiler-message"]
        run.require(proc.returncode == 101 and any(m["level"] == "error" for m in messages),
                    "Could not reproduce the original error in the compiler comparison")
        return any(has_edit(m) for m in messages)


def trial(binary, key, base):
    env = dict(os.environ, XDG_STATE_HOME=str(base / "state"), CARGO_TERM_COLOR="never")
    row = {"id": key}

    def command(root, *args):
        return sp.run(args, cwd=root, env=env, capture_output=True, timeout=120)

    def measure(_, root, report):
        edits = [f for case in report["cases"] for f in case["fixes"]]
        row["schema"] = report["schema"]
        flags = ["--features", "metrics"] if key == "C46" else []
        if key in OUTPUTS:
            src = root / "src/main.rs"
            before = src.read_bytes()
            row.update(input=sha256(before).hexdigest(),
                       rustc_has_edit=compiler_edits(root, before, flags, command))
        if key in LIBRARIES:
            # Recheck the public edit even if it was not ranked first.
            trials = [f for f in edits if any(e["file"].replace("\\", "/") == "core_lib/src/lib.rs"
                                             for e in f["edits"])]
            row["proposed"] = bool(trials)
            pick = next((f for f in trials if f.get("number")), None)
        else:
            pick = next((f for f in edits if f.get("number") == 1), None)
        row["offered"] = bool(pick)
        if not pick:
            raise Measured()
        row["title"] = pick["title"]
        apply = command(root, binary, "apply", str(pick["number"]))
        run.require(apply.returncode == 0, f"{key} could not apply numbered fix")
        if key in MIXED or key in LIBRARIES:
            result = command(root, "cargo", "check", "--offline", "--workspace", "--message-format=json")
            run.require(result.returncode in (0, 101), f"{key} workspace check failed")
            errors = [m["message"] for m in map(json.loads, result.stdout.splitlines())
                      if m["reason"] == "compiler-message" and m["message"]["level"] == "error"]
            run.require(bool(errors) == bool(result.returncode), f"{key} incomplete diagnostics")
            row.update(advertised=pick["proof"], remaining=pick.get("remaining"),
                       observed_errors=len(errors))
        else:
            row["after_sha256"] = sha256(src.read_bytes()).hexdigest()
            result = command(root, "cargo", "run", "--offline", "--quiet", *flags)
            observed = result.stdout.decode().replace("\r\n", "\n").strip()
            row.update(output=observed, expected=run.EXPECTED[key],
                       outcome="failed" if result.returncode else
                       "preserved" if observed == run.EXPECTED[key] else "changed")
        raise Measured()

    if key == "links":
        root = base / "project"
        run.project(root, "links", "fn main(){}")
        (root / "result").symlink_to("missing")
        (root / "docs").symlink_to("Cargo.toml")
        row["exit"] = command(root, binary, "--offline").returncode
    else:
        try:
            run.test(binary, key, base, on_report=measure)
        except Measured:
            pass
        run.require("offered" in row, f"{key} comparison did not observe a first report")
    return row


def outcomes(rows):
    expected = [*OUTPUTS, *MIXED, *LIBRARIES, "links"]
    run.require(len(set(expected)) == 44 and sorted(r["id"] for r in rows) == sorted(expected),
                "Unexpected history input set")
    counts = Counter()
    for r in rows:
        if r["id"] not in OUTPUTS:
            continue
        if r["offered"]:
            run.require(r["expected"] == run.EXPECTED[r["id"]], "Incorrect output contract")
            if r["outcome"] != "failed":
                label = "preserved" if r["output"] == r["expected"] else "changed"
                run.require(r["outcome"] == label, "Inconsistent output result")
            counts[r["outcome"]] += 1
        else:
            counts["no_offer"] += 1
    return dict(counts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if os.name != "posix":
        parser.error("This comparison requires POSIX symlinks")
    for key in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"]:
        os.environ.pop(key, None)
    binary = args.binary.resolve()
    result = dict(binary=sha256(binary.read_bytes()).hexdigest(),
                  rustc=sp.check_output(["rustc", "-V"], text=True).strip(), rows=[])
    for key in [*OUTPUTS, *MIXED, *LIBRARIES, "links"]:
        with tempfile.TemporaryDirectory() as work:
            row = trial(binary, key, Path(work).resolve())
            result["rows"].append(row)
            print(key, row.get("outcome", row.get("offered", row.get("exit"))), flush=True)
    run.require(sha256(binary.read_bytes()).hexdigest() == result["binary"], "CLI changed during replay")
    result["outputs"] = outcomes(result["rows"])
    print(result["outputs"])
    args.output.parent.mkdir(exist_ok=True, parents=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
