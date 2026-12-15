"""Verify the stored 0.4 results without running Cargo or executing projects."""

from pathlib import Path
from statistics import median
import sys

if not __debug__:
    raise SystemExit("Run the score replay without Python optimization flags.")

folder = Path(__file__).resolve().parent
sys.path.insert(0, str(folder.parents[1]))
import evaluate as e

receipt = e.load(folder / "scorecard.json")
assert receipt["revision"] == "25cbf57c393d4a20d2d313728fe699e5667d0038", "code revision"
actual = e.fresh_results(folder, True)
actual["evaluation"] = "fresh"
e.merge(actual, e.evidence(folder, True), "live")
assert actual == receipt["fresh_evaluation"]
published = e.published_package(e.load(folder / "published.json"), actual["binary"], actual["rustc"])
assert published == receipt["published_archive"]
upstream = e.contracts(folder / "upstream.json", "upstream", 40, actual["binary"], actual["rustc"])
assert upstream["counts"] == receipt["upstream_compile_only"]
for version in ("0.3.0", "0.4.0"):
    dev = e.load(folder / f"dev-{version}.json")
    replay = e.load(folder / f"dev-{version}-verified.json")
    totals = receipt["development"][version]
    assert dev["binary"] == replay["binary"] == totals["binary"]
    assert dev["split"] == replay["split"] == "dev"
    assert dev["overall"] == totals["grouped"]
    assert replay["overall"] == totals["verified"]
    for field in ("cases", "errors", "read", "offered"):
        assert sum(t[field] for t in dev["targets"].values()) == dev["overall"][field]
    assert replay["overall"]["all_families"]["offered"] == dev["overall"]["offered"]
assert receipt["development"]["0.4.0"]["binary"] == actual["binary"]

hosts = receipt["platform_measurements"]
assert {x["id"] for x in hosts} == {x["id"] for x in receipt["platform_checks"]}
assert all(x["conclusion"] == "success" for x in receipt["platform_checks"])
assert all(x["safety"] == actual["live"]["safety_passed"] for x in hosts)
assert len(hosts) == 3
workspaces = [host["workspace"] for host in hosts if "workspace" in host]
assert len(workspaces) == 2
for series in workspaces + [receipt["local_workspace"]]:
    for key, times in series["samples_ms"].items():
        assert series["median_ms"][key] == median(times)
        assert len(times) == (3 if key.endswith("warm") else 1)
    assert series["normal_bytes"] > 0 and series["scratch_bytes"] > 0

for kind, record in receipt["selected_target_timing"].items():
    assert record["command"].endswith(" -- " + kind)
    assert record["elapsed_ms"] == receipt["local_workspace"]["median_ms"][kind]
    stages = record["elapsed_by_step_ms"]
    assert len(stages["ordinary_tests"]) == len(stages["documentation"]) == 4
    totals = {key: sum(values) for key, values in stages.items()}
    assert totals == record["total_by_step_ms"]
    assert sum(totals.values()) + record["unattributed_ms"] == record["elapsed_ms"]

units = receipt["unit_only_comparison"]
assert units["signature_passed"] and units["separate_doc_failed"] and units["restored"]
assert units["passed"] == 268 and units["new_unit_failures"] == 18
assert units["new_full_failures"] == receipt["paired_workspace"]["new"]["new_failures_in_reorder"]
assert len(units["tool_warm_ms"]) == len(units["cargo_warm_ms"]) == 3

observations = e.load(folder / "guard-observations.json")
assert observations["after"] == receipt["revision"]
guards = list(observations["cases"].values())
assert len(guards) == 17 and sum(g["before"] is not None for g in guards) == 9
assert sum(g["before"][0]["resource_still_held"] for g in guards if g["before"]) == 6
for case in guards:
    for edit in (case["before"] or []) + case["after"]:
        held = edit["resource_still_held"]
        assert held != edit["offered_when_tested"]
        assert edit["failures_when_tested"] == int(held)
        assert edit["passed_when_tested"] == int(not held)
results = [edit for g in guards for edit in g["after"]]
assert len(results) == 15
assert all(x["kind"] == "Measure" and x["tier"] == "review" for x in results)
assert all(not x["resource_still_held"] for x in results)

trials = e.load(folder / "paired-trials.json")
assert trials["old"] == observations["before"] and trials["split"] == "dev"
pairs = trials["pairs"]
assert len(pairs) == 15 and len({(x["name"], x["i"]) for x in pairs}) == 15
assert all(x["old"]["choices"] == x["new"]["choices"] for x in pairs)
for version, calls in (("old", 56), ("new", 49)):
    assert sum(x[version]["cargo"] for x in pairs) == calls
    assert all(x[version]["wall"] > 0 for x in pairs)

targets = actual["technical_targets"]
assert len(targets) == 23 and all(isinstance(v, bool) for v in targets.values())
print("The recorded measurements agree with the 0.4.0 scorecard at", receipt["revision"][:7])
print(sum(targets.values()), "of", len(targets), "technical targets met")
for name, passed in targets.items():
    if not passed:
        print("  Missed", name)
