"""Compare first-choice bytes with rust-analyzer on reconstructed Rust challenges."""
import argparse
import json
from pathlib import Path
import subprocess as sp
import tempfile

import analyzer
from run import replay, require
from safety import run as safety
from real.overlap import ELIGIBLE, combine, summarize
from upstream import digest


class Captured(Exception):
    """Stop the independent fixture just before it would apply a change."""


def compare(key, root, report):
    choices = [(case, fix) for case in report['cases'] for fix in case['fixes']
               if fix.get('number') == 1]
    case, first = choices[0] if choices else (report['cases'][0], None)
    pin = next(p for p in case['pins'] if p['primary'])
    path = (root / pin['file']).resolve()
    require(path.is_relative_to(root) and path.is_file(), f'Unexpected document for {key}')
    raw = path.read_bytes()
    source = dict(path=key, before=raw.decode(), family=case['code'],
                  title=case['title'], line=pin['line'])
    # Use the same feature and the original saved input. All other eligible
    # fixture workspaces have just one failing member in the default build.
    features = ('metrics',) if key == 'C46' else ()
    row, = analyzer.run_server(root, {path.as_uri(): source}, features=features, timeout=45)
    require(path.read_bytes() == raw, f'Source changed while comparing {key}')
    row.update(input=digest(raw), code=case['code'], offered=bool(first))
    if first:
        def local(e):
            return (root / e['file']).resolve() == path
        if not all(local(e) for e in first['edits']):
            row['cross_document'] = True
        else:
            edits = [dict(e, file='src/lib.rs') for e in first['edits']]
            row['after_sha256'] = digest(replay(raw, edits))
    return row


def inspect(binary, key):
    rows = []

    def observe(case, root, report):
        rows.append(compare(case, root, report))
        raise Captured()

    with tempfile.TemporaryDirectory() as work:
        try:
            safety.test(binary, key, Path(work).resolve(), on_report=observe)
        except Captured:
            pass
    require(len(rows) == 1, f'Missing first report for {key}')
    return rows[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--cases', choices=ELIGIBLE, nargs='+')
    parser.add_argument('--include', type=Path, action='append', default=[],
                        help='Also credit editor actions observed on the same inputs and server')
    parser.add_argument('--output', type=Path, required=True)
    opt = parser.parse_args()
    require(len(ELIGIBLE) == len(set(ELIGIBLE)) == 55, 'Unexpected source challenge set')
    binary = opt.binary.resolve()
    data = dict(binary=digest(binary.read_bytes()), version=sp.check_output(
        ['rust-analyzer', '--version'], text=True).strip(), rows=[])
    for key in opt.cases or ELIGIBLE:
        result = inspect(binary, key)
        data['rows'].append(result)
        print(key, result['matched'], len(result['edits']), result['unsupported'], flush=True)
    require(digest(binary.read_bytes()) == data['binary'], 'CLI changed during comparison')
    data['counts'] = summarize(data['rows'])
    if opt.include:
        data = combine(data, [json.loads(p.read_bytes()) for p in opt.include])
    opt.output.parent.mkdir(exist_ok=True, parents=True)
    opt.output.write_text(json.dumps(data, indent=2) + '\n')
    print(data['counts'])


if __name__ == '__main__':
    main()
