"""Generate independent-function cohorts. Run the compiler before the product."""

import argparse
from bisect import bisect_right
from collections import defaultdict
from contextlib import contextmanager
import json
from pathlib import Path
import re
import time

import mutate
import sample

CACHE = Path(__file__).parent.resolve() / ".cache"
PINS = json.loads(Path(__file__).with_name("pins.json").read_text())
TARGETS = [n for members in PINS.values() for n, p in members.items() if p["args"] is not None]


def config(name):
    group, members = next((g, m) for g, m in PINS.items() if name in m)
    root = CACHE / "src" / group
    member = root / name if len(members) > 1 else root
    args = ["-p", name + "@" + members[name]["version"], *members[name]["args"]]
    return root, member, args


class Locations:
    """A cohort permits one edit between adjacent function declarations."""

    def __init__(self, root):
        self.root = root
        self.table = {}

    def key(self, file, line):
        if file not in self.table:
            path = self.root / file
            if not path.is_file():
                return None
            self.table[file] = [
                i
                for i, row in enumerate(path.read_text().splitlines(), 1)
                if re.search(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*fn\s+\w+", row
                )
            ]
        idx = bisect_right(self.table[file], line)
        return (file, idx) if idx > 0 else None


def prepare(root, member, name):
    proposals = mutate.proposals(member, name)
    for group in proposals.values():
        for r in group:
            r["file"] = str((member / r["file"]).relative_to(root))
    return proposals


def buckets(rows, locs, size=48):
    batches, used = [], []
    for row in rows:
        key = locs.key(row["file"], row["line"])
        if key is None or row["before"].count("\n") != row["after"].count("\n"):
            continue
        slot = next((i for i, s in enumerate(used) if len(s) < size and key not in s), len(used))
        if slot == len(used):
            batches.append([])
            used.append(set())
        batches[slot].append(row)
        used[slot].add(key)
    return batches


@contextmanager
def changes(root, rows):
    saved = {}
    changed = {}
    try:
        for r in sorted(rows, key=lambda x: -x["offset"]):
            p = root / r["file"]
            if p not in saved:
                changed[p] = saved[p] = p.read_bytes()
            changed[p] = sample.substitute(changed[p], r)
        for p, data in changed.items():
            p.write_bytes(data)
        yield saved
    finally:
        for p, data in saved.items():
            p.write_bytes(data)


def diagnose(rows, errors, locations):
    keys = {locations.key(r["file"], r["line"]): r["id"] for r in rows}
    by_id = defaultdict(list)
    for m in errors:
        if not m["spans"]:
            return None
        file, line, _, _ = sample.causes(m)
        key = locations.key(file, line)
        if key not in keys:
            return None
        by_id[keys[key]].append(m)
    return by_id


def screen(root, args, locs, rows):
    if not rows:
        return []
    while rows:
        with changes(root, rows):
            _, errors = sample.check(root, args)
        if not errors:
            return []
        indexed = diagnose(rows, errors, locs)
        if indexed is None:
            # Reject a single ambiguous attribution; retry smaller batches.
            if len(rows) == 1:
                return []
            mid = len(rows) // 2
            return screen(root, args, locs, rows[:mid]) + screen(root, args, locs, rows[mid:])
        excluded = {i for i, msgs in indexed.items() if not all(sample.ownership(m) for m in msgs)}
        if excluded:
            rows = [r for r in rows if r["id"] not in excluded]
            continue
        # Drop silent edits and verify the resulting cohort on its own.
        reduced = [r for r in rows if r["id"] in indexed]
        if len(reduced) != len(rows):
            rows = reduced
            continue
        return reduced
    return []


def collect(name):
    root, member, args = config(name)
    elapsed, original = sample.check(root, args)
    assert not original, name
    locs = Locations(root)
    groups = prepare(root, member, name)
    groupset = CACHE / "screen"
    groupset.mkdir(exist_ok=True)
    file = groupset / (name + ".jsonl")
    done = set()
    if file.exists():
        done = {r["key"] for r in map(json.loads, file.read_text().splitlines())}
    print("start", name, elapsed, len(done), flush=True)
    total = (
        sum(len(r["rows"]) for r in map(json.loads, file.read_text().splitlines()))
        if file.exists()
        else 0
    )
    with file.open("a") as f:
        # Fixed caps keep pathological giant bodies from consuming the budget.
        # Neither the ranker nor the model is involved in this selection.
        for kind in ["clone", "loop", "iter", "as_ref", "closure", "swap", "call"]:
            cap = (
                300
                if name == "syn" and kind == "clone"
                else 130 if kind in ("clone", "loop", "iter") else 45
            )
            for b, rows in enumerate(buckets(groups.get(kind, [])[:cap], locs)):
                if b >= 6:
                    break
                key = f"{kind}:{b}"
                if key in done:
                    continue
                start = time.monotonic()
                results = screen(root, args, locs, rows)
                total += len(results)
                print(json.dumps(dict(key=key, rows=results)), file=f, flush=True)
                print(
                    name,
                    key,
                    len(rows),
                    len(results),
                    total,
                    round(time.monotonic() - start, 1),
                    flush=True,
                )


def just_individual():
    root, _, args = config("just")
    assert not sample.check(root, args)[1]
    out = CACHE / "just.jsonl"
    groups = mutate.proposals(root, "just")
    done = {json.loads(s)["id"] for s in out.read_text().splitlines()} if out.exists() else set()
    with out.open("a") as f:
        for kind in ["iter", "loop", "clone", "as_ref", "swap", "closure", "call"]:
            for mutation in groups.get(kind, [])[:45]:
                if mutation["id"] in done:
                    continue
                result = sample.trial(root, args, mutation)
                print(json.dumps(result or dict(id=mutation["id"], skip=kind)), file=f, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("crates", nargs="*")
    opts = p.parse_args()
    for name in opts.crates or TARGETS:
        if name == "just":
            just_individual()
        else:
            collect(name)
