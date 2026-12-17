"""Measure private Cargo artifact retention without touching an existing target.

Run with a release binary. The optional --serde-json path must be a trusted
local checkout with its locked dependencies cached. No network is needed.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import time

MIB = 1024**2
RUNS = {"check": [], "tests": ["--verify-tests"], "audit": ["audit"],
        "matrix": ["audit", "--matrix", "--max-configs", "3", "--matrix-timeout", "900"]}


def project(root, multi):
    members = ["stock", "shop"] if multi else ["stock"]
    root.mkdir()
    prefix = root / "stock" if multi else root
    if multi:
        (root / "Cargo.toml").write_text('[workspace]\nmembers=["stock","shop"]\nresolver="2"\n')
    for name in members:
        crate = root / name if multi else root
        (crate / "src").mkdir(parents=True)
        dependency = '[dependencies]\nstock={path="../stock"}\n' if name == 'shop' else ''
        (crate / "Cargo.toml").write_text(
            f'[package]\nname="{name}"\nversion="0.1.0"\nedition="2021"\n'
            f'[features]\npremium=[]\n{dependency}')
    (prefix / "build.rs").write_text('fn main() {}\n')
    (prefix / "src/lib.rs").write_text('''//! ```
//! assert_eq!(stock::size("stock".into()), 5);
//! ```
pub fn size(s: String) -> usize { length(s.clone()) }
fn length(s: String) -> usize { s.len() }
#[cfg(feature="premium")] pub fn premium() -> usize { 8 }
#[test] fn exact() { assert_eq!(size("shop".into()), 4); }
''')
    if multi:
        (root / "shop/src/main.rs").write_text('fn main() { println!("{}", stock::size("hi".into())); }\n')
        (root / "shop/tests").mkdir()
        (root / "shop/tests/stock.rs").write_text(
            '#[test] fn exact() { assert_eq!(stock::size("shop".into()),4); }\n')


def measure(folder):
    total = 0
    counted = set()
    for path, _, files in os.walk(folder):
        for item in files:
            try:
                meta = (Path(path) / item).lstat()
            except FileNotFoundError:
                continue
            key = meta.st_dev, meta.st_ino
            if key not in counted:
                total += meta.st_size
                counted.add(key)
    return total


def facts(report):
    def baseline(obj):
        tests = obj.get("tests") or {}
        return (obj.get("ok"), tests.get("summary"), obj.get("audit_counts"))
    return (baseline(report), [(c.get("code"), c.get("title"),
            [(f.get("check"), f.get("permission")) for f in c.get("fixes", [])])
            for c in report["cases"]],
            [(r["status"], baseline(r)) for r in report.get("matrix", {}).get("rows", [])])


def sample(cmd, root, env, scratch):
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as error:
        start = time.monotonic()
        process = sp.Popen(cmd, cwd=root, env=env, stdout=output, stderr=error)
        peak = 0
        try:
            while process.poll() is None:
                peak = max(peak, measure(scratch))
                try:
                    process.wait(timeout=0.05)
                except sp.TimeoutExpired:
                    pass
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait()
        elapsed = time.monotonic() - start
        output.seek(0)
        error.seek(0)
        if process.returncode:
            raise RuntimeError((cmd, process.returncode, error.read()[-1500:], output.read(1024)))
        report = json.load(output)
    return report, elapsed, max(peak, report["scratch_bytes"] + report["scratch_evicted_bytes"])


def compare_builds(binary, base, root, env, limit):
    """Compare the same two test-verified builds, cold and warm."""
    expected = None
    scratch = root / "target/borrowmap/scratch"
    log = base / "rebuilds"
    alternatives = {
        "separate": [[], ["--features", "stock/premium"]],
        "matrix": [["--matrix", "--max-configs", "2"]]
    }
    for mode, steps in alternatives.items():
        sp.run([binary, "clean"], cwd=root, env=env, check=True, stdout=sp.DEVNULL)
        for seq in ("cold", "warm"):
            log.write_bytes(b"")
            measured = []
            peak = tests = 0
            seconds = 0.0
            for flags in steps:
                cmd = [binary, "audit", "--verify-tests", "--json", "--offline",
                       "--cache-mib", str(limit), *flags]
                report, elapsed, used = sample(cmd, root, env, scratch)
                seconds += elapsed
                peak = max(peak, used)
                tests += sum(t["command"].startswith("cargo test ") for t in report["trace"])
                if mode == "matrix":
                    assert not report["matrix"]["partial"]
                    rows = report["matrix"]["rows"]
                    assert len(rows) == 2
                else:
                    rows = [report]
                for row in rows:
                    fixes = sorted(
                        (f["patch"], f["check"], f["tests_verdict"], f["tests"]["after"])
                        for c in report["cases"] for f in c["fixes"]
                        if mode == "separate" or f["configuration"] == row["name"]
                    )
                    assert fixes and row["tests"]["passed"] > 0
                    measured.append((row["active_features"], row["tests"]["by_kind"], fixes))
            if expected is None:
                expected = measured
                assert len(expected) == 2 and expected[0][0] != expected[1][0]
            assert measured == expected, (mode, seq, measured, expected)
            kept = measure(scratch)
            assert kept == report["scratch_bytes"] and kept <= limit * MIB
            print(json.dumps(dict(job=mode, run=seq, seconds=round(seconds, 3),
                                  crates_compiled=log.stat().st_size, test_commands=tests,
                                  peak=peak, retained=kept)), flush=True)


def experiment(binary, base, project_name, root, env, limit):
    scratch = root / 'target/borrowmap/scratch'
    log = base / "rebuilds"
    for job, flags in RUNS.items():
        sp.run([binary, 'clean'], cwd=root, env=env, check=True, stdout=sp.DEVNULL)
        expected = None
        for seq in ("cold", "warm", "low"):
            # Measure low-storage mode from a clean start too. Its pre-run
            # cleanup of a pre-existing cache is covered separately.
            if seq == "low":
                sp.run([binary, 'clean'], cwd=root, env=env, check=True, stdout=sp.DEVNULL)
            log.write_bytes(b'')
            options = ['--cache-mib', str(limit)] if seq != "low" else ["--low-storage"]
            cmd = [binary, *flags, '--offline', '--json', *options]
            report, elapsed, peak = sample(cmd, root, env, scratch)
            if job == "matrix":
                assert not report["matrix"]["partial"], "Use a larger matrix timeout for slow machines"
            actual = facts(report)
            if expected is not None:
                assert expected == actual, (job, seq, expected, actual)
            expected = actual
            kept = measure(scratch)
            assert kept == report['scratch_bytes'], (kept, report.get("scratch_warning"))
            assert kept <= (0 if seq == 'low' else limit*MIB), kept
            assert seq != "low" or not scratch.exists()
            print(json.dumps(dict(project=project_name, job=job, run=seq, seconds=round(elapsed, 3),
                                  crates_compiled=log.stat().st_size, peak=peak, retained=kept,
                                  findings=len(report["cases"]), tests=report.get("tests", {}).get("summary"))),
                  flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    project_type = parser.add_mutually_exclusive_group()
    project_type.add_argument("--serde-json", type=Path)
    project_type.add_argument("--compare-matrix", action="store_true",
                              help="compare separate and combined verified audits of a two-crate workspace")
    parser.add_argument("--budget", type=int, default=256)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    env = dict(os.environ)
    for k in ("CARGO_BUILD_BUILD_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_INCREMENTAL",
              "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG", "BORROWMAP_CACHE_MIB"):
        env.pop(k, None)
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp).resolve()
        source = base / "wrapper.rs"
        source.write_text(r'''
use std::{env,fs::OpenOptions,io::Write,process::Command};
fn main() {
    let mut args=env::args_os().skip(1);
    let rustc=args.next().unwrap();
    let rest=args.collect::<Vec<_>>();
    if rest.iter().any(|a| a.to_string_lossy().ends_with(".rs")) {
        OpenOptions::new().append(true).create(true).open(env::var_os("BM_COUNT").unwrap())
            .unwrap().write_all(b".").unwrap();
    }
    std::process::exit(Command::new(rustc).args(rest).status().unwrap().code().unwrap_or(1));
}
''')
        wrapper = base / ("count.exe" if os.name == 'nt' else "count")
        sp.run(["rustc", source, "-o", wrapper], cwd=base, check=True)
        env.update(RUSTC_WRAPPER=str(wrapper), BM_COUNT=str(base / "rebuilds"),
                   XDG_STATE_HOME=str(base / "state"))
        if args.compare_matrix:
            dest = base / "multi"
            project(dest, True)
            compare_builds(binary, base, dest, env, args.budget)
        elif args.serde_json:
            dest = base / "serde_json"
            shutil.copytree(args.serde_json, dest, symlinks=True,
                            ignore=shutil.ignore_patterns("target", ".git"))
            experiment(binary, base, "serde_json", dest, env, args.budget)
        else:
            for name in ("small", "multi"):
                project(base / name, name == "multi")
                experiment(binary, base, name, base / name, env, args.budget)


if __name__ == "__main__":
    main()
