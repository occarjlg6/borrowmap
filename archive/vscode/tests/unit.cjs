const { test } = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs/promises');
const os = require('node:os');
const { sources, patch, relevant, html, sourcePath, column, reconcile } = require('../core.cjs');

test('ownership diagnostics only, accepts rust-analyzer URL codes', () => {
  assert.equal(relevant({ severity: 0, code: 'E0502' }), true);
  assert.equal(relevant({ severity: 0, code: { value: 'E0382' } }), true);
  assert.equal(relevant({ severity: 0, message: 'lifetime may not live long enough' }), true);
  assert.equal(relevant({ severity: 0, code: 'E0308' }), false);
  assert.equal(relevant({ severity: 1, code: 'E0502' }), false);
});

test('hover identifies named and elided ties in the signature, including methods', () => {
  const keys = [
    ["fn label<'a>(catalog: &'a Catalog, sku: &'a str) -> &'a str", ['catalog', 'sku']],
    ["fn label<'a>(catalog: &Catalog, sku: &'a str) -> &'a str", ['sku']],
    ['fn label(path: &str) -> &str', ['path']],
    ['fn label(&self, k: &K) -> Option<&str>', ['self']],
    ["pub fn label<'a>(&'a self, path: &'a str) -> &str", ['self', 'path']],
    ["pub fn label<'a,T>(items: &'a [T], i: usize) -> Option<&'a T>", ['items']],
    ["fn label<'a,'b>(x:&'a str, y:&'b String) -> (&'a str,&'b String)", ['x', 'y']],
    ["fn label<'a>(x:&'a String) -> Cow<'a, str>", ['x']],
    ["fn label(x: &str) -> &'static str", []],
    ['fn label(x: &str,y: &str) -> &str', []],
    ['fn label(x: &str) -> String', []],
    ["fn label<'a, T>(x: &'a str, f: fn(&str) -> &str) -> &'a str", []],
  ];
  for (const [signature, key] of keys)
    assert.deepEqual(sources(signature + ' { todo!() }', 'label'), key, signature);
});

test('safe editor byte offsets, supplementary characters, CRLF and stale ranges', () => {
  const original = '𐐒é\r\n12345';
  const edit = { start: 8, end: 10, original, before: '12', replacement: 'ab' };
  assert.equal(column(original, 3), 3);
  assert.equal(patch(original, [edit]), '𐐒é\r\nab345');
  assert.equal(
    patch(original, [{ ...edit, start: 13, end: 13, before: '', replacement: '!' }, edit]),
    '𐐒é\r\nab345!',
  );
  assert.throws(() => patch('stale', [edit]));
  assert.throws(() => patch(original, [{ ...edit, start: 1, end: 1, before: '' }]));
  assert.throws(() => patch(original, [edit, edit]));
});

test('only Rust sources under the trusted folder are eligible for navigation and edits', async (t) => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'borrowmap-path-'));
  t.after(() => fs.rm(dir, { recursive: true, force: true }));
  const root = path.join(dir, 'workspace');
  await fs.mkdir(root);
  await fs.writeFile(path.join(root, 'normal.rs'), '');
  await fs.writeFile(path.join(dir, 'sibling.rs'), '');
  await fs.symlink(path.join(dir, 'sibling.rs'), path.join(root, 'link.rs'));
  assert.equal(await sourcePath(root, 'normal.rs'), path.join(root, 'normal.rs'));
  for (const name of ['../sibling.rs', 'link.rs', 'Cargo.toml', path.join(root, 'normal.rs')])
    await assert.rejects(sourcePath(root, name));
});

test('report source and compiler output survive script delimiters and replacement sequences', () => {
  const template =
    '<meta content="script-src \'unsafe-inline\'"><script><!--REPORT--></script><script><!--APP--></script>';
  const result = html(template, '', 'true', { title: '</script><script>$&' });
  assert.equal(result.split('</script>').length, 3);
  assert.match(result, /script-src 'nonce-/);
  assert.equal(result.includes('<!--REPORT-->'), false);
  assert.equal(JSON.parse(result.match(/<script[^>]*>([^<]*)/)[1]).title, '</script><script>$&');
});

test('a later check distinguishes moved errors, new cases, and closed cases from incomplete ones', () => {
  const existing = {
    kind: 'borrow',
    id: 'file:2',
    code: 'E0499',
    pins: [{ file: 'file', line: 2, text: 'x = b;' }],
  };
  const run = { kind: 'run', id: 'test', package: 'store', pins: [] };
  const moved = { ...existing, id: 'file:3', pins: [{ ...existing.pins[0], line: 3 }] };
  const result = { cases: [moved, { ...existing, id: 'file:4', code: 'E0502' }] };
  const previous = { cases: [existing, run] };
  reconcile(previous, result);
  assert.equal(result.cases.length, 2);
  assert.equal(result.cases[0].new, undefined);
  assert.equal(result.cases[1].new, true);
  const closed = { cases: [], ok: true, tests: { failed: [], skipped: ['store'], errors: [] } };
  reconcile(previous, closed);
  assert.deepEqual(
    closed.cases.map((c) => c.id),
    ['file:2'],
  );
  assert.ok(closed.cases[0].closed);
});

test('clone trials use exact source bytes at the cursor and ignore string literals', () => {
  const { cloneEdit } = require('../core.cjs');
  const source = 'fn demo(){ let x = "✨.clone()"; let y = value.clone(); let a = Rc::clone(&b); }';
  assert.equal(cloneEdit('a.rs', source, source.indexOf('clone')), undefined);
  const edit = cloneEdit('a.rs', source, source.indexOf('value.') + 6);
  assert.equal(patch(source, [{ ...edit, original: source }]), source.replace('value.clone()', 'value'));
  const other = cloneEdit('a.rs', source, source.lastIndexOf('clone'));
  assert.equal(patch(source, [{ ...other, original: source }]), source.replace('Rc::clone(&b)', 'b'));
});

test('draft comparisons are anchored on disk, never re-applied to unsaved buffers', () => {
  const { markDrafts } = require('../core.cjs');
  const edit = { file: 'x.rs', start: 0, end: 3, before: 'abc', replacement: 'def' };
  const submitted = { edits: [{ ...edit, original: 'abc' }] };
  const alternative = { edits: [{ ...edit, original: 'abc', replacement: 'ghi' }] };
  const other = { edits: [{ ...edit, file: 'y.rs' }] };
  const drafts = markDrafts({ cases: [{ fixes: [submitted, alternative, other] }] }, { edits: [edit] });
  assert.equal(drafts.get('x.rs').before, 'abc');
  assert.equal(submitted.inEditor, true);
  assert.equal(alternative.inEditor, false);
  assert.equal(alternative.touchesDraft, true);
  assert.equal(other.touchesDraft, undefined);
});
