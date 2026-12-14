// The snapshot cannot run Cargo, write files or load remote resources.
// All values derived from the workspace render as text.
(() => {
  'use strict';
  // Keep the original text for copy actions and source column arithmetic.
  const visible = (s) =>
    s.replace(
      /[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g,
      (c) => '\\u{' + c.codePointAt(0).toString(16) + '}',
    );
  function el(tag, cls, ...children) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    for (const child of children)
      if (child != null && child !== false)
        node.append(typeof child === 'string' && tag !== 'textarea' ? visible(child) : child);
    return node;
  }
  const span = (cls, ...parts) => el('span', cls, ...parts);
  const div = (cls, ...parts) => el('div', cls, ...parts);
  const code = (text) => el('code', '', text);
  const $ = (sel) => document.querySelector(sel);
  const primary = (c) => c.pins.find((p) => p.primary) || c.pins[0];
  const where = (p) => [p.file, p.line, p.col || 1].join(':');
  function button(cls, label, action) {
    const b = el('button', cls, label);
    b.type = 'button';
    b.onclick = action;
    return b;
  }
  function disclosure(title, ...children) {
    return el('details', '', el('summary', '', title), ...children);
  }
  let timeout;
  function notice(msg) {
    clearTimeout(timeout);
    $('#notice').textContent = msg;
    timeout = setTimeout(() => ($('#notice').textContent = ''), 2400);
  }
  function copy(text, label) {
    return button('copy', label, async () => {
      try {
        await navigator.clipboard.writeText(text);
        notice('Copied');
      } catch {
        // A local file may not have clipboard access.
        const selection = el('textarea', 'manual-copy', text);
        selection.readOnly = true;
        selection.setAttribute('aria-label', 'Copy this selection');
        selection.onblur = () => selection.remove();
        document.body.append(selection);
        selection.select();
        notice('Press Ctrl+C or ⌘C, then click outside to close');
      }
    });
  }
  const report = JSON.parse($('#report').textContent);
  const items = [...report.cases, ...(report.other || [])];
  const label = (c) =>
    c.kind === 'audit'
      ? { public: 'Public API', private: 'Private signature', copy: 'Copy' }[c.category] || 'Audit'
      : c.code || (c.kind === 'send' ? 'Send' : c.kind);
  const project = visible(report.workspace?.split(/[\\/]/).filter(Boolean).pop() || 'Workspace');
  const date = report.timestamp && new Date(report.timestamp * 1000).toLocaleString();
  document.title = project + ' · BorrowMap';
  $('#workspace').textContent = project;
  $('#compiler').textContent = 'rustc ' + report.by.version;
  const theme = (dark) => {
    document.documentElement.dataset.mode = dark ? 'dark' : 'light';
    $('#theme').textContent = dark ? 'Light mode' : 'Dark mode';
  };
  theme(matchMedia('(prefers-color-scheme: dark)').matches);
  $('#theme').onclick = () => theme(document.documentElement.dataset.mode !== 'dark');
  $('#footer').append(code(report.by.command), span('', date && date + ' · ', 'Read-only report'));
  const position = new Map();
  let active = 0,
    pick = 0;
  if (items.length > 1) {
    const select = el('select', '');
    select.setAttribute('aria-label', 'Select diagnostic');
    items.forEach((c, i) => {
      const option = el(
        'option',
        '',
        i + 1 + ' / ' + items.length + '    ' + label(c) + '   ' + where(primary(c)),
      );
      option.value = String(i);
      select.append(option);
    });
    select.onchange = () => show(select.selectedIndex);
    $('#switcher').append(
      select,
      button('', '← Previous', () => show(active - 1)),
      button('', 'Next →', () => show(active + 1)),
    );
  }
  const accent = (p) => {
    if (p.role === 'signature') return 'tie';
    if (p.primary) return 'error';
    if (['last_use', 'bound', 'scope_end'].includes(p.role)) return 'tail';
    return 'start';
  };
  function source(c) {
    const area = div('evidence');
    const files = new Map();
    const first = primary(c);
    files.set(first.file, []);
    c.pins.forEach((p, i) => {
      if (!files.has(p.file)) files.set(p.file, []);
      files.get(p.file).push({ ...p, number: i + 1 });
    });
    for (const [file, pins] of files) {
      const pin = pins.find((p) => p.primary) || pins[0];
      const lines = new Map();
      for (const p of pins) {
        for (const row of p.context || []) lines.set(row.line, row.text);
      }
      for (const p of pins) lines.set(p.line, p.text);
      const target = where(pin);
      const head = div('strip', code(target), copy(target, 'Copy location'));
      const box = div('source', head);
      let prev = -1;
      for (const [line, raw] of [...lines].sort(([a], [b]) => a - b)) {
        const marks = pins.filter((p) => p.line === line);
        if (prev > 0 && line > prev + 1) box.append(div('gap', '⋯'));
        prev = line;
        const text = Array.from(raw || '');
        const src = code('');
        let cursor = 0;
        for (const p of marks.sort((a, b) => a.col - b.col)) {
          const begin = Math.max(cursor, p.col - 1);
          const end = Math.min(text.length, p.end_line > line ? text.length : p.end_col - 1);
          if (!(end > begin)) continue;
          src.append(
            visible(text.slice(cursor, begin).join('')),
            el('mark', c.kind === 'audit' ? 'tail' : accent(p), text.slice(begin, end).join('')),
          );
          cursor = end;
        }
        src.append(visible(text.slice(cursor).join('')));
        const tone = marks.find((p) => p.primary) || marks[0];
        const stamp = span('gutter', String(line));
        const row = div(
          'row ' + (tone ? (c.kind === 'audit' ? 'tail' : accent(tone)) : 'context'),
          stamp,
          src,
        );
        for (const p of marks) {
          const message =
            p.role === 'signature' && c.lens?.argument
              ? 'The return lifetime is tied to ' + c.lens.argument + '.'
              : p.label;
          if (c.kind !== 'audit' || message !== c.title)
            row.append(div('annotation ' + accent(p), span('number', String(p.number)), message));
        }
        box.append(row);
      }
      if (c.lens?.experiment === 'accepted' && pins.some((p) => p.role === 'signature')) {
        box.append(div('note', '✓  rustc accepted removing this lifetime tie.'));
      }
      area.append(box);
    }
    if (c.lens?.type && !c.pins.some((p) => p.role === 'signature')) {
      area.append(
        div(
          'signature',
          code(c.lens.callee + ' · ' + c.lens.type),
          div('', 'The return may borrow from ' + c.lens.result_borrows_from.join(' or ') + '.'),
        ),
      );
    }
    if (c.rendered) area.append(disclosure('Original compiler diagnostic', el('pre', '', c.rendered)));
    return area;
  }
  function patch(f) {
    const box = div('patch');
    const lines = (f.patch || '').replace(/\n$/, '').split('\n');
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      const cls = /^(--- |\+\+\+ |@@)/.test(line)
        ? 'hunk'
        : line[0] === '-'
          ? 'remove'
          : line[0] === '+'
            ? 'insert'
            : '';
      // For a single-line substitution, show the smallest changed span.
      // Never pair up different statements in a multi-line edit.
      if (
        cls === 'remove' &&
        !lines[i - 1]?.startsWith('-') &&
        lines[i + 1]?.startsWith('+') &&
        !lines[i + 2]?.startsWith('+')
      ) {
        const old = Array.from(line),
          next = Array.from(lines[++i]);
        let start = 1,
          end = 0;
        const common = Math.min(old.length, next.length);
        while (start < common && old[start] === next[start]) start++;
        while (start + end < common && old.at(-end - 1) === next.at(-end - 1)) end++;
        for (const row of [old, next]) {
          const to = row.length - end;
          box.append(
            el(
              'code',
              row === old ? 'remove' : 'insert',
              row.slice(0, start).join(''),
              el('strong', '', row.slice(start, to).join('')),
              row.slice(to).join(''),
            ),
          );
        }
      } else box.append(el('code', cls, line));
    }
    return box;
  }
  function tests(f) {
    if (!f.tests) return;
    const t = f.tests;
    const summary = div('test-result', span('', 'Tests'), t.before + ' → ' + t.after);
    const errors = [...(t.after_failures || []), ...(t.errors || [])];
    if (errors.length)
      summary.append(disclosure('Failures after this edit', el('pre', 'reason', errors.join('\n'))));
    return summary;
  }
  function preview(f) {
    const panel = $('#preview');
    const applicable = Number.isSafeInteger(f.number) && f.number > 0;
    const title = div(
      'strip',
      span(
        '',
        (applicable ? 'Diff ' + f.number : 'Review only') +
          ' · ' +
          (f.scope || 'checked target') +
          (f.origin === 'rustc' ? ' · rustc hint' : ''),
      ),
      copy(f.patch, 'Copy patch'),
    );
    panel.replaceChildren(title, patch(f));
    if (f.tests) panel.append(tests(f));
    if (items[active].kind === 'audit') {
      panel.append(
        div('test-result', 'Review behavior before applying. Removing a copy can change side effects.'),
      );
    }
    if (applicable) {
      const cmd = 'cargo borrowmap apply ' + f.number;
      panel.append(div('apply', code(cmd), copy(cmd, 'Copy command')));
    }
  }
  function choose(i) {
    const fixes = items[active].fixes.filter((f) => f.check === 'ok');
    if (!fixes[i]) return;
    position.set(active, i);
    pick = i;
    document.querySelectorAll('.option').forEach((el, j) => el.setAttribute('aria-pressed', String(i === j)));
    preview(fixes[i]);
  }
  function changes(c) {
    const area = div('changes');
    const ok = c.fixes.filter((f) => f.check === 'ok');
    const other = c.fixes.filter((f) => f.check !== 'ok');
    if (c.kind === 'audit' && c.category !== 'copy') {
      const finding = ok[0];
      const title = c.category === 'public' ? 'Public API decision' : 'Review the private signature';
      const info = div('empty', el('b', '', title));
      if (finding) {
        info.append(
          div('', finding.cost),
          div('proof', finding.proof + ' · ' + (finding.scope || 'checked target')),
        );
        if (finding.tests) info.append(tests(finding));
        if (c.category === 'public')
          info.append(div('', 'Review downstream callers before changing a public signature.'));
      }
      area.append(info);
      return area;
    }
    if (ok.length) {
      const list = div(
        'choices',
        div('columns', span('', 'Change · lowest cost first'), span('', 'Cost'), span('', 'Proof')),
      );
      ok.forEach((f, i) => {
        const b = button('option', span('name', span('rank', f.number || '–'), span('', f.title)), () =>
          choose(i),
        );
        const proof = span('proof', f.proof);
        if (f.tests?.new_failures)
          proof.append(
            span(
              'reason',
              ' · ' + f.tests.new_failures + ' new test failure' + (f.tests.new_failures === 1 ? '' : 's'),
            ),
          );
        else if (f.tests?.incomplete) proof.append(span('reason', ' · tests incomplete'));
        b.append(span('expense', f.cost), proof);
        list.append(b);
      });
      const panel = div('selection');
      panel.id = 'preview';
      panel.setAttribute('aria-live', 'polite');
      area.append(list, panel);
    } else {
      const heading =
        c.kind === 'other' ? 'Other compiler error' : 'No local fix found · ' + other.length + ' tried';
      area.append(div('empty', el('b', '', heading), c.guidance && div('', c.guidance)));
    }
    if (other.length) {
      const rows = other.map((f) =>
        disclosure(f.check + ' · ' + f.title, el('pre', 'reason', f.error || f.proof), patch(f)),
      );
      area.append(disclosure('Other attempts (' + rows.length + ')', ...rows));
    }
    return area;
  }
  function show(i) {
    const c = items[i];
    if (!c) return;
    active = i;
    if (items.length > 1) {
      $('#switcher select').selectedIndex = i;
      const [prev, next] = document.querySelectorAll('#switcher button');
      prev.disabled = i === 0;
      next.disabled = i === items.length - 1;
    }
    const error = el(
      'h1',
      '',
      span(c.kind === 'audit' ? 'badge audit' : 'badge', label(c)),
      span('title', c.title),
    );
    const grid = div('grid', source(c), changes(c));
    $('#case').replaceChildren(error, grid);
    if ($('#preview')) choose(position.get(i) || 0);
  }
  if (items.length) show(0);
  else
    $('#case').replaceChildren(
      el(
        'h1',
        '',
        report.ok
          ? report.audit
            ? 'No audit findings'
            : 'No ownership errors found'
          : 'Compiler check incomplete',
      ),
    );
  document.addEventListener('keydown', (e) => {
    if (e.target.closest('select,textarea,input') || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.key === 'j' || e.key === 'k') show(active + (e.key === 'j' ? 1 : -1));
    if (e.target.closest('.option') && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      choose(pick + (e.key === 'ArrowDown' ? 1 : -1));
      $('.option[aria-pressed=true]').focus();
    }
  });
})();
