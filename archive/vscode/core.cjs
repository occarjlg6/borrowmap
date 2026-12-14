const path = require('node:path');
const fs = require('node:fs/promises');
const { randomBytes } = require('node:crypto');
const { parser } = require('@lezer/rust');

// rust-analyzer supplies both string codes and DiagnosticCode objects with a target URL.
const ownership =
  /^E(?:0106|0261|0309|031[01]|0373|038[124]|0477|049[19]|050[0-35-9]|0515|052[14]|0581|059[467]|0621|0700|071[36])$/;
function relevant(d) {
  const code = d.code?.value ?? d.code;
  return d.severity === 0 && (ownership.test(code) || /lifetime may not live long enough/.test(d.message));
}

function inside(root, file) {
  const rel = path.relative(root, file);
  return rel !== '' && !path.isAbsolute(rel) && rel !== '..' && !rel.startsWith('..' + path.sep);
}

// The webview never supplies paths or replacement text. Even diagnostic locations
// supplied by rustc (especially via macros) need not be workspace files.
async function sourcePath(root, name) {
  if (typeof name !== 'string' || path.isAbsolute(name) || !name.endsWith('.rs'))
    throw new Error('That location is outside the Rust workspace.');
  const file = path.resolve(root, name);
  if (
    !inside(root, file) ||
    !inside(await fs.realpath(root), await fs.realpath(file)) ||
    !(await fs.stat(file)).isFile()
  )
    throw new Error('Open a Rust source file inside this workspace.');
  return file;
}

// rustc uses 1-based scalar columns, the editor uses 0-based UTF-16 offsets.
function column(text, col) {
  return Array.from(text)
    .slice(0, Math.max((col || 1) - 1, 0))
    .join('').length;
}

// Cargo edits are byte offsets, including CRLF. Refuse mismatched snapshots and
// overlaps. An insertion also needs the full snapshot to anchor it in the file.
function patch(original, edits) {
  const bytes = Buffer.from(original);
  const parts = [];
  let pos = 0,
    prior = -1;
  for (const e of [...edits].sort((a, b) => a.start - b.start)) {
    if (e.original !== original)
      throw new Error('The file has changed since this check. Save and check again.');
    const { start, end, replacement, before } = e;
    if (
      !Number.isSafeInteger(start) ||
      !Number.isSafeInteger(end) ||
      start === prior ||
      start < pos ||
      end < start ||
      end > bytes.length ||
      (bytes[start] & 0xc0) === 0x80 ||
      (bytes[end] & 0xc0) === 0x80 ||
      bytes.subarray(start, end).toString() !== before ||
      typeof replacement !== 'string'
    )
      throw new Error('The proposed edit does not match the source.');
    parts.push(bytes.subarray(pos, start).toString(), replacement);
    prior = start;
    pos = end;
  }
  return parts.join('') + bytes.subarray(pos).toString();
}

// A signature hint describes the contract visible at a call. It does not
// inspect the body or infer the value chosen at run time. Rust Reference,
// lifetime elision in functions, lifetime-elision.function.{unique,receiver}.
function sources(declaration, expectedName) {
  const text = (n) => declaration.slice(n.from, n.to);
  const item = parser.parse(declaration).topNode.getChild('FunctionItem');
  const args = item?.getChild('ParamList');
  const result = item?.getChild('->')?.nextSibling;
  const id = item?.getChild('BoundIdentifier');
  if (!id || !result || !args || text(id) !== expectedName) return [];
  let invalid = false;
  const lifetime = (n) => (n && text(n) !== "'_" ? text(n) : '');
  function ties(node) {
    const found = [];
    function visit(n) {
      // Nested function types, impl Trait and higher-ranked bounds can
      // introduce their own lifetimes. Prefer silence over a guess.
      if (n.type.isError || ['FunctionType', 'AbstractType', 'TraitBounds', 'ForLifetimes'].includes(n.name))
        invalid = true;
      if (n.name === 'Lifetime') found.push(lifetime(n));
      if (
        (n.name === 'ReferenceType' || (n.name === 'SelfParameter' && n.getChild('&'))) &&
        !n.getChild('Lifetime')
      )
        found.push('');
      for (let child = n.firstChild; child; child = child.nextSibling) visit(child);
    }
    visit(node);
    return found;
  }
  const inputs = new Map();
  let self;
  for (let node = args.firstChild; node; node = node.nextSibling) {
    if (node.type.isError) return [];
    if (!['Parameter', 'SelfParameter'].includes(node.name)) continue;
    const name = node.name === 'SelfParameter' ? 'self' : node.getChild('BoundIdentifier');
    if (!name) return [];
    for (const tie of ties(node)) {
      const key = tie || Symbol();
      if (name === 'self') self = key;
      if (!inputs.has(key)) inputs.set(key, []);
      inputs.get(key).push(name === 'self' ? name : text(name));
    }
  }
  const implied = self ?? (inputs.size === 1 ? inputs.keys().next().value : undefined);
  const names = new Set();
  for (const tie of ties(result)) {
    if (tie === "'static") continue;
    const tied = inputs.get(tie || implied);
    if (!tied) return [];
    for (const name of tied) names.add(name);
  }
  return invalid ? [] : [...names];
}

function html(template, styles, script, data) {
  const nonce = randomBytes(18).toString('base64');
  return template
    .replace("script-src 'unsafe-inline'", "script-src 'nonce-" + nonce + "'")
    .replaceAll('<script', '<script nonce="' + nonce + '"')
    .replace('<!--STYLE-->', () => styles)
    .replace('<!--APP-->', () => script)
    .replace('<!--REPORT-->', () => JSON.stringify(data).replaceAll('<', '\\u003c'));
}

// A line number is not an identity. Consume one previous entry per match, so
// two errors on identical lines in different functions stay distinguishable.
function reconcile(previous, next) {
  function key(c) {
    const p = c.pins.find((x) => x.primary) || c.pins.find((x) => x.role === 'conflict') || c.pins[0] || {};
    return JSON.stringify([c.package, c.function, c.code, c.kind, c.title, p.file, p.text?.trim()]);
  }
  const old = [...previous.cases];
  for (const c of next.cases) {
    const i = old.findIndex((o) => !o.closed && key(o) === key(c));
    if (i === -1) c.new = true;
    else old.splice(i, 1);
  }
  // An absent diagnostic may simply come from a skipped target. We only
  // report closure when the relevant step was completed successfully.
  for (const c of old) {
    if (c.kind === 'experiment') continue;
    const complete =
      c.kind === 'run'
        ? next.tests?.failed?.length === 0 &&
          next.tests?.errors?.length === 0 &&
          !next.tests?.skipped?.includes(c.package)
        : next.ok === true;
    if (!c.closed && !complete) continue;
    if (next.cases.some((x) => x.id === c.id)) continue;
    next.cases.push({ ...c, closed: true, closedAt: c.closedAt || new Date().toISOString(), new: false });
  }
}

// Limit the trial to calls whose syntax identifies a receiver. The compiler
// checks the alternative. A successful build alone cannot justify removal.
function cloneEdit(file, source, offset) {
  if (Buffer.byteLength(source) > 1024 * 1024) return;
  const text = (n) => source.slice(n.from, n.to);
  let candidate;
  parser.parse(source).iterate({
    enter(cursor) {
      if (cursor.name !== 'CallExpression' || cursor.from > offset || cursor.to < offset) return;
      const call = cursor.node;
      const field = call.getChild('FieldExpression');
      const args = call.getChild('ArgList');
      if (!args) return;
      let from = call.from;
      let replacement = '';
      if (field) {
        from = field.firstChild.to;
        if (offset < from || !/^\s*\.\s*clone\s*\(\s*\)$/.test(source.slice(from, call.to))) return;
      } else {
        const scoped = call.getChild('ScopedIdentifier');
        if (!scoped || !/^(?:Rc|Arc|Clone)::clone$/.test(text(scoped))) return;
        const single = text(args).match(/^\(\s*&\s*([A-Za-z_]\w*)\s*\)$/);
        if (!single) return;
        replacement = single[1];
      }
      const before = source.slice(from, call.to);
      const start = Buffer.byteLength(source.slice(0, from));
      candidate = { file, start, end: start + Buffer.byteLength(before), replacement, before };
    },
  });
  return candidate;
}
// A submitted buffer is already applied in VS Code. Identify it by the
// original bytes and replacement, never by its human-readable title.
function markDrafts(report, candidate) {
  const drafts = new Map(candidate?.edits.map((e) => [e.file, e]));
  if (!drafts.size) return drafts;
  for (const c of report.cases) {
    for (const fix of c.fixes || []) {
      if (!fix.edits?.some((e) => drafts.has(e.file))) continue;
      fix.touchesDraft = true;
      fix.inEditor =
        fix.edits.length === drafts.size &&
        fix.edits.every((e) => {
          const draft = drafts.get(e.file);
          return (
            draft &&
            e.start === draft.start &&
            e.end === draft.end &&
            e.original === draft.before &&
            e.replacement === draft.replacement
          );
        });
    }
  }
  return drafts;
}

module.exports = {
  markDrafts,
  relevant,
  inside,
  sourcePath,
  column,
  patch,
  sources,
  html,
  reconcile,
  cloneEdit,
};
