"""Generate a fresh offline usability kit. Never collect activity or contact anyone."""
import argparse
import csv
from pathlib import Path

HERE = Path(__file__).resolve().parent
CASES = HERE.parent / 'safety/cases'
STORE = HERE.parents[1] / 'cli/fixtures/store-workspace'
ORDERS = ('1243', '2314', '3421', '4132')
BRIEFS = {
    '1': ('Registration', 'Print two lines, `logging: Ada` followed by `done: Ada`. '
          'Preserve the order and keep the helper responsible for the first line.'),
    '2': ('Inventory', 'Restock the given SKU by 10. Print its existing shelf label, then its '
          'new quantity. A known item has a short label. An unseen item uses its full SKU. '
          'Keep the worker and application compatible.'),
    '3': ('Request counts', 'Return mutable access to the count for a key. An absent key starts '
          'at 42. A hit keeps the stored count. Preserve the existing lookup interface.'),
    '4': ('Event log', 'Record the previous label and advance the counter exactly once. '
          'Preserve the format of the log entry and the new state.'),
    '5': ('Saved edits', 'Restore the build and keep any concurrent local edits. Record which '
          'source version your final change was based on.'),
}
HEADERS = ('slot', 'task', 'condition', 'insight_s', 'completion_s', 'failed_attempts',
           'check_ok', 'tests_ok', 'blind_review_ok', 'idiom_1_to_5', 'avoidable_copies',
           'cause_correct', 'proof_correct', 'confidence_1_to_5', 'abandoned', 'trust_incident')


def schedule(participant):
    """Match adjacent participants on order, complement their tool assignments."""
    if not 1 <= participant <= 15:
        raise ValueError('Use a participant number from 1 to 15.')
    order = ORDERS[((participant - 1) // 2) % 4]
    return list(zip(order, 'ABBA' if participant % 2 else 'BAAB'))


def put(root, name, content):
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding='utf-8', newline='\n')


def manifest(name, extra=''):
    return (f'[package]\nname="{name}"\nversion="0.1.0"\nedition="2021"\npublish=false\n'
            + extra)


def build_task(root, task):
    title, brief = BRIEFS[task]
    put(root, 'README.md', f'# {title}\n\n{brief}\n\n'
        'Keep the tests intact. Check your work with `cargo check --workspace` and '
        '`cargo test --workspace`. This project has no external dependencies.\n')
    if task == '2':
        put(root, 'Cargo.toml', '[workspace]\nmembers=["store","app","worker"]\nresolver="2"\n')
        for member in ['app', 'store']:
            put(root, member + '/Cargo.toml', (STORE / member / 'Cargo.toml').read_text())
        # Price arithmetic in the demonstration intentionally fails an unrelated test.
        # Keep the study task focused on inventory only.
        pricing = (STORE / 'store/src/pricing.rs').read_text().split('/// Price after')[0]
        put(root, 'store/src/pricing.rs', pricing.rstrip() + '\n')
        put(root, 'store/src/lib.rs', (STORE / 'store/src/lib.rs').read_text())
        put(root, 'app/src/report.rs', (STORE / 'app/src/report.rs').read_text())
        put(root, 'app/src/main.rs', '''mod report;

fn main() {
    let mut catalog = store::Catalog::default();
    let sku = std::env::args().nth(1).expect("SKU");
    catalog.restock("MUG-32", 1);
    report::restock_and_print(&mut catalog, &sku);
    println!("quantity: {}", catalog.find(&sku).unwrap());
}
''')
        put(root, 'app/tests/scenarios.rs', r'''#[test]
fn report_uses_previous_label_and_current_quantity() {
    for (sku, expected) in [
        ("MUG-32", "restocked MUG\nquantity: 11"),
        ("PEN-04", "restocked PEN-04\nquantity: 10"),
    ] {
        let run = std::process::Command::new(env!("CARGO_BIN_EXE_app")).arg(sku).output().unwrap();
        assert!(run.status.success());
        assert_eq!(String::from_utf8(run.stdout).unwrap().trim(), expected);
    }
}
''')
        put(root, 'worker/Cargo.toml', manifest('worker', '[dependencies]\nstore={path="../store"}\n'))
        put(root, 'worker/src/lib.rs', '''use store::{pricing, Catalog};

pub fn label<'a>(c: &'a Catalog, sku: &'a str) -> &'a str {
    pricing::shelf_label(c, sku)
}

#[test]
fn scans_do_not_change_stock() {
    let mut c = Catalog::default();
    c.restock("A-1", 2);
    assert_eq!(label(&c, "A-1"), "A");
    assert_eq!(label(&c, "B-2"), "B-2");
    assert_eq!(c.find("A-1"), Some(&2));
}
''')
        return
    case = {'1': 'C01', '3': 'C20', '4': 'C17', '5': 'C08'}[task]
    put(root, 'Cargo.toml', manifest('task_' + task, '[workspace]\n'))
    src = (CASES / f'{case}.rs').read_text(encoding='utf-8')
    if task in ('1', '5'):
        expected = 'logging: Ada\\ndone: Ada' if task == '1' else 'before=10 after=20'
        put(root, 'tests/output.rs', '''#[test]
fn output() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_task_''' + task + '''")).output().unwrap();
    assert!(result.status.success());
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), "''' + expected + '''");
}
''')
    if task == '3':
        src += '''
#[test]
fn inserted_counts_are_live() {
    let mut m = HashMap::from([("hit".into(), 7)]);
    *lookup(&mut m, "hit".into()) += 2;
    *lookup(&mut m, "new".into()) += 3;
    assert_eq!(*lookup(&mut m, "hit".into()), 9);
    assert_eq!(*lookup(&mut m, "new".into()), 45);
    assert_eq!(m.len(), 2);
}
'''
    if task == '4':
        src += '''
#[test]
fn repeated_calls_preserve_the_snapshot() {
    let mut c = Counter { value: 7, label: "custom".into() };
    assert_eq!(step(&mut c), "before=custom");
    assert_eq!(step(&mut c), "before=count=8");
    assert_eq!((c.value, c.label.as_str()), (9, "count=9"));
}
'''
    put(root, 'src/main.rs', src)


def generate(participant, dest):
    plan = schedule(participant)
    # Exclusive creation protects completed sessions from a second invocation.
    dest.mkdir(mode=0o700, parents=True, exist_ok=False)
    for task in '12345':
        build_task(dest / f'T{task}', task)
    with (dest / 'moderator.csv').open('x', encoding='utf-8', newline='') as f:
        sheet = csv.DictWriter(f, fieldnames=HEADERS)
        sheet.writeheader()
        for slot, (task, condition) in enumerate(plan, 1):
            sheet.writerow(dict(slot=slot, task=f'T{task}', condition=condition))
    return '  '.join(f'T{t} ({c})' for t, c in plan)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('participant', type=int, choices=range(1, 16))
    parser.add_argument('directory', type=Path, help='A new private directory outside the checkout')
    args = parser.parse_args()
    try:
        print(generate(args.participant, args.directory))
    except FileExistsError:
        parser.error('Choose a new directory. Existing data was preserved.')


if __name__ == '__main__':
    main()
