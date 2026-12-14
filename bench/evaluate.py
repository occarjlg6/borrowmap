"""Verify the stored scorecard, or rerun the independent checks in ignored storage.

The no-argument mode reads aggregate scores only and does not compile anything.
Use --repeat on a trusted evaluation machine, with an independent operator for
--holdout. Cargo can run build scripts from the selected packages.
"""

import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BENCH = ROOT / "bench"
DAILY = BENCH / "everyday" / "results"
HARD = BENCH / "hard"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def require(condition, label):
    if not condition:
        raise ValueError(f"Inconsistent benchmark data: {label}")


def scorecard(daily, verified, hard, singles=None):
    """Distinguish diagnostic removal from a successful isolated check."""
    require(daily["binary"] == hard["binary"] == verified["binary"], "build mismatch")
    require(daily["split"] == hard["split"] == verified["split"], "split mismatch")
    require(daily["versions"]["rustc"] == hard["rustc"], "toolchain")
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


def repeat(holdout, singles):
    split = "holdout" if holdout else "dev"
    out = BENCH / ".cache" / split
    out.mkdir(parents=True, exist_ok=True)
    daily, verified, hard, panel = (
        out / name for name in ("everyday.json", "everyday-verified.json", "hard.json", "single.json")
    )

    def run(*cmd):
        subprocess.run(cmd, check=True, cwd=ROOT, stdout=sys.stderr)

    run("cargo", "build", "--release", "--locked", "--manifest-path", "cli/Cargo.toml")
    runner = (sys.executable, "bench/everyday/run.py")
    run(*runner, "--collect", "--floor", "--out", out / "baseline.json")
    run(*runner, "--split", split, "--out", daily)
    run(sys.executable, "bench/everyday/confirm.py", "--report", daily)
    run(sys.executable, "bench/hard/run.py", "--split", split, "--output", hard)
    if singles:
        run(*runner, "--split", split, "--batch", "1", "--out", panel)
    result = scorecard(load(daily), load(verified), load(hard), load(panel) if singles else None)
    (out / "scorecard.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeat", action="store_true", help="Build and measure the dev split")
    parser.add_argument("--holdout", action="store_true", help="Use protected cases for an evaluation")
    parser.add_argument("--singletons", action="store_true", help="Also time each mutation separately")
    parser.add_argument("--gate", action="store_true", help="Fail if any technical target is missed or unknown")
    args = parser.parse_args()
    if args.repeat:
        if args.gate and not (args.singletons and args.holdout):
            parser.error("A fresh --gate needs --holdout and --singletons")
        result = repeat(args.holdout, args.singletons)
    else:
        if args.holdout or args.singletons:
            parser.error("Use --repeat to select fresh evaluations")
        result = scorecard(
            load(DAILY / "holdout-final.json"),
            load(DAILY / "holdout-final-verified.json"),
            load(HARD / "holdout-final.json"),
            load(DAILY / "holdout-singletons.json"),
        )
    print(json.dumps(result, indent=2))
    if args.gate and not all(result["technical_targets"].values()):
        sys.exit(1)


if __name__ == "__main__":
    main()
