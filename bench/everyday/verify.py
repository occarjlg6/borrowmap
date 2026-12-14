"""Reproduce the cohort screen's positives in isolation, including every compiler suggestion."""

import sys
import json
from collections import Counter

import collect
import sample


def load(name):
    if name == "just":
        # Use the pinned archive for the proposal list, even if a concurrent
        # measurement is temporarily editing the active working copy.
        import prepare

        root = collect.CACHE / "pristine" / "just"
        prepare.unpack(name, collect.PINS[name][name], root)
        groups = collect.mutate.proposals(root, name)
        permitted = {r["id"] for rows in groups.values() for r in rows[:45]}
        entries = [
            r
            for r in map(json.loads, (collect.CACHE / "just.jsonl").read_text().splitlines())
            if r["id"] in permitted
        ]
        assert len(entries) == len(permitted)
        return [r for r in entries if "errors" in r]
    path = collect.CACHE / "floor" / (name + ".jsonl")
    rows = list(map(json.loads, path.read_text().splitlines()))
    screen = collect.CACHE / "screen" / (name + ".jsonl")
    expected = {
        row["id"]
        for record in map(json.loads, screen.read_text().splitlines())
        for row in record["rows"]
    }
    if len(rows) != len(expected) or expected != {row["id"] for row in rows}:
        raise RuntimeError(f"{name} has not finished independent verification")
    return [r for r in rows if "errors" in r]


def eligible(name):
    rows = load(name)
    for row in rows:
        if row["kind"] == "closure":
            row["cost"] = 1
    return rows


def generate(name):
    if name == "just":
        collect.just_individual()
        return
    root, _, args = collect.config(name)
    assert not sample.check(root, args)[1], name
    input_file = collect.CACHE / "screen" / (name + ".jsonl")
    out = collect.CACHE / "floor" / (name + ".jsonl")
    out.parent.mkdir(exist_ok=True)
    records = (
        {r["id"] for r in map(json.loads, out.read_text().splitlines())} if out.exists() else set()
    )
    seen = 0
    with out.open("a") as f:
        for record in map(json.loads, input_file.read_text().splitlines()):
            for row in record["rows"]:
                if row["id"] in records:
                    continue
                actual = sample.trial(root, args, row)
                print(
                    json.dumps(actual or dict(id=row["id"], skip=row["kind"])), file=f, flush=True
                )
                seen += 1
                if seen % 10 == 0:
                    print(name, seen, "checked individually", flush=True)
    assert not sample.check(root, args)[1], name


if __name__ == "__main__":
    for name in sys.argv[1:] or collect.TARGETS:
        generate(name)
        good = eligible(name)
        print(
            name,
            len(good),
            sum(len(r["errors"]) for r in good),
            Counter(r["kind"] for r in good),
            flush=True,
        )
