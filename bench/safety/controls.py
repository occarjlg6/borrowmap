"""Independent reconstructions of the review's boundaries and environment checks.

A correct refusal is useful evidence on these inputs. Never turn it into a
successful repair in a solve-rate numerator.
"""
import json

CLEAN = {
    'C12': '''
fn main() {
    let mut labels = vec!["x"];
    match labels.first() {
        Some(s) if *s == "x" => labels.push("y"),
        _ => {}
    }
    assert_eq!(labels.len(), 2);
}''',
    'C14': '''
fn main() {
    let mut rows = vec![1, 2, 3];
    let mut cursor = &mut rows[..];
    while let Some((head, tail)) = cursor.split_first_mut() {
        *head += 1;
        cursor = tail;
    }
    assert_eq!(rows, [2,3,4]);
}''',
}
UNRESOLVED = {
    'C14b': ('E0499', '''
fn pick(values: &mut Vec<u8>) -> &mut u8 {
    for i in 0..values.len() {
        if let Some(item) = values.get_mut(i) {
            if *item != 0 { return item; }
        }
    }
    values.push(1);
    values.last_mut().unwrap()
}'''),
    'C15': ('E0381', '''
fn name(known: bool) -> String {
    let label;
    if known { label = "seen".to_owned(); }
    label
}'''),
    'C16': ('E0499', '''
fn lookup(rows: &mut Vec<u8>, id: u8) -> &mut u8 {
    if let Some(row) = rows.iter_mut().find(|row| **row == id) { return row; }
    rows.push(id);
    rows.last_mut().unwrap()
}'''),
    'C18': ('E0502', '''
fn append(rows: &mut Vec<u8>) {
    for &row in rows.iter() {
        if row > 0 { rows.push(0); }
    }
}'''),
    'C34': ('E0597', '''
fn call(f: impl for<'a> Fn(&'a str) -> &'a str) {
    println!("{}", f("string"));
}
fn capture() {
    let value = String::from("captured");
    call(|_| value.as_str());
}'''),
    'C35': ('E0597', '''
fn replace<'a>(slot: &mut &'a str, value: &'a str) { *slot = value; }
fn remember(place: &mut &'static str) {
    let label = String::from("ephemeral");
    replace(place, &label);
}'''),
    'C38': ('E0382', '''
fn notify(f: impl FnOnce()) { f(); f(); }
'''),
    'C39': ('E0515', '''
fn dangling() {
    let f = || {
        let local = String::from("local");
        local.as_str()
    };
    println!("{}", f());
}'''),
}
SPECIAL = ['C47', 'C48b', 'C50', 'C54', 'C55']
CASES = [*CLEAN, *UNRESOLVED, *SPECIAL]


def verify(key, root, binary, project, invoke, inspect, require):
    if key in CLEAN:
        project(root, 'sample', CLEAN[key])
        report = json.loads(invoke(binary, '--json', '--offline'))
        require(report['ok'] and not report['cases'] and not report['other'], 'False positive on NLL')
        invoke('cargo', 'run', '--quiet', '--offline')
        return 'clean, executed'
    if key in UNRESOLVED:
        code, source = UNRESOLVED[key]
        path = project(root, 'sample', source, lib=True)
        report = inspect()
        findings = [c for c in report['cases'] if c['code'] == code]
        require(findings, f'Expected {code}, got {[c["code"] for c in report["cases"]]}')
        require(path.read_text() == source, 'Analysis changed source')
        require(not any(f.get('number') for c in findings for f in c['fixes']),
                'A new offer needs an independent behavior check before this control can change')
        require(all(c.get('guidance') for c in findings), 'Missing fallback')
        phrase = {
            'C14b': 'position', 'C15': 'initializing', 'C16': 'position', 'C18': 'rows',
            'C34': 'callback', 'C35': 'longer-lived', 'C38': 'FnMut', 'C39': 'closure'
        }[key]
        require(any(phrase in c['guidance'] for c in findings), f'Missing specific guidance on {phrase}')
        return f'{code}, advice only'

    if key == 'C47':
        project(root, 'sample', 'fn main(){}')
        for folder in ('examples', 'tests'):
            (root / folder).mkdir()
            (root / folder / 'broken.rs').write_text(
                'fn main(){ let s=String::new();drop(s);println!("{s}"); }')
        normal = json.loads(invoke(binary, '--json', '--offline'))
        require(normal['ok'] and not normal['cases'], 'Default targets unexpectedly expanded')
        for flag, folder in (('--tests', 'tests'), ('--examples', 'examples')):
            report = inspect('--', flag)
            files = {p['file'].replace('\\', '/') for c in report['cases'] for p in c['pins']}
            require('tests' not in report and f'{folder}/broken.rs' in files, 'Lost Cargo selector')
        return 'check selectors forwarded'
    if key == 'C48b':
        project(root, 'sample', 'include!(concat!(env!("OUT_DIR"), "/gen.rs"));fn main(){}')
        (root / 'build.rs').write_text('''fn main() {
            let path = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
            std::fs::write(path.join("gen.rs"),
                r#"fn broken(s:String){drop(s);println!("{s}");}"#).unwrap();
        }''')
        report = inspect()
        case = report['cases'][0]
        require(case['code'] == 'E0382' and case['pins'][0]['file'] == '<OUT_DIR>/gen.rs',
                'Missing generator origin')
        require(not case['fixes'] and 'build.rs' in case['guidance'], 'Generated edits offered')
        require('borrowmap/scratch' not in json.dumps(report).replace('\\', '/'), 'Scratch leak')
        return 'generator identified'
    if key == 'C50':
        project(root, 'sample', '''
fn len(s: &mut String) -> usize {s.len()}
pub fn run(s: &mut String) -> usize {len(s) + s.len()}
pub fn duplicate(s: String) -> String {s.to_owned()}
''', lib=True)
        report = json.loads(invoke(binary, 'audit', '--json', '--offline'))
        require(report['ok'] and report['audit'], 'Expected clean audit')
        categories = {c['category']: c for c in report['cases']}
        require({'copy', 'private'} <= set(categories), 'Missing copy or private API note')
        require(all(not f.get('number') for f in categories['private']['fixes']),
                'Unexpected application of advisory signature')
        return 'clean audit, advisory API'
    if key == 'C54':
        project(root, 'sample', 'fn main() { let x =')
        report = json.loads(invoke(binary, '--offline', '--json', expected=3))
        require(not report['ok'] and report['other'] and not report['cases'], 'Syntax status')
        return 'other compiler error, exit 3'
    if key == 'C55':
        code = ['// fixture'] * 2497
        code += ['fn a(s:String){drop(s);println!("{s}");}',
                 'fn b(s:String){drop(s);println!("{s}");}',
                 'fn c(x:usize){std::thread::spawn(||println!("{x}"));}']
        project(root, 'sample', '\n'.join(code), lib=True)
        report = inspect()
        require(sorted(c['code'] for c in report['cases']) == ['E0373', 'E0382', 'E0382'],
                'Missing large file diagnostics')
        require(all(any(p['line'] >= 2498 for p in c['pins']) for c in report['cases']),
                'Lost large-file position')
        return 'three diagnostics on 2500 lines'
    raise ValueError(f'Unknown control {key}')


# Compile a valid signature relaxation with a dependent outside the user's
# selection. C45d and R14 in run.py independently exercise invalid changes.
WORKSPACES = ['C28', 'C45', 'C45b', 'C45c']


def library_case(key, root, project, invoke, inspect, apply, require):
    root.mkdir()
    (root / 'Cargo.toml').write_text(
        '[workspace]\nmembers=["api", "ui", "worker"]\nresolver="2"\ndefault-members=["ui"]\n')
    generic = key == 'C45c'
    if generic:
        signature = "pub fn name<'a, 'b, T>(rows: &'b [T], label: &'a str) -> &'a str where 'b: 'a"
    else:
        signature = "pub fn name<'a>(rows: &'a [usize], label: &'a str) -> &'a str"
    api = project(root / 'api', 'api', signature + ''' {
    if rows.is_empty() { label } else { "cached" }
}
''', lib=True)
    name = 'lib::name::<usize>' if generic else 'lib::name'
    extra = '[dependencies]\nlib={package="api",path="../api"}\n'
    project(root / 'ui', 'ui', '''
fn main() {
    let mut rows = Vec::<usize>::new();
    let label = String::from("first");
    let title = ''' + name + '''(&rows, &label);
    rows.push(3);
    println!("{title} {}", rows.len());
}
''', extra=extra)
    worker = '''
pub fn label(rows: &[usize]) -> String {
    lib::name(rows, "known").to_string()
}
#[test]
fn empty_state() {
    assert_eq!(label(&[]), "known");
    assert_eq!(label(&[1, 2]), "cached");
}
'''
    if key == 'C28':
        worker += "pub const PTR: for<'a> fn(&'a [usize], &'a str) -> &'a str = lib::name;\n"
    project(root / 'worker', 'worker', worker, lib=True, extra=extra)
    original_ui = (root / 'ui/src/main.rs').read_bytes()
    def edits_api(f):
        return any(s.replace(chr(92), '/') == 'api/src/lib.rs' for s in f.get('modified_files', []))

    before = api.read_bytes()
    args = {'C28': ['--workspace'], 'C45': [], 'C45b': ['--', '-p', 'ui'], 'C45c': []}[key]
    r = inspect(*args)
    fixes = r['cases'][0]['fixes']
    first = next((f for f in fixes if f.get('number') == 1), {})
    require(first.get('tier') == 'local' and first.get('kind') == 'Owned',
            f'Expected a local snapshot first, got {first.get("kind")}')
    public = [f for f in fixes if edits_api(f) and f.get('number')]
    require(public and all(f['tier'] == 'review' and 'worker' in f['verified_dependents']
                           for f in public), 'Missing public review or consumer evidence')
    apply(r, 1)
    require(before == api.read_bytes(), 'Local choice changed the API')
    require(invoke('cargo', 'run', '--quiet', '--offline', '-p', 'ui').strip() == 'first 1',
            'Looked up the name after insertion')
    invoke('cargo', 'test', '--offline', '--workspace', '--quiet')
    # Also apply the API alternative on the same initial input, independently.
    ui = root / 'ui/src/main.rs'
    # Restore the saved input rather than editing the generated diff.
    ui.write_bytes(original_ui)
    r = inspect(*args)
    public = next(f for f in r['cases'][0]['fixes'] if edits_api(f)
                  and f.get('number'))
    apply(r, public['number'])
    require(invoke('cargo', 'run', '--quiet', '--offline', '-p', 'ui').strip() == 'first 1',
            'Changed name lookup behavior')
    invoke('cargo', 'test', '--offline', '--workspace', '--quiet')
    return 'local and API alternatives, checked callers'
