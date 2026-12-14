"""Replay public compiler cases or independently test the behavioral reductions."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

import upstream

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import cost


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def replay(source, edits):
    upper = len(source)
    for edit in sorted(edits, key=lambda e: -e['start']):
        a, b = edit['start'], edit['end']
        require(edit['file'].replace('\\', '/') == 'src/lib.rs' and 0 <= a <= b <= upper,
                'Invalid or nonlocal edit')
        require(edit['before'].encode() == source[a:b], 'Mismatched original bytes')
        source = source[:a] + edit['replacement'].encode() + source[b:]
        upper = a
    return source


def suggestions(error, source):
    """Use rustc's original JSON as the comparator, including MaybeIncorrect."""
    for child in error.get('children', []):
        edits = []
        for span in child.get('spans', []):
            if span.get('suggested_replacement') is None:
                continue
            if span['file_name'].replace('\\', '/') != 'src/lib.rs':
                edits = []
                break
            a, b = span['byte_start'], span['byte_end']
            edits.append(dict(file='src/lib.rs', start=a, end=b, before=source[a:b].decode(),
                              replacement=span['suggested_replacement']))
        if edits:
            yield replay(source, edits)


def behavior(root, source, check):
    """Run only authored, dependency-free behavioral cases. No upstream code."""
    (root / 'oracle.rs').write_bytes(source + b'\n' + check.encode())
    exe = root / ('oracle.exe' if os.name == 'nt' else 'oracle')
    build = sp.run(['rustc', '--edition=2021', '--test', 'oracle.rs', '-o', exe],
                   cwd=root, capture_output=True, timeout=30)
    if build.returncode:
        return 'contract_failed'
    try:
        result = sp.run([exe, '--exact', 'contract'], cwd=root, capture_output=True, timeout=10)
    except sp.TimeoutExpired:
        return 'test_timeout'
    return 'passed' if result.returncode == 0 and b'1 passed' in result.stdout else 'test_failed'


def evaluate(binary, root, record, source, authored):
    edition = record['edition']
    (root / 'Cargo.toml').write_text(
        f'[workspace]\n[package]\nname="sample"\nversion="0.1.0"\nedition="{edition}"\n')
    errors = upstream.compile_file(root, source, edition)
    require(len(errors) == 1 and upstream.classify(errors[0]) == record['family'],
            f'Compiler baseline drift in {record["path"]}. Expected {record["family"]}, '
            f'got {[upstream.classify(e) for e in errors]}')
    error = errors[0]
    hints = set(suggestions(error, source))
    printed = [program for program in hints if not upstream.compile_file(root, program, edition)]
    row = dict(id=record['path'], family=record['family'], code=upstream.code(error),
               hints=len(hints), compiling_hints=len(printed), offered=False, compiles=False)
    if authored:
        reference = record['reference'].encode()
        require(behavior(root, reference, record['test']) == 'passed', f'Bad reference {record["path"]}')
        row.update(behavior='no_offer', qualified=False, reference_cost=record['cost'], source=record['source'],
                   passing_hint=any(behavior(root, hint, record['test']) == 'passed' for hint in printed))
    if not binary:
        return row
    path = root / 'src/lib.rs'
    path.write_bytes(source)
    proc = sp.run([binary, '--json', '--offline'], cwd=root, capture_output=True, timeout=90,
                  env=dict(os.environ, XDG_STATE_HOME=str(root.parent / 'state'), CARGO_TERM_COLOR='never'))
    require(path.read_bytes() == source, 'Input changed during inspection')
    require(proc.returncode in (0, 1, 3), f'CLI failed at {record["path"]}: {proc.stderr[:240]}')
    require(not proc.stderr, f'Unexpected machine-mode diagnostics: {proc.stderr[:240]}')
    report = json.loads(proc.stdout)
    require(report == json.loads((root / 'target/borrowmap/latest.json').read_bytes()),
            'Machine output does not match local report')
    cases = [c for c in report['cases'] if c['code'] == row['code'] and c['title'] == error['message']]
    row['read'] = len(cases) == 1
    if not row['read']:
        return row
    top = next((f for f in cases[0]['fixes'] if f.get('number') and f['check'] == 'ok'), None)
    if not top:
        return row
    after = replay(source, top['edits'])
    passed = not upstream.compile_file(root, after, edition)
    rank, copied = cost.measure(top['edits'])
    row.update(offered=True, compiles=passed, estimated_cost=rank, explicit_copy=copied,
               after_sha256=upstream.digest(after),
               same_as_hint=after in hints, novel_compile=passed and after not in hints)
    if authored:
        outcome = behavior(root, after, record['test']) if passed else 'compile_failed'
        row.update(behavior=outcome, same_as_reference=after == reference,
                   qualified=outcome == 'passed' and after not in hints and rank <= record['cost'])
    return row


def inputs(checkout, changes, replication=False):
    if checkout:
        index = json.loads((HERE / 'upstream.json').read_bytes())
        require(index['rust_revision'] == upstream.REV, 'Wrong upstream index')
        for record in index['sources']:
            path = (checkout / record['path']).resolve()
            require(path.is_relative_to(checkout.resolve()), 'Nonlocal input')
            raw = path.read_bytes()
            require(upstream.digest(raw) == record['sha256'], f'Changed source {path.name}')
            yield record, raw
    else:
        import reductions
        for record in (reductions.changes(replication) if changes or replication else reductions.cases()):
            yield record, record['before'].encode()


def summarize(rows, authored):
    total = {'errors': len(rows)}
    for key in ['read', 'offered', 'compiles', 'same_as_hint', 'novel_compile', 'explicit_copy']:
        total[key] = sum(r.get(key, False) for r in rows)
    total['unrated'] = sum(r.get('estimated_cost') == cost.UNRATED for r in rows)
    total['with_compiling_hint'] = sum(bool(r['compiling_hints']) for r in rows)
    if authored:
        total['with_passing_hint'] = sum(r['passing_hint'] for r in rows)
        total['behavior_passed'] = sum(r['behavior'] == 'passed' for r in rows)
        total['regressions'] = total['offered'] - total['behavior_passed']
        total['novel_within_cost_and_tested'] = sum(r['qualified'] for r in rows)
    return total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=HERE.parents[1] / 'cli/target/release/cargo-borrowmap')
    choose = parser.add_mutually_exclusive_group()
    choose.add_argument('--changes', action='store_true', help='Run the separate upstream change analogues')
    choose.add_argument('--replication', action='store_true', help='Run the separate post-freeze analogues')
    choose.add_argument('--rust-repo', type=Path, help='Run unmodified upstream cases (metadata only)')
    parser.add_argument('--verify-only', action='store_true', help='Validate inputs without BorrowMap')
    parser.add_argument('--output', type=Path, required=True)
    opt = parser.parse_args()
    for key in ['CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET_DIR', 'CARGO_BUILD_BUILD_DIR']:
        os.environ.pop(key, None)
    binary = None if opt.verify_only else opt.binary.resolve()
    authored = not opt.rust_repo
    cases = list(inputs(opt.rust_repo, opt.changes, opt.replication))
    require(len({record['path'] for record, _ in cases}) == len(cases), 'Duplicate case')
    if opt.changes or opt.replication:
        require(len(cases) == 10, 'Incomplete change panel')
        import reductions
        all_changes = [*reductions.changes(), *reductions.changes(True)]
        require(len({c['source'] for c in all_changes}) == 20, 'Repeated change source')
        combined = Counter(c['family'] for c in all_changes)
        require([combined[k] for k in ('E0502','E0499','E0382')] == [6,4,4] and
                combined['E0597'] + combined['E0515'] + combined['E0521'] == 3 and
                combined['E0373'] + combined['Send'] == 3, 'Unbalanced change panel')
    else:
        require(Counter(record['family'] for record, _ in cases) == upstream.COUNTS, 'Wrong distribution')
    panel = 'changes' if opt.changes else ('reductions' if authored else 'upstream')
    if opt.replication:
        panel = 'replication'
    result = dict(panel=panel, rubric=cost.RUBRIC,
                  rustc=sp.check_output(['rustc', '-V'], text=True).strip(),
                  corpus=upstream.digest(json.dumps([r for r, _ in cases], sort_keys=True).encode()),
                  binary=upstream.digest(binary.read_bytes()) if binary else None, rows=[])
    for record, source in cases:
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / 'project'
            root.mkdir()
            row = evaluate(binary, root, record, source, authored)
            result['rows'].append(row)
            print(row['family'], row['id'], row.get('behavior', row['compiles']) if binary else 'verified', flush=True)
    if binary:
        require(upstream.digest(binary.read_bytes()) == result['binary'], 'Binary changed during replay')
    result['counts'] = (summarize(result['rows'], authored) if binary else {'verified_inputs': len(cases)})
    print(result['counts'])
    opt.output.parent.mkdir(exist_ok=True, parents=True)
    opt.output.write_text(json.dumps(result, indent=2) + '\n')


if __name__ == '__main__':
    main()
