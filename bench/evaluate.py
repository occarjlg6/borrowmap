"""Print the archived scorecard or run live checks in ignored storage.

No arguments reads aggregates only. --gate always builds the current checkout,
runs behavioral oracles, validates the scoring code and measures W1-W5.
Only --repeat --holdout --singletons --gate also gates the protected datasets.
Use --repeat on a trusted evaluation machine, with an independent operator for
--holdout. Cargo can run build scripts from the selected packages.
"""

import argparse
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BENCH = ROOT / "bench"
DAILY = BENCH / "everyday" / "results"
HARD = BENCH / "hard"
RELEASE = ROOT / "cli/target/release/cargo-borrowmap"
sys.path.insert(0, str(BENCH))
from cost import RUBRIC, UNRATED
from safety.run import ALL_CASES
from safety import history
from real import overlap
from scale import published
ARCHIVE = BENCH / "results/v4"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def require(condition, label):
    if not condition:
        raise ValueError(f"Inconsistent benchmark data: {label}")


def scorecard(daily, verified, hard, singles=None):
    """Distinguish diagnostic removal from a successful isolated check."""
    require(daily["binary"] == hard["binary"] == verified["binary"], "build mismatch")
    require(daily["split"] == hard["split"] == verified["split"], "split mismatch")
    require(daily["versions"] == verified["versions"] and daily["versions"]["rustc"] == hard["rustc"],
            "replay toolchain")
    components = [daily, verified, hard] + ([singles] if singles else [])
    rubric = daily.get("rubric", "legacy")
    require(all(c.get("rubric", "legacy") == rubric for c in components), "mixed cost rubrics")
    h = hard["runs"]["default"]
    d = daily["overall"]
    replay = verified["overall"]
    checked = replay["all_families"]
    require(checked["offered"] == d["offered"], "number of replayed proposals")
    require(checked["clean"] <= d["offered"] <= d["cases"], "case totals")
    require(h["alone"]["errors"] == h["together"]["errors"], "workspace errors")
    for key in ["cases", "errors", "read", "offered", "cheapest", "worse", "new"]:
        require(d[key] == sum(s[key] for s in daily["targets"].values()), key)
    if singles is not None:
        require(daily["binary"] == singles["binary"], "singleton build")
        require(daily["split"] == singles["split"], "singleton split")
        require(singles["versions"] == daily["versions"] and singles["through"] == daily["through"],
                "singleton toolchain or families")
        require(singles["batch"] == 1, "singleton batch")
        require(singles["overall"]["wait_n"] == d["cases"], "one timing per mutation")
        require(singles["overall"]["errors"] == d["errors"], "singleton error totals")
    sample = singles["overall"] if singles else d
    wait = sample["wait_median_s"]
    individual = h["alone"]
    gates = {
        "everyday_read": sample["read"] == sample["errors"],
        "everyday_offered": sample["offered"] >= 0.90 * sample["cases"],
        "everyday_cheapest": sample["cheapest"] >= 0.85 * sample["cases"],
        "everyday_worse": sample["worse"] <= 0.05 * sample["cases"],
        "everyday_single_wait": wait <= 2 if singles else None,
        "hard_read": individual["read"] == h["together"]["read"] == individual["errors"],
        "hard_offered": individual["offered"] >= 0.50 * individual["errors"],
        "hard_guidance": individual["no_offer_unexplained"] == h["together"]["no_offer_unexplained"] == 0,
        "hard_cheapest": individual["cheapest"] >= 0.4 * individual["errors"],
        "hard_single_wait": individual["wait"] <= 5,
        "hard_offer_parity": h["offered_mismatches"] == 0,
    }
    return {
        "rubric": rubric,
        "split": daily["split"],
        "binary": daily["binary"],
        "rustc": hard["rustc"],
        "everyday_grouped": d,
        "everyday_isolated_replay_of_grouped_offers": checked,
        "compiler_hint_replay": replay["projected_hints"],
        "everyday_singletons": sample if singles else None,
        "hard_solo": individual,
        "hard_workspace": h["together"],
        "technical_targets": gates if daily["split"] == "holdout" else None,
    }


def run(*cmd):
    # The benchmark collects timings and artifacts from one default location.
    env = dict(os.environ)
    for var in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"]:
        env.pop(var, None)
    subprocess.run(cmd, check=True, cwd=ROOT, env=env, stdout=sys.stderr)


def fresh_results(out, singles):
    return scorecard(load(out / "everyday.json"), load(out / "everyday-verified.json"),
                     load(out / "hard.json"), load(out / "single.json") if singles else None)


def repeat(holdout, singles, resume):
    split = "holdout" if holdout else "dev"
    out = BENCH / ".cache" / split
    out.mkdir(parents=True, exist_ok=True)
    daily, hard, panel = (out / n for n in ("everyday.json", "hard.json", "single.json"))
    runner = (sys.executable, "bench/everyday/run.py")
    extra = ["--resume"] if resume else []
    run(*runner, "--collect", "--floor", "--out", out / "baseline.json")
    run(*runner, "--split", split, "--out", daily, *extra)
    run(sys.executable, "bench/everyday/confirm.py", "--report", daily)
    run(sys.executable, "bench/hard/run.py", "--split", split, "--output", hard)
    if singles:
        run(*runner, "--split", split, "--batch", "1", "--out", panel, *extra)
    result = fresh_results(out, singles)
    (out / "scorecard.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def validate_timings(case, sample):
    """Check each paired observation before accepting a performance summary."""
    warm = ["check", "borrowmap", "show"]
    cold = ["clean"] if case in ("W4", "W5", "W6") else []
    expected = cold + ["first-broken"] + warm * 20
    runs = sample["runs"]
    require([tag for tag, _ in runs] == expected, f"{case} incomplete timing pairs")
    medians, latency = {}, {}
    for name in dict.fromkeys(expected):
        rows = [data for tag, data in runs if tag == name]
        require(all(row.keys() == rows[0].keys() and {"time_s", "rustc"} <= row.keys()
                    and all(type(v) in (float, int) and math.isfinite(v) and v >= 0 for v in row.values())
                    for row in rows), f"{case} inconsistent {name} readings")
        medians[name] = {k: statistics.median(row[k] for row in rows) for k in rows[0]}
        if name in warm:
            times = sorted(row["time_s"] for row in rows)
            # For 20 ordered observations, the nearest-rank 95th percentile is the 19th.
            latency[name] = {"n": len(rows), "p95_s": times[18]}
        if name == "show":
            require(all(row["rustc"] == 0 for row in rows), f"{case} preview called rustc")
    require(medians == sample["medians"] and latency == sample["latency"],
            f"{case} timing summary disagrees with observations")


def scale_targets(rows):
    require(set(rows) == {"W1", "W2", "W3", "W4", "W5"}, "incomplete scale panel")
    timings = {case: result["medians"] for case, result in rows.items()}
    w1, w3, w4 = timings["W1"]["borrowmap"], timings["W3"]["borrowmap"], timings["W4"]
    first = w4["first-broken"]
    return {
        "store": w1["rustc"] <= 6 and w1["time_s"] < 0.70,
        "many_consumers": w3["rustc"] <= 17 and w3["time_s"] < 2.4,
        "warm_clean": w4["clean"]["time_s"] < 0.30 and w4["clean"]["scratch_mb"] == 0,
        "warm_first": first["time_s"] < 1.8 and first["first_output_s"] < 0.35,
        "scratch_retained": first["scratch_mb"] < 10,
        "tokio_serde": timings["W5"]["borrowmap"]["time_s"] < 2,
        "instant_show": all(t["show"]["time_s"] < 0.05 and t["show"]["rustc"] == 0
                            for t in timings.values()),
    }


def qualification(row):
    """Independently rederive the decision from the observation, without using its label."""
    if not row["offered"]:
        require(not row["compiles"] and row["behavior"] == "no_offer", "invalid missing offer")
        return "no_offer"
    if not row["compiles"] or row["behavior"] != "passed":
        return "failed"
    estimated, reference = row.get("estimated_cost"), row.get("reference_cost")
    require(type(estimated) is int and 0 <= estimated <= UNRATED and
            type(reference) is int and 0 <= reference < UNRATED and
            type(row.get("same_as_hint")) is bool, "missing cost or hint comparison")
    if row["same_as_hint"]:
        return "same_as_hint"
    if estimated == UNRATED:
        return "unrated"
    return "above_reference" if estimated > reference else "qualified"


def contracts(path, name, size, digest, rustc, *, prior=False):
    panel = load(path)
    require(panel["panel"] == name and panel["binary"] == digest and panel["rubric"] == RUBRIC
            and panel["rustc"] == rustc, f"{name} build, compiler or rubric")
    rows = panel["rows"]
    counts = panel["counts"]
    require(len(rows) == len({row["id"] for row in rows}) == size == counts["errors"],
            f"{name} corpus")
    require(counts["read"] == sum(row["read"] for row in rows) == size, f"{name} coverage")
    require(counts["offered"] == sum(row["offered"] for row in rows), f"{name} offers")
    if name != "upstream":
        require(all(row["qualified"] is (qualification(row) == "qualified") for row in rows),
                f"{name} qualification contradicts underlying data")
        passed = sum(row["behavior"] == "passed" and row["compiles"] for row in rows)
        require(passed == counts["behavior_passed"] and counts["regressions"] == counts["offered"] - passed,
                f"{name} behavioral counts")
        require(prior or not counts["regressions"], f"{name} behavioral regression")
        require(counts["novel_within_cost_and_tested"] == sum(row["qualified"] for row in rows),
                f"{name} qualified count")
    return panel


def quickfix_comparison(panel, analyzer):
    """Compare exact resulting bytes. Missing ranges and command edits are unknown."""
    require(panel["corpus"] == analyzer["corpus"], "quick fix corpus mismatch")
    indexed = {r["id"]: r for r in analyzer["rows"]}
    require(len(indexed) == len(analyzer["rows"]) and
            set(indexed) == {r["id"] for r in panel["rows"]}, "quick fix case IDs")
    counts = dict(comparable=0, with_edit=0, identical_after=0, qualified_distinct=0)
    for row in panel["rows"]:
        candidate = indexed[row["id"]]
        if not candidate["matched"] or candidate["unsupported"]:
            continue
        counts["comparable"] += 1
        counts["with_edit"] += bool(candidate["edits"])
        identical = row.get("after_sha256") in candidate["edits"]
        counts["identical_after"] += identical
        counts["qualified_distinct"] += bool(row["qualified"] and not identical)
    return {"analyzer": analyzer["version"], **counts}


def previous_run(out, current, rustc):
    """Keep earlier failures visible, without ever exempting the candidate."""
    earlier = {}
    digest = load(out / "original-reductions.json")["binary"]
    for panel in current:
        require(digest != panel["binary"], "duplicate before and after build")
        name = panel["panel"]
        old = contracts(out / f"original-{name}.json", name, len(panel["rows"]), digest, rustc, prior=True)
        require(old["corpus"] == panel["corpus"] and
                {r["id"] for r in panel["rows"]} == {r["id"] for r in old["rows"]},
                f"{name} changed between runs")
        earlier[name] = old["counts"]
    return {"binary": digest, **earlier}


def historical_safety(data, digest, rustc, *, prior=False):
    require(data["binary"] == digest and data["rustc"] == rustc, "safety history build")
    counts = history.outcomes(data["rows"])
    require(data["outputs"] == counts, "safety history summary")
    indexed = {r["id"]: r for r in data["rows"]}
    mixed = [indexed[key] for key in history.MIXED]
    public = [indexed[key] for key in history.LIBRARIES]
    if not prior:
        require(counts == {"preserved": len(history.OUTPUTS)}, "lost or changed expected output")
        require(all(r["offered"] and r["observed_errors"] == r["remaining"] for r in mixed),
                "incorrect reported errors")
        require(all(r["proposed"] and not r["offered"] for r in public), "library change accepted")
        require(indexed["links"]["exit"] == 0, "unrelated symlink failure")
    return {"outputs": counts, "mixed": mixed, "library_edits": public, "links_exit": indexed["links"]["exit"]}


def previous_technical(out, digest, rustc):
    """Use the same estimator for the reviewed CLI, with no release exemption."""
    hard = {}
    for split in ("holdout", "all"):
        old = load(out / f"original-hard-{split}.json")
        now = load(out / ("hard.json" if split == "holdout" else "hard-all.json"))
        require(old["binary"] == digest and old["rustc"] == rustc and old["rubric"] == RUBRIC
                and old["split"] == now["split"] == split and old["corpus"] == now["corpus"]
                and old["verified"] == now["verified"], f"hard {split} before/after inputs")
        hard[split] = old
    earlier = load(out / "original-everyday.json")
    current = load(out / "everyday.json")
    require(earlier["versions"] == current["versions"] and earlier["batch"] == current["batch"]
            and earlier["through"] == current["through"] and earlier["targets"].keys() == current["targets"].keys()
            and all(earlier["targets"][name][k] == entry[k] for name, entry in current["targets"].items()
                    for k in ("cases", "errors")), "everyday before/after inputs")
    previous = scorecard(earlier, load(out / "original-everyday-verified.json"), hard["holdout"])
    return {"everyday_grouped": earlier["overall"],
            "everyday_isolated_replay_of_grouped_offers": previous["everyday_isolated_replay_of_grouped_offers"],
            "hard_solo": previous["hard_solo"], "hard_all": hard["all"]["runs"]["default"]}


def review_overlap(panel, digest, version):
    """Do not silently count missing, duplicate or unmeasurable quick fixes."""
    require(panel["binary"] == digest and panel["version"] == version, "review comparison build")
    rows = panel["rows"]
    require(sorted(r["id"] for r in rows) == overlap.ELIGIBLE, "review comparison case IDs")
    counts = overlap.summarize(overlap.pooled(panel))
    require(counts == panel["counts"], "review comparison counts")
    result = {"analyzer": version, **counts}
    if panel.get("editor_repeats"):
        result["with_edits_by_run"] = [sum(bool(r["edits"]) for r in data["rows"])
                                       for data in [panel, *panel["editor_repeats"]]]
    return result


def published_package(data, digest, rustc):
    require(data["binary"] == digest and data["rustc"] == rustc, "W6 build")
    result = data["samples"]["W6"]
    require(result["package"] == published.NAME and result["sha256"] == published.SHA256
            and result["restored"] and result["package_files"] > 0, "W6 archive round trip")
    validate_timings("W6", result)
    return {k: v for k, v in result.items() if k != "runs"}


def production_sample(*panels):
    """Report the review's stricter target separately from behavioral coverage."""
    total = sum(p["counts"]["errors"] for p in panels)
    passing = sum(p["counts"]["behavior_passed"] for p in panels)
    qualified = sum(p["counts"]["novel_within_cost_and_tested"] for p in panels)
    require(total == 20 and qualified <= passing <= total, "project change panel size")
    return {"cases": total, "behavior_passed": passing, "qualified": qualified,
            "required": 9, "meets_45_percent": qualified * 100 >= 45 * total}


def evidence(out, protected, archived=False):
    paired = load(out / "scale.json")
    for case, sample in paired["samples"].items():
        validate_timings(case, sample)
    digest = paired["binary"]
    rustc = paired["rustc"]
    oracle = load(out / "safety.json")
    require(oracle["binary"] == digest and sorted(oracle["passed"]) == sorted(ALL_CASES)
            and not oracle["failed"],
            "behavior or workspace regression")
    panel = contracts(out / "real.json", "reductions", 40, digest, rustc)
    changes = contracts(out / "changes.json", "changes", 10, digest, rustc)
    repeat_panel = contracts(out / "replication.json", "replication", 10, digest, rustc)
    result = {
        "binary": digest, "rubric": RUBRIC, "rustc": rustc,
        "safety_passed": len(oracle["passed"]), "behavioral_contracts": panel["counts"],
        "change_analogues": changes["counts"], "replication": repeat_panel["counts"],
        "combined_project_examples": production_sample(changes, repeat_panel),
        "project_outcomes": dict(Counter(qualification(r) for p in (changes, repeat_panel) for r in p["rows"])),
        "scale": {k: v["medians"] for k, v in paired["samples"].items()},
        "latency": {k: v["latency"] for k, v in paired["samples"].items()},
        "extra_warm_disk_run": {k: paired["samples"][k]["extra_warm_disk_run"] for k in ("W4", "W5")},
        "technical_targets": scale_targets(paired["samples"]),
    }
    # These are development regressions. A CLI offering nothing cannot
    # clear this gate, and passing it does not constitute a release trial.
    result["technical_targets"]["contract_coverage"] = panel["counts"]["behavior_passed"] >= 24
    result["technical_targets"]["changes_coverage"] = changes["counts"]["behavior_passed"] >= 5
    result["technical_targets"]["replication_coverage"] = repeat_panel["counts"]["behavior_passed"] >= 5
    if protected:
        result["technical_targets"]["project_changes_qualified"] = (
            result["combined_project_examples"]["meets_45_percent"]
        )
        total = load(out / "hard-all.json")
        require(total["binary"] == digest and total["rubric"] == RUBRIC and total["rustc"] == rustc,
                "hard build, compiler or rubric")
        rows = total["runs"]["default"]
        result["hard_all"] = rows
        result["technical_targets"]["hard_complete_panel"] = (
            rows["offered_mismatches"] == 0 and
            all(r["errors"] == r["read"] == 34 and r["offered"] >= 24 and
                not r["no_offer_unexplained"] for r in [rows["alone"], rows["together"]])
        )
    if archived:
        upstream = contracts(out / "upstream.json", "upstream", 40, digest, rustc)
        result["upstream_compile_only"] = upstream["counts"]
        analyzer = load(out / "analyzer.json")
        result["quickfix_comparison"] = quickfix_comparison(panel, analyzer)
        actions = load(out / "review-actions.json")
        result["review_overlap"] = review_overlap(actions, digest, analyzer["version"])
        earlier = previous_run(out, [panel, changes, repeat_panel, upstream], rustc)
        earlier.update(previous_technical(out, earlier["binary"], rustc))
        prior_history, current_history = load(out / "original-history.json"), load(out / "history.json")
        earlier["safety_comparison"] = historical_safety(prior_history, earlier["binary"], rustc, prior=True)
        result["safety_comparison"] = historical_safety(current_history, digest, rustc)
        result["without_structured_edits"] = overlap.behavior_without_edits(
            prior_history, current_history, {"rows": overlap.pooled(actions)})
        result["previous_build"] = earlier
        result["published_package"] = published_package(load(out / "published.json"), digest, rustc)
    return result


def live(protected):
    out = BENCH / ".cache" / "live"
    out.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256(RELEASE.read_bytes()).hexdigest()
    runner = sys.executable
    for directory in ["bench/everyday", "bench/field", "bench/tests"]:
        run(runner, "-B", "-m", "unittest", "discover", "-s", directory)
    run(runner, "bench/safety/run.py", RELEASE, "--output", out / "safety.json")
    run(runner, "bench/real/run.py", "--binary", RELEASE, "--output", out / "real.json")
    run(runner, "bench/real/run.py", "--binary", RELEASE, "--changes", "--output", out / "changes.json")
    run(runner, "bench/real/run.py", "--binary", RELEASE, "--replication", "--output", out / "replication.json")
    run(runner, "bench/scale/run.py", RELEASE, "--repeats", "20", "--output", out / "scale.json")
    if protected:
        run(runner, "bench/hard/run.py", "--split", "all", "--output", out / "hard-all.json")
    result = evidence(out, protected)
    require(digest == result["binary"] == hashlib.sha256(RELEASE.read_bytes()).hexdigest(),
            "build changed during gate")
    return result


def merge(result, current, key):
    if "binary" in result:
        require(result["binary"] == current["binary"] and result["rustc"] == current["rustc"]
                and result["rubric"] == RUBRIC, "gate build, compiler or independent rubric")
    result["technical_targets"].update(current.pop("technical_targets"))
    result[key] = current


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeat", action="store_true", help="Build and measure the dev split")
    parser.add_argument("--holdout", action="store_true", help="Use protected cases for an evaluation")
    parser.add_argument("--singletons", action="store_true", help="Also time each mutation separately")
    parser.add_argument("--resume", action="store_true", help="Reuse matching raw mutation measurements")
    parser.add_argument("--gate", action="store_true", help="Run live safety, scorer and scale checks")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Assertions must be enabled")
    if args.repeat and args.gate and not (args.singletons and args.holdout):
        parser.error("For a protected gate use --repeat --holdout --singletons --gate")
    if not args.repeat and (args.holdout or args.singletons or args.resume):
        parser.error("Use --repeat to select fresh evaluations")
    if args.repeat or args.gate:
        run("cargo", "build", "--release", "--locked", "--manifest-path", "cli/Cargo.toml")
    if args.repeat:
        result = repeat(args.holdout, args.singletons, args.resume)
        result["evaluation"] = "fresh" if not args.resume else "replayed where cached"
    elif args.gate:
        result = {"evaluation": "live smoke and scale only", "technical_targets": {}}
    else:
        if ARCHIVE.is_dir():
            result = fresh_results(ARCHIVE, True)
            merge(result, evidence(ARCHIVE, True, archived=True), "archive")
        else:
            result = scorecard(load(DAILY / "holdout-final.json"),
                               load(DAILY / "holdout-final-verified.json"),
                               load(HARD / "holdout-final.json"), load(DAILY / "holdout-singletons.json"))
        result["evaluation"] = "archived measurements only"
    if args.gate:
        merge(result, live(args.repeat), "live")
    print(json.dumps(result, indent=2))
    if args.gate and not all(result["technical_targets"].values()):
        sys.exit(1)


if __name__ == "__main__":
    main()
