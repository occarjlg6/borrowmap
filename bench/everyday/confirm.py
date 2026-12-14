"""Recheck first recommendations independently, one mutation at a time."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import shlex
import sys

import collect
import floor
import measure
import run
import sample
import score


def isolated(group, row, edits):
    """Undo earlier mutations' byte shifts. Refuse overlapping patches."""
    for e in edits:
        shift = correction = 0
        for other in sorted(group, key=lambda r: r["offset"]):
            if other["file"] != e["file"]:
                continue
            start = other["offset"] + shift
            end = start + len(other["after"].encode())
            delta = end - start - len(other["before"].encode())
            shift += delta
            if row is other:
                continue
            if e["start"] >= end:
                correction += delta
            elif e["end"] > start:
                raise ValueError("Patch overlaps another mutation")
        yield dict(e, start=e["start"] - correction, end=e["end"] - correction)


def hint_effect(root, row, hint):
    edits = []
    source = score.after(root, [row], [])
    for file, a, b, replacement in hint["edits"]:
        data = source[file] if file in source else (root / file).read_bytes()
        edits.append(
            dict(file=file, start=a, end=b, replacement=replacement, before=data[a:b].decode())
        )
    return score.after(root, [row], edits)


def confirm(root, args, row, changes):
    # Identical input to an already-recorded package check is already judged.
    if not changes:
        return "reference", True
    for h in row["hints"]:
        if h["status"] != "external" and hint_effect(root, row, h) == changes:
            return "compiler_hint", h["status"] == "ok"
    original = {}
    try:
        for file, data in changes.items():
            path = root / file
            original[path] = path.read_bytes()
            path.write_bytes(data)
        _, errors = sample.check(root, args)
        return "additional_check", not errors
    finally:
        for path, data in original.items():
            path.write_bytes(data)


def cached(cache, name, rows):
    ids = [r["id"] for r in rows]
    key = measure.record_key(name, ids, 8)
    record = json.loads((cache / (key + ".json")).read_text())
    if record.get("split"):
        mid = len(rows) // 2
        for half in [rows[:mid], rows[mid:]]:
            yield from cached(cache, name, half)
    else:
        assert ids == record["ids"]
        yield rows, record


def check_package(cache, name, split):
    root, _, args = collect.config(name)
    if sample.check(root, args)[1]:
        raise RuntimeError(f"{name} must be clean. Finish other measurements first.")
    counts = {k: Counter() for k in ["all_families", "projected_hints"]}
    for group in measure.batches(root, floor.select(name, split), 32):
        for rows, record in cached(cache, name, group):
            for row, relevant in score.match_cases(rows, record):
                accepted = [f for c in relevant for f in c["fixes"] if score.offered(f)]
                for key, summary in counts.items():
                    first = next(
                        (f for f in accepted if key == "all_families" or f["family"] == 0), None
                    )
                    if first is None:
                        continue
                    edits = list(isolated(rows, row, first["edits"]))
                    changes = score.after(root, [row], edits)
                    source, clean = confirm(root, args, row, changes)
                    summary["offered"] += 1
                    summary[source] += 1
                    summary["clean"] += clean
                    summary["remaining"] += not clean
                    summary["remaining_multi_error"] += not clean and len(row["errors"]) > 1
                    rank = score.cost.classify(edits)
                    summary["clean_cheapest"] += clean and rank <= row["cost"]
                    summary["clean_new"] += (
                        clean
                        and rank <= row["cost"]
                        and not any(
                            hint_effect(root, row, h) == changes
                            for h in row["hints"]
                            if h["status"] != "external"
                        )
                    )
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--split", choices=["dev", "holdout"], default="holdout")
    selection.add_argument(
        "--report", type=Path, help="Grouped JSON to recheck, writing a sibling -verified.json"
    )
    args = parser.parse_args()
    os.environ.setdefault("CARGO_BUILD_JOBS", "2")
    os.environ.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")
    if not __debug__:
        parser.error("Assertions must be enabled")
    path = args.report or run.RESULTS / (args.split + ".json")
    src = json.loads(path.read_text())
    if src.get("split") not in {"dev", "holdout", "all"}:
        parser.error("Unrecognized report split")
    if src["versions"] != floor.versions() or src["through"] != 8 or src["batch"] != 32:
        raise ValueError(
            "Checker requires full family reports with --batch 32 and matching toolchain"
        )
    cache = collect.CACHE / "scores" / src["binary"]
    targets = {}
    for name in src["targets"]:
        print(name, flush=True)
        targets[name] = check_package(cache, name, src["split"])
    totals = {
        k: sum((t[k] for t in targets.values()), Counter()) for k in next(iter(targets.values()))
    }
    assert totals["all_families"]["offered"] == src["overall"]["offered"]
    assert totals["projected_hints"]["offered"] == src["projected"]["0"]["offered"]
    report = dict(
        command=shlex.join(["python3", "bench/everyday/confirm.py", *sys.argv[1:]]),
        binary=src["binary"],
        rubric="changed-tokens-v1",
        versions=floor.versions(),
        split=src["split"],
        overall=totals,
        targets=targets,
    )
    print(totals)
    run.save(path.with_name(path.stem + "-verified.json"), report)


if __name__ == "__main__":
    main()
