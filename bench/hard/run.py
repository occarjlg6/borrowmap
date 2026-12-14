#!/usr/bin/env python3
"""Independent compiler and fix benchmark. Only generated crates are checked."""
from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import cost

ALL = ["--workspace", "--keep-going"]
VERSION = "borrowmap:hard:v1:"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_cases(split):
    # The development run never opens the holdout corpus.
    groups = [split] if split in ("dev", "holdout") else ["dev", "holdout"]
    seeds = [f"p{i:02}" for i in range(1, 13)]
    additions = [f"p{i:02}" for i in range(13, 31)]
    frozen = set()
    for block in (seeds, additions):
        ids = sorted(block, key=lambda x: sha((VERSION + x).encode()))
        frozen.update(ids[:len(ids) // 3])
    cases = {}
    for group in groups:
        rows = json.loads((HERE / f"{group}.json").read_bytes())
        expected = frozen if group == "holdout" else set(seeds + additions) - frozen
        if sorted(c["id"] for c in rows) != sorted(expected):
            raise ValueError(f"{group} has changed membership")
        for c in rows:
            if c["id"] in seeds or split != "seed":
                cases[c["id"]] = c
    return dict(sorted(cases.items()))


def run(cmd, root, allowed=(0,)):
    start = time.perf_counter()
    res = subprocess.run(cmd, capture_output=True, cwd=root, stdin=subprocess.DEVNULL,
                         timeout=240, text=True, encoding="utf-8")
    duration = time.perf_counter() - start
    if res.returncode not in allowed:
        raise RuntimeError(f"{cmd[0]} exited {res.returncode}\n{res.stderr[-1500:]}")
    return res.stdout, duration, res.returncode


def check(root, flags):
    out, elapsed, rc = run(["cargo", "check", "--message-format=json", *flags],
                           root, (0, 101))
    errors = []
    for line in out.splitlines():
        packet = json.loads(line)
        if packet["reason"] == "compiler-message" and packet["message"]["level"] == "error":
            errors.append(packet["message"])
    if bool(rc) != bool(errors):
        raise RuntimeError("Cargo ended without usable diagnostics")
    return errors, elapsed


def code(msg):
    return (msg.get("code") or {}).get("code") or "uncoded"


def key(msg):
    p = next(p for p in msg["spans"] if p["is_primary"])
    return (p["file_name"].replace("\\", "/"), code(msg), p["line_start"], p["column_start"], msg["message"])


def identify(case):
    p = next(p for p in case["pins"] if p["primary"])
    return (p["file"].replace("\\", "/"), case["code"] or "uncoded", p["line"], p["col"], case["title"])


def signature(errors):
    return collections.Counter((code(e), e["message"]) for e in errors)


def targeted(old, new, msg):
    """Same test on a fresh compile without trusting the tool's conclusion."""
    before, after = signature(old), signature(new)
    target = (code(msg), msg["message"])
    return not (after - before) and after[target] < before[target]


def transform(path, source, edits):
    # Inputs are UTF-8 byte offsets from rustc. Never resolve a path from JSON.
    data = source.encode()
    limit = len(data)
    for e in sorted(edits, key=lambda x: x["start"], reverse=True):
        a, b = e["start"], e["end"]
        if e["file"].replace("\\", "/") != path or not (0 <= a <= b <= limit):
            raise ValueError(f"Bad or nonlocal edit in {path}")
        if "before" in e and data[a:b] != e["before"].encode():
            raise ValueError("Mismatched original bytes")
        data = data[:a] + e["replacement"].encode() + data[b:]
        limit = a
    return data.decode()


def hints(msg):
    for child in msg["children"]:
        replacements = [dict(file=s["file_name"], start=s["byte_start"], end=s["byte_end"],
                             replacement=s["suggested_replacement"])
                        for s in child["spans"] if s["suggested_replacement"] is not None]
        if replacements:
            yield replacements


def generate(root, cases):
    root.mkdir()
    (root / "Cargo.toml").write_text('[workspace]\nmembers = ["p*"]\nresolver = "2"\n')
    for name in cases:
        package = root / name
        (package / "src").mkdir(parents=True)
        (package / "Cargo.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n')
    all_errors = {}
    for stage in ("after", "before"):
        for name, row in cases.items():
            (root / name / "src/lib.rs").write_bytes(row[stage].encode())
        errors, _ = check(root, ALL)
        for name, row in cases.items():
            member, _ = check(root, ["-p", name])
            expected = row["codes"] if stage == "before" else []
            if sorted(map(code, member)) != sorted(expected):
                raise ValueError(f"{name} {stage} expected {expected}, got {list(map(code,member))}")
            all_errors[name] = member
        if sorted(key(e) for v in all_errors.values() for e in v) != sorted(map(key, errors)):
            raise ValueError("Combined and single-package diagnostics differ")
    return all_errors


class Replay:
    """Check all edited programs again in a separate workspace, outside timings."""

    def __init__(self, path, cases):
        self.path = path
        self.cache = {}
        self.baseline = generate(path, cases)
        self.cases = cases
        self.hint_programs = {}
        self.hint_checks = {}
        self.hint_passes = 0
        self.hint_count = 0
        self.hint_solutions = 0
        for name, messages in self.baseline.items():
            for msg in messages:
                self.hint_programs[key(msg)] = programs = set()
                self.hint_checks[key(msg)] = checks = []
                solved = False
                for edits in hints(msg):
                    src = transform(key(msg)[0], cases[name]["before"], edits)
                    programs.add(src)
                    self.hint_count += 1
                    passed = self.accepted(name, msg, src)
                    checks.append(passed)
                    self.hint_passes += passed
                    solved |= passed
                self.hint_solutions += solved

    def accepted(self, name, msg, program):
        cache_key = (name, program)
        if cache_key not in self.cache:
            file = self.path / name / "src/lib.rs"
            original = file.read_bytes()
            try:
                file.write_bytes(program.encode())
                self.cache[cache_key] = check(self.path, ["-p", name])[0]
            finally:
                file.write_bytes(original)
        return targeted(self.baseline[name], self.cache[cache_key], msg)

    def verify(self, name, msg, finding, legacy):
        rows = []
        sample = self.cases[name]
        for edit in finding["fixes"]:
            if edit["check"] != "ok" or (not legacy and not edit.get("number")):
                continue
            # Macro expansions may have their primary span in the standard
            # library. Only edits of this fixture's own source can be replayed.
            src = transform(f"{name}/src/lib.rs", sample["before"], edit["edits"])
            if not self.accepted(name, msg, src):
                raise RuntimeError(f"{name} independent replay of accepted candidate failed")
            copying = copies(src) > copies(sample["before"])
            if legacy:
                rank = legacy_rank(edit, copying)
            else:
                rank, copying = cost.measure(edit["edits"])
            rows.append(dict(rank=rank, copies=copying,
                             printed=src in self.hint_programs[key(msg)],
                             reference=src == sample["after"]))
        return rows


def copies(src):
    return len(re.findall(r"(?:\.|::)(?:clone|to_owned|to_string|to_vec)\s*\(", src))


def legacy_rank(edit, copying):
    # The old CLI never emitted a machine-readable cost, so map only its
    # documented categories. Do not assign a flattering fallback to other edits.
    if copying:
        return 4
    return {"Loosen the signature": 2, "Update only the field": 2,
            "Move the operation first": 1}.get(edit["title"], 6)


def evaluate(root, replay, cli, level, together, legacy):
    groups = [list(replay.cases)] if together else [[name] for name in replay.cases]
    details = {}
    waits = []
    for group in groups:
        args = ALL if together else ["-p", group[0]]
        invocation = [str(cli), "--json"]
        if legacy:
            invocation += ["--yes", "--lab", *(args if not together else [])]
        else:
            if level is not None:
                invocation += ["--max-family", str(level)]
            invocation += ["--", *args]
        _, elapsed = check(root, args)
        raw, duration, rc = run(invocation, root, (0,) if legacy else (0, 1, 3))
        waits.append(duration - elapsed)
        report = json.loads(raw)
        if not legacy and report.get("schema") not in (3, 4):
            raise ValueError("Expected report schema 3 or 4")
        if not legacy and rc != (1 if report["cases"] else 3 if report.get("other") and report["schema"] == 4 else 0):
            raise ValueError("Report disagrees with process exit status")
        found = collections.defaultdict(list)
        for finding in report["cases"]:
            found[identify(finding)].append(finding)
        for name in group:
            case = replay.cases[name]
            path = root / name / "src/lib.rs"
            if path.read_bytes() != case["before"].encode():
                raise RuntimeError("BorrowMap modified a workspace source file")
            for msg in replay.baseline[name]:
                loc = key(msg)
                ident = f"{name}:{loc[1]}:{loc[2]}:{loc[3]}"
                entry = ident
                suffix = 1
                while ident in details:
                    suffix += 1
                    ident = f"{entry}#{suffix}"
                if not found[loc]:
                    details[ident] = dict(read=False, hints=replay.hint_checks[loc])
                    continue
                finding = found[loc].pop()
                accepted = replay.verify(name, msg, finding, legacy)
                first = accepted[0] if accepted else {}
                cheap = bool(first) and first["rank"] <= case["rank"]
                copied = copies(case["after"]) > copies(case["before"])
                details[ident] = dict(
                    read=True,
                    hints=replay.hint_checks[loc],
                    offered=bool(accepted),
                    cheapest=cheap,
                    worse=bool(first.get("copies")) and not copied,
                    new=cheap and not first["printed"],
                    accepted=len(accepted),
                    top=first or None,
                    trials=len(finding["fixes"]),
                    explained=bool(finding.get("guidance")),
                )
        if any(found.values()):
            raise ValueError("Extra or wrongly located BorrowMap case")
    return details, waits


def summarize(details, waits):
    total = len(details)
    metrics = {m: sum(bool(d.get(m)) for d in details.values())
               for m in ("read", "offered", "cheapest", "worse", "new")}
    return dict(errors=total, **metrics,
                wait=round(statistics.median(waits), 4),
                accepted=sum(d.get("accepted", 0) for d in details.values()),
                unrated=sum((d.get("top") or {}).get("rank")==cost.UNRATED for d in details.values()),
                matching_first=sum((d.get("top") or {}).get("reference", False) for d in details.values()),
                no_offer_unexplained=sum(not d.get("offered") and not d.get("explained")
                                         for d in details.values()))


def benchmark(opt, output):
    cases = read_cases(opt.split)
    args = list(sys.argv[1:])
    if "--binary" in args:
        args[args.index("--binary") + 1] = "borrowmap-binary"
    command = shlex.join(["python3", "run.py", *args])
    if "--binary" in args:
        command = command.replace("borrowmap-binary", '"$BINARY"', 1)
    scores = dict(command=command,
                  corpus=sha(json.dumps(cases, sort_keys=True).encode()),
                  packages=len(cases), split=opt.split,
                  rustc=run(["rustc", "-V"], HERE)[0].strip(),
                  cargo=run(["cargo", "-V"], HERE)[0].strip())
    with tempfile.TemporaryDirectory(prefix="borrowmap-hard-") as tmp:
        path = Path(tmp)
        replay = Replay(path / "oracle", cases)
        scores["verified"] = dict(
            diagnostics=sum(map(len, replay.baseline.values())),
            hints=replay.hint_count, hints_passed=replay.hint_passes,
            errors_with_passing_hint=replay.hint_solutions,
            references=len(cases))
        print("Verified", scores["verified"], flush=True)
        if not opt.verify_only:
            # A build happening concurrently cannot change a run in progress.
            cli = path / ("cargo-borrowmap.exe" if os.name == "nt" else "cargo-borrowmap")
            shutil.copy2(opt.binary.resolve(), cli)
            scores["binary"] = sha(cli.read_bytes())
            scores["version"] = run([str(cli), "--version"], path)[0].strip()
            levels = list(range(9)) if opt.ladder else [opt.max_family]
            scores["runs"] = {}
            scores["rubric"] = "legacy" if opt.legacy else "changed-tokens-v1"
            root = path / "trial"
            generate(root, cases)
            for phase in levels:
                binary = "legacy" if opt.legacy else "default" if phase is None else str(phase)
                row = scores["runs"][binary] = {}
                matches = []
                for mode in ("alone", "together"):
                    if mode == "alone" and opt.workspace_only:
                        continue
                    data, waits = evaluate(root, replay, cli, phase, mode == "together", opt.legacy)
                    row[mode] = summarize(data, waits)
                    if opt.details:
                        row[mode]["details"] = data
                    print(binary, mode, summarize(data, waits), flush=True)
                    matches.append({k for k, v in data.items() if v.get("offered")})
                if len(matches) == 2:
                    row["offered_mismatches"] = len(matches[0] ^ matches[1])
    output.write_text(json.dumps(scores, indent=2) + "\n", encoding="utf-8")
    return scores


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=HERE / "../../cli/target/release/cargo-borrowmap")
    parser.add_argument("--split", choices=("dev", "holdout", "all", "seed"), default="dev")
    parser.add_argument("--output", type=Path, default=HERE / "last.json")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--legacy", action="store_true", help="Run the 4714be0 CLI")
    mode.add_argument("--verify-only", action="store_true", help="Only compile inputs, fixes and hints")
    mode.add_argument("--max-family", type=int, choices=range(9))
    mode.add_argument("--ladder", action="store_true", help="Run all cumulative family levels")
    parser.add_argument("--workspace-only", action="store_true")
    parser.add_argument("--details", action="store_true", help="Save per-diagnostic scores for development")
    parser.add_argument("--gate", action="store_true", help="Require Phase 3 hard targets and parity")
    opt = parser.parse_args()
    if opt.details and opt.split != "dev":
        parser.error("Only development results may include per-diagnostic data")
    if opt.gate and (opt.legacy or opt.verify_only or opt.workspace_only or opt.max_family is not None
                     or opt.ladder or opt.split != "holdout"):
        parser.error("Use --gate on the held-out split with both report modes")
    if not opt.verify_only and not opt.binary.is_file():
        parser.error("Build with cargo build --release --locked --manifest-path cli/Cargo.toml or pass --binary")
    for item in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"]:
        os.environ.pop(item, None)
    os.environ.update(CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never", CARGO_BUILD_JOBS="2")
    scores = benchmark(opt, opt.output)
    if opt.gate:
        row = list(scores["runs"].values())[-1]
        m = row["alone"]
        if (row["offered_mismatches"] or m["read"] != m["errors"] or m["wait"] > 5
                or m["offered"] * 2 < m["errors"] or m["cheapest"] * 5 < m["errors"] * 2
                or m["no_offer_unexplained"] or row["together"]["no_offer_unexplained"]
                or row["together"]["read"] != m["errors"]):
            sys.exit("Held-out hard targets were missed. Scores saved.")


if __name__ == "__main__":
    main()
