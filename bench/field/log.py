#!/usr/bin/env python3
"""A local Gate 1 study. Record one ownership error at a time."""
import argparse
import datetime as dt
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cost

PRIVATE = Path(__file__).resolve().parent / "private"


def first_accepted(path, index):
    report = json.loads(path.read_bytes())
    if not isinstance(report, dict) or report.get("schema") not in (3, 4) or report.get("audit"):
        raise ValueError("Expected a schema 3 or 4 compiler report, not an audit.")
    cases = report["cases"]
    if not isinstance(cases, list) or not 1 <= index <= len(cases):
        raise ValueError("No such report case. Use --missed for an unreported error.")
    case = cases[index - 1]
    code = case.get("code") or "unknown"
    if not re.fullmatch(r"E[0-9]{4}", code):
        code = "unknown"
    for fix in case["fixes"]:
        if fix["check"] == "ok" and (report.get("schema") == 3 or fix.get("number")):
            edits = fix.get("edits")
            if not isinstance(edits, list) or not edits or not all(
                isinstance(e, dict) and isinstance(e.get("before"), str)
                and isinstance(e.get("replacement"), str) for e in edits
            ):
                raise ValueError("Expected text edits for a checked fix.")
            return code, cost.classify(edits)
    return code, None


def observation(args, today):
    if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,31}", args.incident):
        raise ValueError("Use a short lowercase incident alias, e.g. work01.")
    if not 1 <= len(args.chosen.strip()) <= 120 or not args.chosen.isprintable():
        raise ValueError("Use a short, single-line remedy description.")
    if args.case < 1 or bool(args.report) == bool(args.missed):
        raise ValueError("Supply either a report or --missed CODE, and a positive case number.")
    if args.report:
        code, top = first_accepted(args.report, args.case)
    elif re.fullmatch(r"E[0-9]{4}|unknown", args.missed):
        code, top = args.missed, None
    else:
        raise ValueError("Use an error code such as E0502 or unknown.")
    if top is not None and not args.rustc:
        raise ValueError("Did rustc print the first accepted fix? Supply --rustc yes or no.")
    times = (args.check_seconds, args.borrowmap_seconds)
    if times != (None, None) and not all(
        t is not None and math.isfinite(t) and t >= 0 for t in times
    ):
        raise ValueError("Supply both nonnegative, finite durations or neither.")
    # Only the code and class came from the report. Never serialize the report,
    # its path, diagnostic IDs, rendered text, edits, commands or test output.
    return {
        "incident": args.incident, "date": today.isoformat(), "case": args.case,
        "read": bool(args.report), "code": code, "first_class": top, "rubric": "changed-tokens-v1",
        "chosen": args.chosen.strip(), "reference_class": args.reference,
        "printed_by_rustc": args.rustc == "yes" if top is not None else None,
        "changed": args.changed, "voluntary": args.voluntary,
        "insight": args.insight == "yes",
        "timing": list(times) if times[0] is not None else None,
    }


def metrics(rows, start, today):
    incidents = {row["incident"] for row in rows}
    timed = {}
    for row in rows:
        key, times = row["incident"], row["timing"]
        if times and timed.setdefault(key, times) != times:
            raise ValueError("Use one timing pair per incident.")
    waits = [elapsed - baseline for baseline, elapsed in timed.values()]
    offered = [r for r in rows if r["first_class"] is not None]
    cheapest = [r for r in offered if r["first_class"] <= r["reference_class"]]
    worse = [r for r in offered if r["first_class"] == 4 and r["reference_class"] != 4]
    # One edit can clear many diagnostics. Count it at most once per incident.
    changed = {r["incident"] for r in rows if r["changed"]}
    insights = {r["incident"] for r in rows if r["insight"]}
    returns = {r["incident"] for r in rows if r["voluntary"]}
    elapsed = (today - start).days if start else None
    status = "not started" if start is None else "observing"
    if elapsed is not None and elapsed >= 14 and rows:
        if not insights:
            status = "stop signal"
        elif len(changed) >= 3 and returns:
            status = "go signal"
        else:
            status = "review"
    return {
        "errors": len(rows),
        "Read": sum(row["read"] for row in rows),
        "Offered": len(offered),
        "Cheapest": len(cheapest),
        "Unrated": sum(r["first_class"] == cost.UNRATED for r in offered),
        "Worse": len(worse),
        "New": sum(not r["printed_by_rustc"] for r in cheapest),
        "Wait": round(median(waits), 6) if waits else None,
        "timed_incidents": len(waits),
        "gate1": {
            "started": start.isoformat() if start else None,
            "elapsed_days": elapsed,
            "incidents": len(incidents),
            "changed_edits": len(changed),
            "voluntary_returns": len(returns),
            "new_information": len(insights),
            "status": status,
        },
    }


def write(path, data, replace=False):
    # Publish only complete JSON. New records refuse an existing destination.
    with tempfile.NamedTemporaryFile(dir=PRIVATE, delete=False) as f:
        temp = Path(f.name)
    try:
        temp.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        if replace:
            os.replace(temp, path)
        else:
            os.link(temp, path)
    except FileExistsError:
        raise ValueError(f"{path.name} already exists. The original was kept.") from None
    finally:
        temp.unlink(missing_ok=True)


def run(args, today):
    if PRIVATE.is_symlink():
        raise ValueError("Refusing a linked study directory.")
    PRIVATE.mkdir(mode=0o700, exist_ok=True)
    begun = PRIVATE / "start.json"
    if args.command == "start":
        write(begun, today.isoformat())
    start = dt.date.fromisoformat(json.loads(begun.read_bytes())) if begun.exists() else None
    rows = [json.loads(p.read_bytes()) for p in PRIVATE.glob("error-*.json")]
    if args.command == "add":
        if not start:
            raise ValueError("Run start before logging the first incident.")
        row = observation(args, today)
        if row["voluntary"] and not any(r["incident"] != row["incident"] for r in rows):
            raise ValueError("Voluntary return requires a previous, distinct incident.")
        rows.append(row)
        kind = "case" if row["read"] else "missed"
        path = PRIVATE / f"error-{args.incident}-{kind}-{args.case}.json"
    result = metrics(rows, start, today)
    if args.command == "add":
        write(path, row)
    write(PRIVATE / "metrics.json", result, replace=True)
    return result


def parser():
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(dest="command", required=True)
    commands.add_parser("start", help="start the two-week study once")
    commands.add_parser("summary", help="refresh metrics and Gate 1 progress")
    add = commands.add_parser("add", help="record one real compiler error")
    add.add_argument("incident", help="anonymous alias, same for all errors in this check")
    add.add_argument("report", type=Path, nargs="?", help="target/borrowmap/latest.json")
    add.add_argument("--missed", metavar="CODE", help="unreported error, e.g. E0502")
    add.add_argument("--case", type=int, default=1, help="1-based case or missed-error index")
    add.add_argument("--chosen", required=True, help="short remedy description, no code")
    add.add_argument("--class", dest="reference", type=int, required=True, choices=range(6))
    add.add_argument("--rustc", choices=["yes", "no"], help="did rustc print the first fix?")
    add.add_argument("--insight", choices=["yes", "no"], required=True,
                     help="did BorrowMap tell you something new beyond rustc?")
    add.add_argument("--changed", action="store_true", help="BorrowMap changed your edit")
    add.add_argument("--voluntary", action="store_true", help="unprompted return")
    add.add_argument("--check-seconds", type=float)
    add.add_argument("--borrowmap-seconds", type=float)
    return cli


if __name__ == "__main__":
    cli = parser()
    try:
        print(json.dumps(run(cli.parse_args(), dt.date.today()), indent=2))
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as err:
        cli.error(str(err))
