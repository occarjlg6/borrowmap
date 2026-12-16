"""Replay the README with the real CLI and dependency-free Cargo projects."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


CRATE = Path(__file__).resolve().parents[1]
# A compiler-accepted edit alone is insufficient. Check both the illustrated
# transformation and the result a reader should see when running each example.
PROGRAMS = {
    # project: (diagnostic, selected edit contains, stdout after applying)
    "greeting": ("E0382", "log_name(&user)", "logging: Ada\ndone: Ada"),
    "append": ("E0382", "let first = &mut *values;", "[1, 2]"),
    "meter": ("E0382", "let first_value = *first;", "14"),
    "binding": ("E0596", "let mut events", '["start"]'),
    "fallback": ("E0716", 'let fallback = format!', "ROW 4\nSPARE"),
    "titles": ("E0382", "in &titles", "Dune\nEmma\nbooks: 2"),
    "partial": ("E0382", "&account.email", "ada@example.org\nid: 7"),
    "trim": ("E0716", ".trim()", "Lima"),
    "snapshot": ("E0506", "let before = count;", "10 -> 20"),
    "reborrow": ("E0382", ".as_deref_mut()", "Rust!?"),
    "fields": ("E0502", "&mut inbox.messages", "unread: 2"),
    "document": ("E0502", "doc.title.clone()", "News · 1"),
    "hits": ("E0502", "page.hits += 1;", "/docs · 2"),
    "parcel": ("E0499", "Some(bytes) = slot.take()", "3\n0"),
    "nested": ("E0502", "values.get(argument).copied()", "Some(0)\n[8, 0]"),
    "vacancy": ("E0499", "return &mut slots[pos]", "[Some(3), Some(2)]"),
    "halves": ("E0502", "split_at_mut(mid)", "[1, 2, 4, 6]"),
    "positions": ("E0499", "get_disjoint_mut", "[5, 8, 8]"),
    "scores": ("E0499", "entry(key)", "6 1"),
    "prune": ("E0502", "map.retain(", "1 left"),
    "slot": ("E0506", "get_or_insert_with(", "localhost"),
    "choose": ("E0106", "-> &'a str", "borrow"),
    "badge": ("E0515", "-> String", "news-7"),
    "parser": ("E0499", "next(&mut self)", "ab"),
    "boxes": ("lifetime", "Display + 'a", "Ada"),
    "boxed": ("E0597", "Box::new(text)", "cache"),
    "capture": ("E0373", "move |name|", "Hello Ada"),
    "observer": ("E0502", "current.0", "counter = 7"),
    "actions": ("E0499", 'let mut stop = || events.push', '["start", "stop"]'),
    "visitor": ("E0521", "FnMut(&'items u16)", "[3, 5]"),
    "jobs": ("E0521", "let element = items[0];", "7"),
    "capacity": ("E0503", "capacity!(buf)", "2"),
    "threads": ("E0373", "thread::scope", "6 from 3 values"),
    "sharing": ("E0277", "std::sync::Arc", "ready 5"),
    "guard": ("E0505", "drop(writer)", "[1, 2, 3]"),
    "suspend": ("send", "guard", ""),  # Type-checked but never polled.
    "order": ("E0502", ".to_owned()", "was open"),
    "batch": ("E0382", "in &v", "Ada\nnames: 1\nLima"),
}


def run(root, *args, status=0):
    proc = subprocess.run(args, cwd=root, capture_output=True, encoding="utf-8", timeout=120)
    if proc.returncode != status:
        raise AssertionError(
            f"{root.name}: {args} expected {status}, got {proc.returncode}\n"
            f"{proc.stderr[-1600:]}\n{proc.stdout[-1000:]}"
        )
    return proc.stdout


def bm(root, *args, status=0):
    return run(root, "cargo", "borrowmap", *args, status=status)


def snapshot(root):
    return {f.relative_to(root): f.read_bytes() for f in root.rglob("*.rs")
            if "target" not in f.relative_to(root).parts}


def analyze(root, *args, status=1):
    before = snapshot(root)
    bm(root, *args, status=status)
    assert snapshot(root) == before, f"{root.name}: analysis wrote source"
    data = root / "target/borrowmap"
    assert (data / "index.html").is_file() == any(flag in args for flag in ("--open","--html"))
    report = json.loads((data / "latest.json").read_bytes())
    assert report["schema"] == 4
    return report


def preview_apply(root, report, *numbers):
    before = snapshot(root)
    selection = [*numbers, "--report", report["report_id"]]
    shown = bm(root, "show", *selection)
    assert "--- a/" in shown and "+++ b/" in shown
    bm(root, "apply", "--dry-run", *selection)
    assert snapshot(root) == before, f"{root.name}: preview wrote source"
    bm(root, "apply", *selection)
    after = snapshot(root)
    assert before.keys() == after.keys()
    return {p.as_posix() for p in before if before[p] != after[p]}


def program(root):
    name = root.name
    diagnostic, edit, output = PROGRAMS[name]
    if name == "greeting":
        run(root, "cargo", "check", "--offline", status=101)
        assert "E0382" in bm(root, "--format", "short", status=1)
    if name == "order":
        # The two positions of --tests have different meanings.
        check = analyze(root, "--", "--tests", "--offline")
        assert check["invocation"]["tests"] is False
        assert check["cases"][0]["fixes"][1].get("number")
        alias = analyze(root, "--tests", "--offline")
        assert alias["invocation"]["tests"] is True
        assert not alias["cases"][0]["fixes"][1].get("number")
    args = ["--verify-tests", "--test-timeout", "30"] if name in ("order", "meter") else []
    report = analyze(root, *args, "--", "--offline")
    cases = report["cases"]
    case = cases[0]
    assert diagnostic in (case["code"], case["kind"]), name
    number = 3 if name == "hits" else 1
    selected = next((f for f in case["fixes"] if f.get("number") == number), None)
    assert selected and edit in selected["patch"], name
    assert not report["other"]
    selection = [str(number)]
    if name == "greeting":
        assert "name: &str" in selected["patch"]
        assert ".clone()" in bm(root, "show", "1", "2")
        assert "order" in bm(root, "diff", "3")
    elif name == "meter":
        assert selected["kind"] == "Measure" and selected["tests"]["passed"] == 1
        assert "drop(&first)" not in selected["patch"]
    elif name in ("document", "snapshot"):
        kind, lint, statement = {
            "document": ("Field", "dead_code", "doc.views += 1;"),
            "snapshot": ("EffectOrder", "unused_assignments", "count = 20;"),
        }[name]
        withheld = next(f for f in case["fixes"] if f["kind"] == kind and f.get("review_id") == "r1")
        assert withheld["tier"] == "blocked" and not withheld.get("number") and not withheld["edits"]
        shown = bm(root, "show", "1", "r1")
        assert lint in shown and statement in shown and edit in shown
        bm(root, "apply", "r1", status=2)
    elif name == "hits":
        assert ".clone()" in bm(root, "show", "1", "3")
        assert selected["kind"] == "Field" and selected["tier"] == "review"
        assert not selected.get("new_warnings")
    elif name in ("capacity", "fallback"):
        assert any(p.get("macro_call") and p["file"] == "src/main.rs" for p in case["pins"])
    elif name == "scores":
        assert len(cases) == len(selected["addresses"]) == 2
        assert cases[1]["fixes"][0]["number"] == 1
        text = run(root, sys.executable, "../inspect_report.py", status=1)
        assert text.count("E0499") == 2 and text.count("1 local ") == 1
        bm(root, "show", "1", "--report", report["report_id"], status=2)
        report = json.loads((root / "target/borrowmap/latest.json").read_bytes())
    elif name == "order":
        rejected = next(f for f in case["fixes"] if f["kind"] == "EffectOrder")
        assert rejected["check"] == "ok" and not rejected.get("number")
        assert rejected["tests"]["new_failures"] == 1 and selected["tests"]["passed"] == 1
    elif name == "batch":
        assert cases[1]["code"] == "E0716" and cases[1]["fixes"][0]["number"] == 3
        assert selected["batch"] == 2 and selected["remaining"] == 1 and selected["batch_remaining"] == 0
        bm(root, "show", "1", "2", "3")
        bm(root, "apply", "--dry-run", "1", "2", status=2)
        selection.append("3")
    assert preview_apply(root, report, *selection) == {"src/main.rs"}
    if name == "greeting":
        bm(root, "apply", "1", status=2)
        run(root, "cargo", "check", "--offline")
    if name in ("order", "meter"):
        run(root, "cargo", "test", "--offline")
    assert run(root, "cargo", "run", "--quiet", "--offline").strip() == output, name
    if name == "greeting":
        assert "read-only" in bm(root, "show", "1")
        assert "fn log_name(name: String)" in bm(root, "undo", "--dry-run")
        bm(root, "undo", "--report", report["report_id"])
        assert analyze(root)["cases"][0]["code"] == "E0382"


def journal(root):
    before = snapshot(root)
    report = analyze(root, "--workspace", "--verify-tests")
    assert len(report["cases"]) == 2
    for case in report["cases"]:
        fix = case["fixes"][0]
        assert case["code"] == "E0382" and fix["number"] == 1 and fix["kind"] == "Combined"
        assert fix["tests"]["passed"] == 1 and len(fix["components"]) == 2
        assert "let guard_len = guard.len();" in fix["patch"] and "line.clone()" in fix["patch"]
    assert preview_apply(root, report, "1") == {"entries/src/lib.rs"}
    run(root, "cargo", "test", "--workspace", "--offline")
    bm(root, "undo", "--dry-run")
    bm(root, "undo")
    assert snapshot(root) == before


def stockroom(root):
    run(root, "cargo", "check", "--offline", "-p", "checkout")
    run(root, "cargo", "check", "--offline", "-p", "checkout", "--features", "labels", status=101)
    analyze(root, "--manifest-path", "checkout/Cargo.toml", "--", "--features", "labels")
    report = analyze(root, "--verify-tests", "-p", "checkout", "-F", "labels", "--offline")
    first, second, blocked = report["cases"][0]["fixes"]
    assert first["verified_dependents"] == ["checkout"]
    assert second["verified_dependents"] == ["checkout", "stock", "worker"]
    assert second["tests"]["passed"] == 1 and blocked["tests"]["new_failures"] == 1
    assert not blocked.get("number")
    assert not second.get("number") and second["tests"]["outside_selection"] == ["stock"]
    assert "catalog: &Catalog" in bm(root, "show", "1", "r1")
    bm(root, "apply", "r1", status=2)
    flags = ["--workspace", "--all-features", "--offline"]
    whole = analyze(root, "--profile", "ci", "--verify-tests", "--html", "--offline")
    assert whole["invocation"]["flags"] == flags
    assert whole["tests"]["passed"] == 1 and whole["tests"]["skipped"] == ["checkout"]
    first, second, blocked = whole["cases"][0]["fixes"]
    assert first["number"] == 1 and second["number"] == 2 and not blocked.get("number")
    assert "checkout tested only after the edit" in first["proof"]
    assert "no tests ran in stock" in second["proof"]
    assert first["tests"]["passed"] == second["tests"]["passed"] == 2
    assert "catalog: &Catalog" in second["patch"]
    assert preview_apply(root, whole, "2") == {"stock/src/lib.rs"}
    run(root, "cargo", "check", *flags)
    run(root, "cargo", "test", *flags)


def audit(root):
    lib = root / "src/lib.rs"
    after = lib.read_bytes()
    lib.write_bytes(after.replace(b"name.clone()", b"name"))
    git = ["git", "-c", "core.hooksPath=.no-hooks", "-c", "user.name=Tutorial",
           "-c", "user.email=tutorial@example.invalid", "-c", "commit.gpgSign=false"]
    run(root, *git, "init", "-q")
    run(root, *git, "add", "src/lib.rs")
    run(root, *git, "commit", "-qm", "Example before an extra clone")
    lib.write_bytes(after)
    for args, kinds in [([], {"copy", "private"}), (["--public"], {"copy", "private", "public"}),
                        (["--diff", "HEAD"], {"copy"})]:
        report = analyze(root, "audit", *args, "--verify-tests", "--", "--offline", status=0)
        assert {c["category"] for c in report["cases"]} == kinds
        for c in report["cases"]:
            assert bool(c["fixes"][0].get("number")) == (c["category"] == "copy")
    assert preview_apply(root, report, "1") == {"src/lib.rs"}
    run(root, "cargo", "test", "--offline")


def backends(root):
    plan = json.loads(bm(root, "audit", "--matrix", "--plan", "--offline", "--json"))
    assert len(plan["rows"]) == 2 and not (root / "target").exists()
    report = analyze(root, "audit", "--matrix", "--verify-tests", "--offline", status=0)
    assert report["matrix"]["completed"] == 2 and not report["matrix"]["partial"]
    assert [len(c["fixes"]) for c in report["cases"]] == [1, 1, 2]
    assert "2 of 3" in bm(root, "show", "--plain", "--filter", "config:m2 feature:remote")
    assert "unconfirmed" in bm(root, "show", "--gaps")
    bm(root, "apply", "1", status=2)
    analyze(root, "audit", "-F", "remote", "--verify-tests", "--offline", status=0)


def manual(root):
    src = root / "src/main.rs"
    report = analyze(root)
    text = src.read_text(encoding="utf-8")
    if root.name == "unresolved":
        assert report["cases"][0].get("guidance")
        assert not any(f.get("number") for c in report["cases"] for f in c["fixes"])
        text = text[:text.index("    for ")] + (
            "    let extra = rows.iter().filter(|&&row| row > 0).count();\n"
            "    rows.extend(std::iter::repeat_n(0, extra));\n"
        ) + text[text.index("\n}\n") + 1:]
        src.write_text(text, encoding="utf-8")
        assert run(root, "cargo", "run", "--quiet", "--offline").strip() == "[2, 0, 3, 0, 0]"
    else:
        assert report["other"][0]["code"] == "E0308"
        assert "explicit drop" in report["cases"][0]["guidance"]
        assert not any(f.get("number") for f in report["cases"][0]["fixes"])
        text = text.replace("    drop(note);\n", "")
        src.write_text(text, encoding="utf-8")
        analyze(root, status=3)
        src.write_text(text.replace("    false", "    0"), encoding="utf-8")
    analyze(root, status=0)


def main():
    if not __debug__:
        sys.exit("Run the tutorial checks with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to the cargo-borrowmap executable")
    binary = parser.parse_args().binary.resolve(strict=True)
    os.environ["PATH"] = str(binary.parent) + os.pathsep + os.environ["PATH"]
    located = shutil.which("cargo-borrowmap")
    if not located or not binary.samefile(located):
        parser.error("Pass the installed cargo-borrowmap executable")
    for key in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                "GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE"]:
        os.environ.pop(key, None)
    with tempfile.TemporaryDirectory() as work:
        kit = Path(work) / "projects"
        os.environ.update(CARGO_NET_OFFLINE="true", XDG_STATE_HOME=str(Path(work) / "state"))
        command = [sys.executable, str(CRATE / "tutorial.py"), str(kit)]
        run(CRATE, *command)
        run(CRATE, *command, status=2)  # No overwrites.
        special = {"journal": journal, "stockroom": stockroom, "audit": audit, "backends": backends, "unresolved": manual, "mixed": manual}
        assert {p.name for p in kit.iterdir() if p.is_dir()} == PROGRAMS.keys() | special.keys()
        for name in [*PROGRAMS, *special]:
            special.get(name, program)(kit / name)
            print(f"PASS {name}", flush=True)


if __name__ == "__main__":
    main()
