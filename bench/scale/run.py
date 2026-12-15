"""Paired local Cargo/BorrowMap measurements. No network or edits to the checkout."""
import argparse
import hashlib
import json
import math
import os
import shutil
import statistics
import subprocess as sp
import tempfile
import time
from pathlib import Path

if __package__:
    from . import published
else:
    import published

ROOT = Path(__file__).resolve().parents[2]
STORE = ROOT / 'cli/fixtures/store-workspace'
EXTERNAL = {"W4": "json-syn", "W5": "tokio-serde"}


def project(directory, case):
    if case == "W6":
        return published.unpack(directory)
    if case in EXTERNAL:
        shutil.copytree(Path(__file__).parent / EXTERNAL[case], directory,
                        ignore=shutil.ignore_patterns("target"))
        if case == "W5":
            # Ordinary dependencies, an unrelated broken path, and package
            # manager links must coexist in a mixed-language checkout.
            (directory / "node_modules").mkdir()
            (directory / "node_modules/wire").symlink_to("../wire", target_is_directory=True)
            (directory / "unused-link").symlink_to("missing")
        return directory / "src/main.rs"
    if case in ('W1', 'W3'):
        shutil.copytree(STORE, directory, ignore=shutil.ignore_patterns('target'))
        if case == 'W3':
            members = ['store', 'app']
            for i in range(10):
                name = f'client_{i}'
                members.append(name)
                path = directory / name
                (path / 'src').mkdir(parents=True)
                (path / 'Cargo.toml').write_text(f"""[package]
name = "{name}"
version = "0.1.0"
edition = "2021"
[dependencies]
store = {{ path = "../store" }}
""")
                # One shared, genuinely used API, plus about 6,500 lines across the consumers.
                (path / 'src/lib.rs').write_text('use store::Catalog;\n' + ''.join(
                    f'pub fn item_{k}(c: &Catalog) -> Option<&u32> {{\n    c.find("sku_{k}")\n}}\n'
                    for k in range(217)))
            (directory / 'Cargo.toml').write_text(
                f'[workspace]\nmembers = {json.dumps(members)}\nresolver = "2"\n')
        return directory / 'app/src/report.rs'
    assert case == 'W2', f'Unknown case {case}'
    (directory / 'src').mkdir(parents=True)
    (directory / 'Cargo.toml').write_text('[package]\nname = "paired"\nversion = "0.1.0"\n'
                                         'edition = "2021"\n')
    path = directory / 'src/main.rs'
    # W2 times real grouped alternatives and previews. An explicit drop is
    # now a protected release. Keep its refusal covered in verification.rs.
    path.write_text('fn main() { let _n: u32 = false; }\n' + ''.join(
        f'fn test_{k}(s: String) {{ let _ = std::hint::black_box(s); println!("{{s}}"); }}\n' for k in range(6)))
    return path


def size(d):
    # A sampled peak is a lower bound. Temporary artifacts may disappear
    # during the walk. Report logical lengths even on a COW filesystem.
    total = 0
    for root, _, files in os.walk(d):
        for name in files:
            try:
                total += (Path(root) / name).stat().st_size
            except FileNotFoundError:
                continue
    return round(total / 1e6, 3)


def disk_sample(cmd, cwd, scratch, env):
    # Keep the sampler out of the timing runs. This extra warm run covers
    # both the temporary dependency seeds and the retained build products.
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        peak = 0
        with sp.Popen(cmd, cwd=cwd, env=env, stdout=output, stderr=errors) as proc:
            while proc.poll() is None:
                peak = max(peak, size(scratch))
                time.sleep(0.01)
            errors.seek(0)
            err = errors.read()
            assert proc.returncode == 1 and not err, err.decode()
        output.seek(0)
        data = json.load(output)
        assert data["cases"]
        retained = size(scratch)
        return {"sampled_peak_mb": max(retained, peak), "retained_mb": retained,
                "seed_units": data["seeded_units"]}


def tails(results):
    result = {}
    for name in ("check", "borrowmap", "show"):
        times = sorted(row["time_s"] for tag, row in results if tag == name)
        result[name] = {"n": len(times), "p95_s": times[math.ceil(0.95 * len(times)) - 1]}
    return result


def paired(binary, base, case, repeats):
    project_dir = base / case
    source = project(project_dir, case)
    output = project_dir / 'target/borrowmap'
    counter = base / 'rustc-count'
    wrapper = base / 'count'
    wrapper.write_text('#!/bin/sh\necho 1 >> "$BM_COUNT"\nexec "$@"\n')
    wrapper.chmod(0o700)
    env = dict(os.environ, RUSTC_WRAPPER=str(wrapper), BM_COUNT=str(counter),
               XDG_STATE_HOME=str(base / 'state'), CARGO_TERM_COLOR='never')
    env.pop('CARGO_TARGET_DIR', None)
    env.pop('CARGO_BUILD_BUILD_DIR', None)
    env.pop('CARGO_BUILD_TARGET_DIR', None)
    results = []
    check = ['cargo', 'check', '--offline', '--workspace', '--keep-going']
    bm = [binary, '--offline', '--workspace']
    if case == "W6":
        original = published.inputs(project_dir)
        check.extend(published.FLAGS)
        bm.extend(published.FLAGS)

    def measure(command, label, expected):
        counter.write_text('')
        start = time.perf_counter()
        proc = sp.Popen(command, cwd=project_dir, env=env, stdout=sp.PIPE, stderr=sp.PIPE)
        first = None
        if label == 'first-broken':
            # Scope now precedes the diagnosis. Timing the first line would
            # credit a status message before Cargo had a result.
            while True:
                line = proc.stdout.readline()
                assert line, 'No incremental diagnostic'
                if b'error[' in line:
                    first = time.perf_counter() - start
                    break
        out, err = proc.communicate()
        wall = time.perf_counter() - start
        if proc.returncode != expected:
            raise RuntimeError(f'{case} {label} returned {proc.returncode}: {err.decode()}\n{out[:200]}')
        row = dict(time_s=round(wall, 4), rustc=len(counter.read_text().splitlines()))
        if first is not None:
            row['first_output_s'] = round(first, 4)
        if command[0] == binary and 'show' not in command:
            report = json.loads((output / 'latest.json').read_text())
            if '--json' in command:
                assert not err and json.loads(out) == report, 'Machine mode must stay pure'
            assert report['baseline'] == 'workspace-locked'
            if expected:
                assert any(f.get('number') for c in report['cases'] for f in c['fixes'])
            if case == 'W3':
                assert any(len(f.get('verified_dependents', [])) == 12 and f.get('number')
                           for c in report['cases'] for f in c['fixes']), 'Lost consumer coverage'
            row.update(seed_units=report['seeded_units'], scratch_mb=size(output / 'scratch'))
        return row

    if case in EXTERNAL or case == "W6":
        measure(check, 'warmup', 0)
        clean = measure([*bm, '--json'], 'clean', 0)
        assert not (output / 'scratch').exists()
        results.append(('clean', clean))
        if case == "W6":
            assert original == published.inputs(project_dir), "Changed inputs after warmup"
            published.introduce_move(source)
            broken = published.inputs(project_dir)
        else:
            assert source.read_text().count('use_val(msg);') == 1
            source.write_text(source.read_text().replace('use_val(msg);', 'use_val(msg);\n    println!("{msg}");'))
    measure(check, 'warmup', 101)
    measure(check, 'warmup', 101)
    results.append(('first-broken', measure(bm, 'first-broken', 1)))
    for _ in range(repeats):
        source.touch()
        results.append(('check', measure(check, 'check', 101)))
        source.touch()
        results.append(('borrowmap', measure([*bm, '--json'], 'borrowmap', 1)))
        preview = measure([binary, 'show', '1'], 'show', 0)
        assert preview['rustc'] == 0
        results.append(('show', preview))
    medians = {}
    for label, row in results:
        medians[label] = {k: statistics.median(r[k] for tag, r in results if tag == label) for k in row}
    result = {'medians': medians, 'latency': tails(results), 'runs': results}
    if case == "W5":
        assert (project_dir / "unused-link").is_symlink()
        assert (project_dir / "node_modules/wire").is_symlink()
        assert not (output / "scratch/node_modules").exists()
        assert not (output / "scratch/unused-link").is_symlink()
    if case in EXTERNAL or case == "W6":
        result["extra_warm_disk_run"] = disk_sample([*bm, '--json'], project_dir,
                                                   output / 'scratch', env)
    if case == "W6":
        assert broken == published.inputs(project_dir), "Analysis changed inputs"
        report = json.loads((output / 'latest.json').read_bytes())
        assert [c["code"] for c in report["cases"]] == ["E0382"]
        sp.run([binary, "apply", "1", "--report", report["report_id"]],
               cwd=project_dir, check=True, env=env, capture_output=True, timeout=120)
        measure(check, "restored", 0)
        assert original == published.inputs(project_dir), "First patch differs from upstream"
        result.update(package=published.NAME, sha256=published.SHA256,
                      restored=True, package_files=len(original))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--cases', nargs='+', choices=['W1', 'W2', 'W3', 'W4', 'W5', 'W6'],
                        default=['W1', 'W2', 'W3', 'W4', 'W5'])
    parser.add_argument('--repeats', type=int, default=5)
    parser.add_argument('--output', type=Path)
    opt = parser.parse_args()
    if not __debug__ or opt.repeats < 1:
        parser.error('Assertions must be enabled and repeats must be positive')
    if len(set(opt.cases)) != len(opt.cases):
        parser.error('Choose each workload once')
    if os.name == 'nt':
        parser.error('The compiler invocation counter requires a POSIX host')
    data = {'binary': hashlib.sha256(opt.binary.read_bytes()).hexdigest(), 'rustc': sp.check_output(['rustc', '-V'], text=True).strip(), 'samples': {}}
    with tempfile.TemporaryDirectory() as td:
        for case in opt.cases:
            result = paired(opt.binary.resolve(), Path(td), case, opt.repeats)
            data['samples'][case] = result
            print(case, json.dumps(result['medians']), flush=True)
            if opt.output:
                opt.output.parent.mkdir(exist_ok=True, parents=True)
                opt.output.write_text(json.dumps(data, indent=2) + '\n')
    if data["binary"] != hashlib.sha256(opt.binary.read_bytes()).hexdigest():
        raise ValueError("Binary changed while measuring")


if __name__ == '__main__':
    main()
