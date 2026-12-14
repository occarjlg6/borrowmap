"""Rebuild or score the independent everyday benchmark."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from collections import defaultdict
import json
import os
from pathlib import Path
import shlex
import sys

import collect
import floor
import measure
import prepare
import score
import verify

HERE = Path(__file__).parent.resolve()
RESULTS = HERE / "results"


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, indent=2) + "\n")
    temp.replace(path)
    print(path, flush=True)


def manifest(names):
    for name in names:
        holdout = {r["id"] for r in floor.select(name, "holdout")}
        for row in floor.select(name, "all"):
            # No source text, locations, replacements, or project paths.
            yield dict(
                crate=name,
                id=row["id"],
                split="holdout" if row["id"] in holdout else "dev",
                reference=row["cost"],
                errors=[e[-1] for e in row["errors"]],
                hints=[
                    [hint["error"], hint["mark"], hint["status"], hint.get("restores", False)]
                    for hint in row["hints"]
                ],
            )


def score_all(args):
    build = measure.snapshot(args.binary)
    groups = defaultdict(list)
    result = dict(
        command=shlex.join(["python3", "bench/everyday/run.py", *sys.argv[1:]]),
        binary=build.parent.name,
        rubric="changed-tokens-v1",
        versions=floor.versions(),
        batch=args.batch,
        split=args.split,
        through=args.through,
    )
    # Run different package roots concurrently. Members sharing a target
    # directory must always run sequentially.
    jobs = defaultdict(list)
    for name in args.only:
        jobs[collect.config(name)[0]].append(name)

    def package(names):
        accumulated = []
        for name in names:
            root, _, _ = collect.config(name)
            for key, rows, record in measure.evaluate(
                build, name, args.split, args.through, args.batch, args.limit, args.resume
            ):
                accumulated.extend(score.scores(root, key, rows, record, args.through))
            print(
                name,
                floor.stats(
                    [s for f, s in accumulated if s["crate"] == name and f == args.through]
                ),
                flush=True,
            )
        return accumulated

    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        for output in pool.map(package, jobs.values()):
            for family, s in output:
                groups[family].append(s)
    final = groups[args.through]
    result.update(
        overall=floor.stats(final),
        targets={n: floor.stats([s for s in final if s["crate"] == n]) for n in args.only},
        projected={f: floor.stats(scores) for f, scores in groups.items() if f < args.through},
    )
    return result


def positive(text):
    n = int(text)
    if n < 1:
        raise argparse.ArgumentTypeError("Expected a positive integer")
    return n


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--collect",
        action="store_true",
        help="Prepare pinned crates and collect compiler baselines first",
    )
    parser.add_argument(
        "--floor", action="store_true", help="Summarize compiler baselines and skip BorrowMap"
    )
    parser.add_argument("--only", nargs="+", choices=collect.TARGETS, default=collect.TARGETS)
    parser.add_argument("--split", choices=["dev", "holdout", "all"], default="dev")
    parser.add_argument("--limit", type=positive, help="First N mutations per selected target")
    parser.add_argument(
        "--batch",
        type=positive,
        default=32,
        help="Maximum independent mutations per package invocation",
    )
    parser.add_argument("--through", type=int, choices=range(9), default=8)
    parser.add_argument(
        "--workers", type=positive, default=1, help="Independent package roots in parallel"
    )
    parser.add_argument("--binary", type=Path, default=measure.BINARY)
    parser.add_argument(
        "--resume",
        action="store_true",
        help="Reuse complete reports for the identical build, toolchain and group",
    )
    parser.add_argument("--out", type=Path, help="Write aggregate JSON here")
    args = parser.parse_args()
    if __debug__ is False:
        parser.error("Assertions must be enabled")
    if len(set(args.only)) != len(args.only):
        parser.error("Each target may be listed once")
    os.environ.setdefault("CARGO_BUILD_JOBS", "2")
    os.environ.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")
    experiment = (
        set(args.only) != set(collect.TARGETS)
        or args.limit is not None
        or args.batch != 32
        or args.through != 8
    )
    destination = collect.CACHE / "results" if experiment else RESULTS
    if args.collect:
        prepare.prepare(args.only)
        for name in args.only:
            if name != "just":
                collect.collect(name)
            verify.generate(name)
    if args.floor:
        result = floor.summary(args.only)
        result["command"] = shlex.join(["python3", "bench/everyday/run.py", *sys.argv[1:]])
        path = args.out or destination / "baseline.json"
        save(path, result)
        records = list(manifest(args.only))
        path.with_suffix(".jsonl").write_text("".join(json.dumps(r) + "\n" for r in records))
    else:
        result = score_all(args)
        path = args.out or destination / f"{args.split}.json"
        save(path, result)
        print(result["overall"])


if __name__ == "__main__":
    main()
