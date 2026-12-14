"""Read hand-written Rust programs paired with explicit results and caller tests."""
import json
from pathlib import Path
import upstream

HERE = Path(__file__).resolve().parent


def cases():
    sources = json.loads((HERE / 'upstream.json').read_bytes())['sources']
    index = {Path(s['path']).stem: s for s in sources}
    for path in sorted((HERE / 'contracts').glob('*.rs')):
        data = path.read_text(encoding='utf-8')
        for record in data.split('// case ')[1:]:
            meta, rust = record.split('\n', 1)
            alias, stem, cost = meta.split()
            source = index.pop(stem)
            common, rest = rust.split('// failing\n')
            before, rest = rest.split('// reference\n')
            after, test = rest.split('// contract\n')
            yield dict(path=alias, family=source['family'], source=upstream.BASE + source['path'],
                       cost=int(cost), edition='2021', before=common + before, reference=common + after,
                       test='#[test]\nfn contract() {\n' + test.strip() + '\n}\n')
    if index:
        raise ValueError(f'No contract for {list(index)}')
