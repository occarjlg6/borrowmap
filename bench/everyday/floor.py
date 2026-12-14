"""Per-mutation metrics for the compiler-only comparator."""

import hashlib
from statistics import median
import subprocess as sp

from collect import TARGETS
import verify


def select(name, split):
    # Assign the third before invoking the product, across each target.
    cases = sorted(
        verify.eligible(name),
        key=lambda r: hashlib.sha256(("borrowmap-split-v1:" + r["id"]).encode()).hexdigest(),
    )
    held = (len(cases) + 2) // 3
    if split == "holdout":
        return cases[:held]
    if split == "dev":
        return cases[held:]
    return cases


def stats(scores):
    names = ("errors", "read", "offered", "cheapest", "worse", "new", "exact")
    result = {"cases": len(scores)}
    for k in names:
        result[k] = sum(s[k] for s in scores)
    result["unrated"] = sum(s.get("unrated", False) for s in scores)
    for k in names[1:]:
        denominator = result["errors" if k == "read" else "cases"]
        result[k + "_pct"] = round(100 * result[k] / denominator, 1) if denominator else None
    dts = {s["batch"]: s["wait"] for s in scores if "batch" in s}
    result["wait_median_s"] = round(median(dts.values()), 3) if dts else None
    result["wait_n"] = len(dts)
    return result


def versions():
    return dict(
        rustc=sp.check_output(["rustc", "--version"], text=True).strip(),
        cargo=sp.check_output(["cargo", "--version"], text=True).strip(),
    )


def summary(names=TARGETS):
    result = {"versions": versions()}
    for split in ["dev", "holdout", "all"]:
        counts = []
        parts = {}
        for name in names:
            rows = select(name, split)
            summary_counts = []
            for row in rows:
                hints = row["hints"]
                summary_counts.append(
                    dict(
                        errors=len(row["errors"]),
                        hints=len(hints),
                        compiled=sum(h["status"] == "ok" for h in hints),
                        external=sum(h["status"] == "external" for h in hints),
                        offered=any(h["status"] == "ok" for h in hints),
                        exact=any(h.get("restores") and h["status"] == "ok" for h in hints),
                        reference_copy=row["cost"] == 4,
                    )
                )
            counts.extend(summary_counts)
            parts[name] = counter(summary_counts)
            if name == "just":
                parts["just_first_five"] = counter(
                    [
                        c
                        for row, c in zip(rows, summary_counts)
                        if row["kind"] not in ["call", "closure"]
                    ]
                )
        result[split] = dict(overall=counter(counts), targets=parts)
    return result


def counter(rows):
    if not rows:
        return {"cases": 0}
    return {"cases": len(rows), **{k: sum(r[k] for r in rows) for k in rows[0]}}
