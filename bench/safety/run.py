"""Black-box smoke tests. Apply actual ranked patches, replay Cargo and check behavior."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
EXPECTED = {
    'C01': 'logging: Ada\ndone: Ada',
    'C03': 'Rust!?',
    'C04': 'intro',
    'C05': 't=30\n40',
    'C06': 'draft/draft',
    'C08': 'before=10 after=20',
    'C10': 'first len=2',
    'C17': 'before=count=0',
    'C19': '[5, 8, 8]',
    'C20': '8 43',
    'C21': '1 7',
    'C23': '[1, 2, 4, 6]',
    'C25': 'before: 0\nafter: 3 [2, 4, 6]',
    'C30b': 'badge-1',
    'C31': 'ab',
    'C40': '2',
    'C42': 'sum? 6',
    'C43': 'ready 5',
    'C44': '[1, 2, 3]',
    'C49': None,
    'C07': '20',
    'C09': 'host.example:8080',
    'C11': 'sent: payload\nfinal: payload',
    'C12b': 'old 2',
    'C13': 'a\na\na',
    'C22': 'old 2',
    'C24': 'rust\nmap\nsize 2',
    'C26': '3 2',
    'C32': 'hi',
    'C36': 'first second',
    'C37': '7',
    'C52': 'café → λ\ndone: café → λ',
    'C51': 'started-as:v0',
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def project(root, name, body, lib=False, extra=''):
    (root / 'src').mkdir(parents=True)
    (root / 'Cargo.toml').write_text(f'[package]\nname="{name}"\nversion="0.1.0"\nedition="2021"\n' + extra)
    path = root / 'src' / ('lib.rs' if lib else 'main.rs')
    path.write_text(body, encoding='utf-8')
    return path


def test(binary, case, base):
    root = base / 'project'
    env = dict(os.environ, XDG_STATE_HOME=str(base / 'state'), CARGO_TERM_COLOR='never')
    env.pop('CARGO_TARGET_DIR', None)

    def invoke(*args, expected=0):
        proc = sp.run(args, cwd=root, env=env, capture_output=True, timeout=120, text=True, encoding='utf-8')
        require(proc.returncode == expected,
                f'{args[1:]} returned {proc.returncode}, expected {expected}. {proc.stderr[:500]}')
        return proc.stdout

    def inspect(*args):
        return json.loads(invoke(binary, '--offline', '--json', *args, expected=1))

    def apply(report, *numbers):
        token = ['--report', report['report_id']] if report.get('report_id') else []
        invoke(binary, 'apply', *map(str, numbers), *token)

    if case in ('C45d', 'R14'):
        root.mkdir()
        (root / 'Cargo.toml').write_text(
            '[workspace]\nmembers=["core_lib","cli_app","worker_app"]\n'
            'resolver="2"\ndefault-members=["cli_app"]\n')
        lib = project(root / 'core_lib', 'core_lib', '''
pub struct Store { pub name: String, pub count: usize }
impl Store { pub fn count(&mut self) -> usize { self.count } }
''', lib=True)
        extra = '[dependencies]\ncore_lib={path="../core_lib"}\n'
        project(root / 'cli_app', 'cli_app', '''
fn main() {
    let mut store = core_lib::Store {name:"a".into(),count:1};
    let label=&store.name;
    let count=store.count();
    println!("{label}:{count}");
}''', extra=extra)
        project(root / 'worker_app', 'worker_app',
                'fn main(){ let _:fn(&mut core_lib::Store)->usize=core_lib::Store::count; }', extra=extra)
        original = lib.read_bytes()
        selection = ['-p', 'cli_app'] if case == 'R14' else []
        r = inspect(*selection)
        proposals = [f for c in r['cases'] for f in c['fixes']
                     if any(e['file'].replace('\\', '/') == 'core_lib/src/lib.rs' for e in f['edits'])]
        require(proposals and all(not f.get('number') and f['check'] != 'ok' for f in proposals),
                'A breaking edit of the public receiver was offered or the trap was not exercised')
        require(any('worker_app' in f.get('scope', '') for f in proposals), 'Missing reverse consumer')
        if any(f.get('number') == 1 for c in r['cases'] for f in c['fixes']):
            apply(r, 1)
            invoke('cargo', 'check', '--offline', '--workspace')
            require(lib.read_bytes() == original, 'Public signature changed')
            require(invoke('cargo', 'run', '--quiet', '--offline', '-p', 'cli_app').strip() == 'a:1',
                    'Consumer changed behavior')
        return 'public change rejected'

    if case == 'links':
        project(root, 'links', 'fn main(){}')
        dep = root / 'node_modules'
        dep.mkdir()
        (dep / 'skip_me').write_text('unused')
        if os.name == 'posix':
            (root / 'docs').symlink_to('Cargo.toml')
            (root / 'result').symlink_to('missing')
            (dep / 'self').symlink_to(dep)
        invoke(binary, '--offline')
        require(not (root / 'target/borrowmap/scratch/node_modules').exists(), 'Mirrored node_modules')
        return 'skipped unrelated files'

    original = (HERE / 'cases' / f'{case}.rs').read_text(encoding='utf-8')
    src = project(root, 'trap', original)
    if case == 'C52':
        src.write_bytes(original.replace('\n', '\r\n').encode())
    r = inspect()
    fixes = [f for c in r['cases'] for f in c['fixes']]
    choices = {f.get('number'): f for f in fixes if f.get('number')}
    require(1 in choices, 'No numbered choice for this supported repair')
    top = choices[1]
    require(src.read_text(encoding='utf-8') == original, 'Analysis edited input')
    if case in ('C06', 'C49'):
        remaining = 1 if case == 'C06' else 6
        require(top.get('remaining') == remaining and 'rustc ok' not in top['proof'],
                f'Incorrect evidence for a single fix. {top["proof"]}')
        require(top.get('batch', 1) > 1 and not top.get('verified_solo'), 'Batch was not exercised')
        apply(r, 1)
        check = invoke('cargo', 'check', '--offline', '--message-format=json', expected=101)
        errors = [m for m in map(json.loads, check.splitlines())
                  if m['reason'] == 'compiler-message' and m['message']['level'] == 'error']
        require(len(errors) == remaining, f'Applying a single fix left {len(errors)} errors')
        if case == 'C49':
            return '6 other errors disclosed'
        src.write_text(original, encoding='utf-8')
        r = inspect()
        both = [next(f['number'] for f in c['fixes'] if f.get('number')) for c in r['cases']]
        apply(r, *both)
    else:
        if case in ('C01', 'C11', 'C13'):
            require('&str' in top['patch'], 'Did not try a borrowed helper')
        if case in ('C01', 'C08', 'C10', 'C12b', 'C17', 'C22', 'C26', 'C36', 'C51'):
            require(top.get('tier') == 'local', 'Risky default')
        if case == 'C37':
            require(top.get('tier') == 'local' and top['kind'] == 'Order', 'Missed deferred capture')
        if case == 'C24':
            require('on each iteration' not in top['title'], 'Iteration takes the vector only once')
        if case == 'C30b':
            require('.to_owned()' not in top['patch'], 'Redundant allocation')
        if case == 'C44':
            require(all('direct field' not in f['cost'] for f in choices.values()), 'Mislabeled guard')
        if case in ('C20', 'C42'):
            require(len({f['number'] for f in fixes if f.get('number') and f['patch']==top['patch']}) == 1,
                    'Duplicate numbered patch')
        apply(r, 1)

    invoke('cargo', 'check', '--offline', '--workspace')
    if case == 'C52':
        require(b'\n' not in src.read_bytes().replace(b'\r\n', b''), 'Lost CRLF line endings')
    stdout = invoke('cargo', 'run', '--offline', '--quiet').strip()
    require(stdout == EXPECTED[case], f'Expected {EXPECTED[case]!r}, got {stdout!r}')
    if case in ('C17','C51'):
        require('1 passed' in invoke('cargo', 'test', '--offline', '--quiet'), 'Behavioral test did not run')
        src.write_text(original, encoding='utf-8')
        verified = inspect('--verify-tests')['cases'][0]['fixes']
        require(verified[0].get('number') == 1 and verified[0]['tests']['passed'] == 1, 'Wrong default')
        failures = [f for f in verified if (f.get('tests') or {}).get('new_failures')]
        require(failures and all(not f.get('number') and f['tier']=='blocked' for f in failures),
                'Test-breaking edit not blocked')
    return top.get('kind', top['title'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--cases', nargs='+')
    opts = parser.parse_args()
    binary = opts.binary.resolve()
    cases = opts.cases or [*EXPECTED, 'C45d', 'R14', 'links']
    results = {'binary': hashlib.sha256(binary.read_bytes()).hexdigest(), 'passed': {}, 'failed': {}}
    for key in cases:
        with tempfile.TemporaryDirectory() as td:
            try:
                result = test(binary, key, Path(td))
            except (ValueError, KeyError, OSError, sp.TimeoutExpired, StopIteration, IndexError) as error:
                results['failed'][key] = str(error) or type(error).__name__
                print('FAIL', key, error, flush=True)
            else:
                results['passed'][key] = result
                print('PASS', key, result, flush=True)
    if opts.output:
        opts.output.write_text(json.dumps(results, indent=2) + '\n')
    print(f'{len(results["passed"])}/{len(cases)} safety checks passed')
    raise SystemExit(1 if results['failed'] else 0)


if __name__ == '__main__':
    main()
