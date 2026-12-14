"""One score per mutation. The ordered report, not this script, chooses the fix."""

from collections import Counter
from pathlib import Path
import sys
import sample

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cost


def offered(fix):
    return fix["check"] == "ok" and isinstance(fix.get("number"), int) and fix["number"] > 0


def identify(case):
    pin = next(p for p in case["pins"] if p["primary"])
    return pin["file"], pin["line"], pin["col"], case["code"]


def after(root, rows, edits, omit=None):
    """Apply edits to the exact UTF-8 bytes for comparison, in memory only."""
    data = {}
    for row in sorted(rows, key=lambda r: -r["offset"]):
        if row is omit:
            continue
        file = row["file"]
        if file not in data:
            data[file] = (root / file).read_bytes()
        data[file] = sample.substitute(data[file], row)
    for edit in sorted(edits, key=lambda e: -e["start"]):
        file = edit["file"]
        if file not in data:
            path = (root / file).resolve()
            if not path.is_relative_to(root.resolve()) or path.suffix != ".rs":
                raise ValueError(f"Unexpected file {file}")
            data[file] = path.read_bytes()
        a, b = edit["start"], edit["end"]
        if data[file][a:b] != edit["before"].encode():
            raise ValueError("CLI edit does not match the candidate input")
        data[file] = data[file][:a] + edit["replacement"].encode() + data[file][b:]
    # Ignore files unchanged from the maintainers' revision.
    return {f: d for f, d in data.items() if d != (root / f).read_bytes()}


def match_cases(rows, record):
    cases = record["report"]["cases"]
    by_span = {}
    for i, row in enumerate(rows):
        for err in row["errors"]:
            key = tuple(err)
            if by_span.setdefault(key, i) != i:
                raise ValueError("Diagnostics alias between functions. Use --batch 1")
    counts = Counter(tuple(err) for row in rows for err in row["errors"])
    matched = [[] for row in rows]
    for case in cases:
        key = identify(case)
        if counts[key] > 0 and case["kind"] != "other":
            counts[key] -= 1
            matched[by_span[key]].append(case)
    return zip(rows, matched)


def scores(root, batch, rows, record, through):
    for row, relevant in match_cases(rows, record):
        # Use the first accepted recommendation in actual CLI order across
        # the diagnostics for an edit. Do not select the best retroactively.
        accepted = [f for c in relevant for f in c["fixes"] if offered(f)]
        effects = {}
        for family in range(through + 1):
            first = next((f for f in accepted if f["family"] <= family), None)
            result = dict(
                id=row["id"],
                crate=row["crate"],
                kind=row["kind"],
                errors=len(row["errors"]),
                read=len(relevant),
                offered=bool(first),
                cheapest=False,
                worse=False,
                new=False,
                exact=False,
                unrated=False,
            )
            if family == through:
                result.update(batch=batch, wait=record["cli"] - record["check"])
            if first:
                rank, copying = cost.measure(first["edits"])
                cheapest = rank <= row["cost"]
                if id(first) not in effects:
                    changed = after(root, rows, first["edits"])
                    exact = changed == after(root, rows, [], omit=row)
                    from_hint = first["origin"] == "rustc" or any(
                        changed == after(root, rows, s["edits"])
                        for c in relevant
                        for s in c["suggestions"]
                    )
                    effects[id(first)] = exact, from_hint
                exact, from_hint = effects[id(first)]
                result.update(
                    cheapest=cheapest,
                    worse=copying and row["cost"] != 4,
                    unrated=rank == cost.UNRATED,
                    new=cheapest and not from_hint,
                    exact=exact,
                )
            yield family, result
