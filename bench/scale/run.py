"""Paired local Cargo/BorrowMap measurements. No network or edits to the checkout."""
import argparse
import hashlib
import json
import os
import shutil
import statistics
import subprocess as sp
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STORE = ROOT / 'cli/fixtures/store-workspace'
W4 = '''
[dependencies]
serde_json = "=1.0.157"
syn = { version = "=2.0.119", features = ["full"] }
'''
W5 = '''
[dependencies]
tokio = { version = "=1.50.0", features = ["rt", "sync", "time"] }
serde = { version = "=1.0.228", features = ["derive"] }
'''
EXTERNAL = {
    'W4': '''let _v: serde_json::Value = serde_json::json!({"ok": true});
    let _ast = syn::parse_str::<syn::File>("fn a() {}").unwrap();''',
    'W5': '''let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    #[derive(serde::Serialize)]
    struct Payload { name: String }
    let _ = rt.block_on(async { tokio::sync::Mutex::new(Payload { name: "test".into() }) });''',
}


def project(directory, case):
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
    (directory / 'src').mkdir(parents=True)
    (directory / 'Cargo.toml').write_text('[package]\nname = "paired"\nversion = "0.1.0"\n'
                                         'edition = "2021"\n' + {'W4': W4, 'W5': W5}.get(case, ''))
    path = directory / 'src/main.rs'
    if case == 'W2':
        path.write_text('fn main() { let _n: u32 = false; }\n' + ''.join(
            f'fn test_{k}(s: String) {{ drop(s); println!("{{s}}"); }}\n' for k in range(6)))
    else:
        path.write_text('fn use_val(s: String) { println!("{s}"); }\nfn main() {\n    ' +
                        EXTERNAL[case] + '\n    let msg = String::from("hello");\n'
                        '    use_val(msg);\n}\n')
    return path


def size(d):
    return round(sum(p.stat().st_size for p in d.rglob('*') if p.is_file()) / 1e6, 3)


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
    results = []
    check = ['cargo', 'check', '--offline', '--workspace', '--keep-going']
    bm = [binary, '--offline', '--workspace']

    def measure(command, label, expected):
        counter.write_text('')
        start = time.perf_counter()
        proc = sp.Popen(command, cwd=project_dir, env=env, stdout=sp.PIPE, stderr=sp.PIPE)
        first = None
        if label == 'first-broken':
            line = proc.stdout.readline()
            assert line, 'No incremental diagnostic'
            first = time.perf_counter() - start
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

    if case in EXTERNAL:
        measure(check, 'warmup', 0)
        clean = measure([*bm, '--json'], 'clean', 0)
        assert not (output / 'scratch').exists()
        results.append(('clean', clean))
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
    return {'medians': medians, 'runs': results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--cases', nargs='+', default=['W1', 'W2', 'W3', 'W4', 'W5'])
    parser.add_argument('--repeats', type=int, default=5)
    parser.add_argument('--output', type=Path)
    opt = parser.parse_args()
    if not __debug__ or opt.repeats < 1:
        parser.error('Assertions must be enabled and repeats must be positive')
    if os.name == 'nt':
        parser.error('The compiler invocation counter requires a POSIX host')
    data = {'binary': hashlib.sha256(opt.binary.read_bytes()).hexdigest(), 'rustc': sp.check_output(['rustc', '-V'], text=True).strip(), 'samples': {}}
    with tempfile.TemporaryDirectory() as td:
        for case in opt.cases:
            result = paired(opt.binary.resolve(), Path(td), case, opt.repeats)
            data['samples'][case] = result
            print(case, json.dumps(result['medians']), flush=True)
            if opt.output:
                opt.output.write_text(json.dumps(data, indent=2) + '\n')


if __name__ == '__main__':
    main()
