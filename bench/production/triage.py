"""Generate a workspace with 20 errors, or verify it in a temporary directory."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "cli"))
import tutorial


# One intentional ownership error in each member. The ticket test in
# "order" distinguishes a correct snapshot from a compiling reorder.
MEMBERS = (
    "append", "badge", "binding", "boxed", "capture", "choose", "document",
    "fields", "greeting", "jobs", "meter", "order", "parcel", "parser",
    "partial", "positions", "reborrow", "snapshot", "trim", "unresolved",
)


def generate(root: Path):
    projects = tutorial.projects(tutorial.GUIDE.read_text(encoding="utf-8"))
    files = {
        "Cargo.toml": f'[workspace]\nresolver = "2"\nmembers = {json.dumps(MEMBERS)}\n',
        ".gitignore": "/target/\n",
    }
    for member in MEMBERS:
        project = projects[member]
        manifest, separator, extra = project["Cargo.toml"].partition("\n[workspace]\n")
        if not separator or extra or set(project) != {"Cargo.toml", "src/main.rs"}:
            raise ValueError(f"{member} must be a stand-alone tutorial binary")
        files[f"{member}/Cargo.toml"] = manifest
        files[f"{member}/src/main.rs"] = project["src/main.rs"]
    root.mkdir()
    for relative, text in files.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")


def check(binary: Path):
    with tempfile.TemporaryDirectory(prefix="borrowmap triage ") as work:
        root = Path(work) / "triage"
        generate(root)
        env = dict(os.environ, XDG_STATE_HOME=str(Path(work) / "state"), NO_COLOR="1",
                   CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never")
        for key in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                    "GIT_WORK_TREE", "GIT_DIR", "GIT_INDEX_FILE"):
            env.pop(key, None)

        def run(*args, status=0):
            proc = subprocess.run(args, cwd=root, env=env, encoding="utf-8",
                                  capture_output=True, timeout=360)
            assert proc.returncode == status, (args, proc.stderr[-1500:], proc.stdout[-2000:])
            return proc.stdout

        def snapshot():
            return {p: p.read_bytes() for p in root.glob("*/src/main.rs")}

        # Check the package, file, line, column and code at the primary
        # span independently of the order in which Cargo schedules members.
        before = snapshot()
        assert len(before) == len(MEMBERS)
        control = run("cargo", "check", "--workspace", "--offline", "--keep-going",
                      "--message-format=json", status=101)
        expected = Counter()
        for line in control.splitlines():
            obj = json.loads(line)
            if obj["reason"] != "compiler-message" or obj["message"]["level"] != "error":
                continue
            msg = obj["message"]
            span = next(s for s in msg["spans"] if s["is_primary"])
            path = span["file_name"].replace("\\", "/")
            expected[path.split("/")[0], path, span["line_start"], span["column_start"],
                     msg["code"]["code"]] += 1

        text = run(binary, "--workspace", "--offline", "--summary", "--verify-tests",
                   "--test-scope", "affected", status=1)
        report = json.loads((root / "target/borrowmap/latest.json").read_bytes())
        assert not report["other"] and snapshot() == before
        actual = Counter()
        for case in report["cases"]:
            pin = next(p for p in case["pins"] if p["primary"])
            actual[case["package"], pin["file"].replace("\\", "/"), pin["line"], pin["col"],
                   case["code"]] += 1
        assert expected == actual, (expected - actual, actual - expected)
        fixes = {c["package"]: c["fixes"] for c in report["cases"]}
        assert len(report["cases"]) == 20 and set(fixes) == set(MEMBERS)
        assert "20 ownership" in text and all(member in text for member in MEMBERS)
        numbers = [f["number"] for choices in fixes.values() for f in choices if f.get("number")]
        assert len(set(numbers)) == len(numbers) and max(numbers) > 9

        # The compiling reorder reads the wrong ticket status. It must
        # remain visible, and must never be selectable for application.
        change = next(f for f in fixes["order"] if f["kind"] == "EffectOrder")
        assert change["tests"]["new_failures"] == 1 and not change.get("number")
        token = ("--report", report["report_id"])
        assert "remembers_old_status" in run(binary, "show", change["review_id"], *token)
        run(binary, "apply", change["review_id"], *token, status=2)
        assert snapshot() == before

        outputs = {"greeting": "logging: Ada\ndone: Ada", "order": "was open"}
        choices = [str(next(f["number"] for f in fixes[pkg] if f.get("number"))) for pkg in outputs]
        run(binary, "apply", *choices, *token)
        applied = snapshot()
        assert applied.keys() == before.keys()
        assert {p for p in applied if applied[p] != before[p]} == {
            root / pkg / "src/main.rs" for pkg in outputs
        }
        for pkg, output in outputs.items():
            assert run("cargo", "run", "--offline", "--quiet", "-p", pkg).strip() == output
        run("cargo", "test", "--offline", "-p", "greeting", "-p", "order")
        run(binary, "undo", "--dry-run", *token)
        assert snapshot() == applied
        run(binary, "undo", *token)
        assert snapshot() == before
        print("Matched 20 diagnostics, rejected a failing reorder, applied two fixes and verified undo.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("directory", nargs="?", type=Path, help="New folder in an existing directory")
    mode.add_argument("--check", type=Path, metavar="BINARY",
                      help="Exercise a local cargo-borrowmap binary on a disposable copy")
    args = parser.parse_args()
    if args.check:
        if not __debug__:
            parser.error("Run with Python assertions enabled")
        check(args.check.resolve(strict=True))
    else:
        try:
            generate(args.directory)
        except FileExistsError:
            parser.error(f"Choose a new directory. {args.directory} exists.")
        except (OSError, ValueError) as error:
            parser.error(str(error))
        print("Created a workspace with 20 intentional errors. From its root, run")
        print("cargo borrowmap --workspace --offline --summary --verify-tests --test-scope affected")
