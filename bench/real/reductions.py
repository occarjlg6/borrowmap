"""Read hand-written Rust programs paired with explicit results and caller tests."""
import json
from pathlib import Path
import upstream

HERE = Path(__file__).resolve().parent


def example(alias, family, source, cost, rust):
    common, rest = rust.split('// failing\n')
    before, rest = rest.split('// reference\n')
    after, test = rest.split('// contract\n')
    return dict(path=alias, family=family, source=source,
                cost=int(cost), edition='2021', before=common + before, reference=common + after,
                test='#[test]\nfn contract() {\n' + test.strip() + '\n}\n')


def changes(replication=False):
    name = 'replication.rs' if replication else 'changes.rs'
    data = (HERE / name).read_text(encoding='utf-8')
    for record in data.split('// change ')[1:]:
        meta, rust = record.split('\n', 1)
        alias, family, cost, revision = meta.split()
        repo, sha = revision.split('@')
        if len(sha) != 40 or not all(c in '0123456789abcdef' for c in sha):
            raise ValueError(f'Bad revision for {alias}')
        url = f'https://github.com/{repo}/commit/{sha}'
        yield example(alias, family, url, cost, rust)


def cases():
    sources = json.loads((HERE / 'upstream.json').read_bytes())['sources']
    index = {Path(s['path']).stem: s for s in sources}
    for path in sorted((HERE / 'contracts').glob('*.rs')):
        data = path.read_text(encoding='utf-8')
        for record in data.split('// case ')[1:]:
            meta, rust = record.split('\n', 1)
            alias, stem, cost = meta.split()
            source = index.pop(stem)
            yield example(alias, source['family'], upstream.BASE + source['path'], cost, rust)
    if index:
        raise ValueError(f'No contract for {list(index)}')
