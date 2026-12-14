"""Verify the synthetic study kit without starting a participant or owner log."""
from collections import Counter
import csv
import json
from pathlib import Path
import subprocess as sp
import tempfile
import unittest

import tasks


class TestKit(unittest.TestCase):
    def test_orders(self):
        for size in (9, 15):
            plans = [tasks.schedule(i) for i in range(1, size + 1)]
            for plan in plans:
                self.assertEqual(sorted(t for t, _ in plan), list('1234'))
                self.assertIn(''.join(c for _, c in plan), ['ABBA', 'BAAB'])
            for task in '1234':
                counts = Counter(dict(plan)[task] for plan in plans)
                self.assertEqual(abs(counts['A'] - counts['B']), 1)
                for k in range(3):
                    tier = Counter(dict(plan)[task] for plan in plans[k::3])
                    self.assertEqual(abs(tier['A'] - tier['B']), 1)
            for i in range(0, size - 1, 2):
                self.assertTrue(all(x == y and a != b for (x, a), (y, b) in zip(plans[i], plans[i + 1])))

    def test_kit_is_fresh_and_blank(self):
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / 'kit'
            tasks.generate(1, out)
            with self.assertRaises(FileExistsError):
                tasks.generate(1, out)
            with (out / 'moderator.csv').open() as f:
                rows = list(csv.DictReader(f))
            self.assertEqual(len(rows), 4)
            self.assertTrue(all(not row[k] for row in rows for k in tasks.HEADERS[3:]))
            self.assertFalse(any(out.rglob('target')))

    def test_failing_baselines_and_known_repairs(self):
        def run(root, *cmd):
            return sp.run(['cargo', *cmd, '--offline', '--workspace'], cwd=root,
                          timeout=90, capture_output=True, text=True)
        with tempfile.TemporaryDirectory() as td:
            base = Path(td) / 'kit'
            tasks.generate(8, base)
            for task, expected in enumerate(['E0382', 'E0502', 'E0499', 'E0502', 'E0506'], 1):
                root = base / f'T{task}'
                with self.subTest(task=task):
                    before = run(root, 'check', '--message-format=json')
                    self.assertEqual(before.returncode, 101, before.stderr)
                    errors = [m['message'] for m in map(json.loads, before.stdout.splitlines())
                              if m['reason'] == 'compiler-message' and m['message']['level'] == 'error']
                    self.assertTrue(errors)
                    self.assertEqual({e['code']['code'] for e in errors}, {expected})
                    path = root / ('store/src/pricing.rs' if task == 2 else 'src/main.rs')
                    src = path.read_text()
                    if task == 1:
                        src = src.replace('name: String', 'name: &str').replace('log_name(user)', 'log_name(&user)')
                    elif task == 2:
                        src = src.replace("catalog: &'a Catalog", "catalog: &Catalog")
                    elif task == 3:
                        src = (src[:src.index('    if let Some')] + '    cache.entry(key).or_insert(42)'
                               + src[src.index('\n}'):])
                    elif task == 4:
                        # Both versions compile, only the original event order passes.
                        path.write_text(src.replace('    let before = c.view();\n    c.inc();',
                                                    '    c.inc();\n    let before = c.view();'))
                        wrong = run(root, 'test')
                        self.assertEqual(wrong.returncode, 101)
                        self.assertIn('test result: FAILED', wrong.stdout)
                        src = src.replace('before = c.view()', 'before = c.view().to_owned()')
                    else:
                        src = src.replace('snapshot = &count', 'snapshot = count')
                    path.write_text(src)
                    result = run(root, 'test')
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn('1 passed' if task != 4 else '2 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
