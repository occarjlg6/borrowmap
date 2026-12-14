"""Measure runtime and record reports in a private cache, before aggregation."""

from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess as sp
import time

import collect
import floor
import sample

BINARY = Path(__file__).resolve().parents[2] / "cli/target/release/cargo-borrowmap"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def snapshot(binary):
    # All invocations in a run use the same release build, even if a
    # development build finishes while the benchmark is running.
    data = binary.read_bytes()
    target = collect.CACHE / "bin" / digest(data) / "cargo-borrowmap"
    target.parent.mkdir(exist_ok=True, parents=True)
    if not target.exists():
        target.write_bytes(data)
        target.chmod(0o700)
    if digest(target.read_bytes()) != target.parent.name:
        raise RuntimeError("Unexpected CLI binary in .cache")
    return target


def invoke(binary, root, args, through):
    t = time.monotonic()
    p = sp.run(
        [binary, "--json", "--max-family", str(through), "--", "--locked", "--offline", *args],
        cwd=root,
        capture_output=True,
        timeout=1800,
    )
    elapsed = time.monotonic() - t
    if p.returncode not in (0, 1, 3):
        raise RuntimeError(p.stderr.decode(errors="replace")[-2000:])
    report = json.loads(p.stdout)
    if report.get("schema") not in (3, 4):
        raise RuntimeError("The benchmark needs schema 3 or 4 JSON")
    return elapsed, report


def batches(root, rows, size):
    groups = collect.buckets(rows, collect.Locations(root), size)
    accounted = {r["id"] for b in groups for r in b}
    groups.extend([r] for r in rows if r["id"] not in accounted)
    return groups


def matches(rows, errors):
    expected = Counter(tuple(span) for r in rows for span in r["errors"])
    return all(m["spans"] for m in errors) and expected == Counter(
        tuple(sample.causes(m)) for m in errors
    )


def record_key(name, ids, through):
    return digest(json.dumps([name, ids, through, floor.versions()]).encode())


def run(binary, name, rows, through, resume, cache):
    ids = [r["id"] for r in rows]
    key = record_key(name, ids, through)
    target = cache / (key + ".json")
    root, _, args = collect.config(name)
    if resume and target.is_file():
        record = json.loads(target.read_text())
    else:
        with collect.changes(root, rows):
            reference_time, errors = sample.check(root, args)
            if matches(rows, errors):
                print(name, len(rows), "running", flush=True)
                actual_time, report = invoke(binary, root, args, through)
                record = dict(check=reference_time, cli=actual_time, report=report, ids=ids)
            elif len(rows) == 1:
                raise RuntimeError(
                    f"Isolated diagnostic changed for {ids[0]}. Regenerate the floor."
                )
            else:
                record = {"split": True}
        temp = target.with_suffix(".tmp")
        temp.write_text(json.dumps(record))
        temp.replace(target)
    if record.get("split"):
        mid = len(rows) // 2
        for half in [rows[:mid], rows[mid:]]:
            yield from run(binary, name, half, through, resume, cache)
        return
    print(name, len(rows), "measured", round(record["cli"], 2), flush=True)
    yield key, rows, record


def evaluate(binary, name, split, through=8, size=32, limit=None, resume=False):
    root, _, args = collect.config(name)
    rows = floor.select(name, split)[:limit]
    cache = collect.CACHE / "scores" / binary.parent.name
    cache.mkdir(parents=True, exist_ok=True)
    if sample.check(root, args)[1] or invoke(binary, root, args, through)[1]["cases"]:
        raise RuntimeError(f"Expected a clean baseline for {name}")
    for group in batches(root, rows, size):
        yield from run(binary, name, group, through, resume, cache)
