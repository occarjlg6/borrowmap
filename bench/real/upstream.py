"""Freeze a deterministic Rust compiler issue panel before running BorrowMap."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

REV = '20ddd01716a87c0fcf06ae4752d85a4abc15bcdf'
BASE = 'https://github.com/rust-lang/rust/blob/' + REV + '/'
FOLDERS = ('borrowck', 'nll', 'async-await', 'closures', 'threads-sendsync', 'reborrow', 'regions')
COUNTS = {'E0502': 12, 'E0499': 8, 'E0382': 8, 'E0597': 2, 'E0515': 2, 'E0521': 2, 'E0373': 3, 'Send': 3}


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def code(error):
    return (error.get('code') or {}).get('code', '')


def classify(error):
    if 'sent between threads safely' in error['message']:
        return 'Send'
    return code(error)


def compile_file(root, source, edition):
    """Compile metadata only. Never run or link an upstream example."""
    path = root / 'src/lib.rs'
    path.parent.mkdir(exist_ok=True)
    path.write_bytes(source)
    result = sp.run(['rustc', '--crate-name', 'sample', '--crate-type', 'lib', '--edition', edition,
                     '--emit=metadata', '--error-format=json', 'src/lib.rs'],
                    cwd=root, capture_output=True, timeout=30, check=False)
    messages = [json.loads(line) for line in result.stderr.splitlines() if line]
    errors = [m for m in messages if m.get('level') == 'error' and m.get('spans')]
    if (result.returncode != 0) != bool(errors):
        raise ValueError(f'Unexpected compiler status {result.returncode}: {result.stderr[:300]}')
    return errors


def sources(checkout):
    for group in FOLDERS:
        folder = checkout / 'tests/ui' / group
        if not folder.is_dir():
            raise ValueError(f'Missing {folder}')
        for path in folder.rglob('*.rs'):
            sidecar = path.with_suffix('.stderr')
            if not sidecar.is_file() or 'auxiliary' in path.parts:
                continue
            original = path.read_bytes()
            if any(part in original for part in
                   (b'feature(', b'aux-build:', b'include!', b'include_str!', b'include_bytes!',
                    b'compile-flags:', b'no_core', b'extern crate', b'#[path', b'unsafe {')):
                continue
            text = sidecar.read_text(encoding='utf-8')
            errors = re.findall(r'^error(?:\[(E[0-9]{4})\])?: (?!aborting)', text, re.M)
            if len(errors) != 1:
                continue
            family = 'Send' if 'sent between threads safely' in text else errors[0]
            if family not in COUNTS:
                continue
            name = path.relative_to(checkout).as_posix()
            edition = re.search(rb'edition:\s*(20\d\d)', original)
            yield dict(path=name, sha256=digest(original), family=family,
                       edition=edition[1].decode() if edition else '2015')


def selected(checkout):
    if sp.check_output(['git', 'rev-parse', 'HEAD'], cwd=checkout, text=True).strip() != REV:
        raise ValueError(f'Use the pinned rust-lang/rust checkout at {REV}')
    counts = Counter()
    seen = set()
    def order(row):
        return digest(('borrowmap:upstream:1:' + row['path']).encode())

    with tempfile.TemporaryDirectory() as work:
        for record in sorted(sources(checkout), key=order):
            family = record['family']
            if counts[family] >= COUNTS[family] or record['sha256'] in seen:
                continue
            raw = (checkout / record['path']).read_bytes()
            errors = compile_file(Path(work), raw, record['edition'])
            if len(errors) != 1 or classify(errors[0]) != family:
                continue
            counts[family] += 1
            seen.add(record['sha256'])
            yield dict(record, code=code(errors[0]))
    if counts != COUNTS:
        raise ValueError(f'Not enough stable single-error fixtures: {counts}')


if __name__ == '__main__':
    records = sorted(selected(Path(sys.argv[1])), key=lambda r: (r['family'], r['path']))
    print(json.dumps({'rust_revision': REV, 'sources': records}, indent=2))
