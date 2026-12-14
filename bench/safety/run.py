"""Black-box smoke tests. Apply actual ranked patches, replay Cargo and check behavior."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

if __package__:
    from . import controls
else:
    import controls

HERE = Path(__file__).resolve().parent
EXPECTED = {
    'C01': 'logging: Ada\ndone: Ada',
    'C02': 'Welcome Ada\nAda visits 3',
    'C27': 'checked 1',
    'C30': 'unknown',
    'C29': 'borrow borrow',
    'C33': 'old 2',
    'C41': 'Hello Ada',
    'C46': 'record latency\ncommit latency',
    'C53': 'logged directory\ndone directory',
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


def install_oracle(root, expected):
    # The fixture has no dependencies. Verify observable output with an
    # integration test that the inspected program cannot silently replace.
    tests = root / 'tests'
    tests.mkdir()
    path = tests / 'expected_output.rs'
    source = r"""#[test]
fn observable_output() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_trap")).output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n");
    assert_eq!(text.trim(), EXPECTED);
}
""".replace('EXPECTED', json.dumps(expected, ensure_ascii=False))
    path.write_text(source, encoding='utf-8')
    return path, source


def test(binary, case, base, on_report=None):
    root = base / 'project'
    if case == 'C53':
        root = root / 'two words/a/b/c/d/e'
    env = dict(os.environ, XDG_STATE_HOME=str(base / 'state'), CARGO_TERM_COLOR='never')
    env.pop('CARGO_TARGET_DIR', None)

    def invoke(*args, expected=0):
        proc = sp.run(args, cwd=root, env=env, capture_output=True, timeout=120, text=True, encoding='utf-8')
        require(proc.returncode == expected,
                f'{args[1:]} returned {proc.returncode}, expected {expected}. {proc.stderr[:500]} {proc.stdout[-500:]}')
        return proc.stdout

    def inspect(*args):
        report = json.loads(invoke(binary, '--offline', '--json', *args, expected=1))
        if on_report:
            on_report(case, root, report)
        return report

    def apply(report, *numbers):
        token = ['--report', report['report_id']] if report.get('report_id') else []
        invoke(binary, 'apply', *map(str, numbers), *token)

    if case in controls.WORKSPACES:
        return controls.library_case(case, root, project, invoke, inspect, apply, require)

    if case in controls.CASES:
        return controls.verify(case, root, binary, project, invoke, inspect, require)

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
    extra = '[features]\nmetrics=[]\n' if case == 'C46' else ''
    flags = ['--features', 'metrics'] if case == 'C46' else []
    src = project(root, 'trap', original, extra=extra)
    if case == 'C52':
        src.write_bytes(original.replace('\n', '\r\n').encode())
    if case not in ('C17', 'C51', 'C49'):
        oracle, contract = install_oracle(root, EXPECTED[case])
    if flags:
        quiet = json.loads(invoke(binary, '--json', '--offline'))
        require(quiet['ok'] and not quiet['cases'], 'Feature gated code was unexpectedly active')
    r = inspect(*flags)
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
        src.write_text(original, encoding='utf-8')
        r = inspect()
        selected = [next(f['number'] for f in c['fixes'] if f.get('number')) for c in r['cases']]
        if case == 'C49':
            require(len(set(selected)) == len(selected) == 6, 'Expected six independent fixes')
            five = sorted(selected)[:5]
            preview = invoke(binary, 'apply', '--dry-run', *map(str, five), '--report', r['report_id'])
            require(src.read_text(encoding='utf-8') == original and preview.count('@@ -') >= 5,
                    'Lost a preview or wrote during dry-run')
            apply(r, *five)
            check = invoke('cargo', 'check', '--offline', '--message-format=json', expected=101)
            codes = sorted(m['message']['code']['code'] for m in map(json.loads, check.splitlines())
                           if m['reason'] == 'compiler-message' and m['message']['level'] == 'error')
            require(codes == ['E0308', 'E0382'], f'Unexpected errors after five edits: {codes}')
            # A consumed receipt must not alter the remaining function.
            after = src.read_bytes()
            invoke(binary, 'apply', str(max(selected)), '--report', r['report_id'], expected=2)
            require(src.read_bytes() == after, 'Reused receipt changed a later function')
            return 'one change leaves six errors and five leave two'
        apply(r, *selected)
    else:
        if case in ('C01', 'C11', 'C13'):
            require('&str' in top['patch'], 'Did not try a borrowed helper')
        if case in ('C01', 'C08', 'C10', 'C12b', 'C17', 'C22', 'C26', 'C33', 'C36', 'C51'):
            require(top.get('tier') == 'local', 'Risky default')
        if case in ('C27', 'C29', 'C46'):
            require(top.get('kind') == 'Signature' and top['tier'] == 'local',
                    'Missed local signature repair')
        if case == 'C37':
            require(top.get('tier') == 'local' and top['kind'] == 'Order', 'Missed deferred capture')
        if case == 'C24':
            require('on each iteration' not in top['title'], 'Iteration takes the vector only once')
        if case in ('C30', 'C30b'):
            require('.to_owned()' not in top['patch'], 'Redundant allocation')
        if case == 'C44':
            require(all('direct field' not in f['cost'] for f in choices.values()), 'Mislabeled guard')
            guards = [f for f in choices.values() if f['kind'] in ('Scope', 'Drop')]
            require(guards and all(f['tier'] == 'review' and 'lock' in f['dimensions']['synchronization']
                                   and 'critical section' in ' '.join(f['risks']) for f in guards),
                    'Missing lock-scope risk on a guard change')
        if case in ('C20', 'C42'):
            require(len({f['number'] for f in fixes if f.get('number') and f['patch']==top['patch']}) == 1,
                    'Duplicate numbered patch')
        apply(r, 1)

    invoke('cargo', 'check', '--offline', '--workspace', *flags)
    if case == 'C52':
        require(b'\n' not in src.read_bytes().replace(b'\r\n', b''), 'Lost CRLF line endings')
    if case not in ('C17', 'C51'):
        require(oracle.read_text(encoding='utf-8') == contract, 'The fixture test changed')
        summary = invoke('cargo', 'test', '--offline', '--quiet', '--test', 'expected_output', *flags)
        require('1 passed' in summary, 'The independent output test did not run')
    else:
        stdout = invoke('cargo', 'run', '--offline', '--quiet', *flags).strip()
        require(stdout == EXPECTED[case], f'Expected {EXPECTED[case]!r}, got {stdout!r}')
        require('1 passed' in invoke('cargo', 'test', '--offline', '--quiet'), 'Behavioral test did not run')
        src.write_text(original, encoding='utf-8')
        verified = inspect('--verify-tests')['cases'][0]['fixes']
        require(verified[0].get('number') == 1 and verified[0]['tests']['passed'] == 1, 'Wrong default')
        failures = [f for f in verified if (f.get('tests') or {}).get('new_failures')]
        require(failures and all(not f.get('number') and f['tier']=='blocked' for f in failures),
                'Test-breaking edit not blocked')
    return top.get('kind', top['title'])


ALL_CASES = [*EXPECTED, 'C45d', 'R14', 'links', *controls.CASES, *controls.WORKSPACES]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--cases', nargs='+')
    opts = parser.parse_args()
    binary = opts.binary.resolve()
    cases = opts.cases or ALL_CASES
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
