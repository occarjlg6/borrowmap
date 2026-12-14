// The snapshot cannot run Cargo, write files or load remote resources.
// All values derived from the workspace render as text.
(() => {
  'use strict';
  // Keep the original text for copy actions and source column arithmetic.
  const visible = (s) =>
    s.replace(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, (c) => '\\u{' + c.codePointAt(0).toString(16) + '}');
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
  const primary = (c) => c.pins.find((p) => p.macro_call) || c.pins.find((p) => p.primary) || c.pins[0];
  const where = (p) => (p.file_only ? p.file : [p.file, p.line, p.col || 1].join(':'));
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
  const project = visible(report.workspace?.split(/[\\/]/).filter(Boolean).pop() || 'Workspace');
  const label = (c) =>
    c.kind === 'audit'
      ? { public: 'Public API', private: 'Private signature', copy: 'Copy' }[c.category] || 'Audit'
      : c.code || (c.kind === 'send' ? 'Send' : c.kind);
  const applicable = (f) =>
    Number.isSafeInteger(f.number) &&
    f.number > 0 &&
    f.check === 'ok' &&
    f.tier !== 'blocked' &&
    !f.tests?.new_failures &&
    !f.tests?.incomplete;
  const tier = (f) => (!applicable(f) ? 2 : f.tier === 'review' ? 1 : 0);
  const rank = (f) => (applicable(f) ? String(f.number) : '–');
  const options = (c) =>
    c.fixes.filter((f) => f.check === 'ok').sort((a, b) => tier(a) - tier(b) || (a.number || 0) - (b.number || 0));
  const command = (f) => 'cargo borrowmap apply ' + f.number + ' --report ' + report.report_id;
  const projectDate = new Date(report.timestamp * 1000);
  document.title = project + ' · BorrowMap';
  $('#workspace').textContent = project;
  $('#workspace').title = visible(report.workspace);
  if (report.git) {
    $('#revision').textContent = report.git.head + (report.git.dirty ? ' *' : '');
    $('#revision').title = 'Git HEAD' + (report.git.dirty ? ' with changes to tracked files' : '');
  }
  $('#compiler').textContent = 'rustc ' + report.by.version;
  const theme = (dark) => {
    document.documentElement.dataset.mode = dark ? 'dark' : 'light';
    $('#theme').textContent = dark ? 'Light mode' : 'Dark mode';
  };
  theme(matchMedia('(prefers-color-scheme: dark)').matches);
  $('#theme').onclick = () => theme(document.documentElement.dataset.mode !== 'dark');
  $('#keys').onclick = () => $('#help').showModal();
  $('#close').onclick = () => $('#help').close();
  function age() {
    const m = Math.floor((Date.now() - projectDate) / 60000);
    const t =
      m < -1
        ? 'check system clock'
        : m < 1
          ? 'just now'
          : m < 60
            ? m + 'm ago'
            : m < 1440
              ? Math.floor(m / 60) + 'h ago'
              : Math.floor(m / 1440) + 'd ago';
    $('#age').dateTime = projectDate.toISOString();
    $('#age').textContent = 'Snapshot · ' + t;
    $('#age').title = projectDate.toLocaleString();
    $('#snapshot').classList.toggle('old', m >= 15 || m < -1);
  }
  age();
  setInterval(age, 30000);
  $('#footer').append(code(report.by.command), span('', projectDate.toLocaleString() + ' · Read only'));
  if (report.trace?.length) {
    const rows = report.trace.map((t) =>
      div('run', span('', t.purpose), code(t.command), span('', t.ms + ' ms · ' + (t.ok ? 'passed' : 'errors'))),
    );
    $('#footer').append(disclosure('Cargo checks (' + rows.length + ')', ...rows));
  }
  const position = new Map(),
    steps = new Map();
  let active = 0,
    pick = 0,
    comparing = false,
    secondary = 1,
    fixes = [];
  if (report.audit) $('#case').setAttribute('aria-label', 'Selected audit finding');
  if (items.length > 1) {
    const select = el('select', '');
    select.setAttribute('aria-label', report.audit ? 'Select audit finding' : 'Select diagnostic');
    items.forEach((c, i) => {
      const o = el('option', '', i + 1 + ' / ' + items.length + '    ' + label(c) + '   ' + where(primary(c)));
      o.value = String(i);
      select.append(o);
    });
    select.onchange = () => show(select.selectedIndex);
    $('#switcher').hidden = false;
    $('#switcher').setAttribute('aria-label', report.audit ? 'Audit findings' : 'Compiler diagnostics');
    $('#switcher').append(
      select,
      button('', '← Previous', () => show(active - 1)),
      button('', 'Next →', () => show(active + 1)),
    );
  }
  const accent = (p) =>
    p.role === 'signature'
      ? 'tie'
      : p.primary || p.macro_call
        ? 'error'
        : ['last_use', 'bound', 'scope_end'].includes(p.role)
          ? 'tail'
          : 'start';
  const stepName = (p) =>
    ({
      origin: /borrow/.test(p.label) ? 'Borrow starts' : 'Origin',
      move: 'Value moves',
      conflict: 'Conflict',
      signature: 'Signature',
      last_use: 'Later use',
      bound: 'Bound',
      capture: 'Capture',
      await: 'Await',
      suggestion: 'Hint',
      scope_end: 'Scope ends',
    })[p.role] || 'Context';
  function focusStep(n, scroll = true) {
    const step = $('#step-' + n);
    if (!step) return;
    steps.set(active, n);
    for (const b of document.querySelectorAll('.step')) b.setAttribute('aria-current', b === step ? 'step' : 'false');
    const target = $('#pin-' + n).closest('.row');
    for (const row of document.querySelectorAll('.row')) row.classList.toggle('focused', target === row);
    if (scroll) {
      const behavior = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth';
      target.scrollIntoView({ behavior, block: 'nearest', inline: 'nearest' });
      const token = target.querySelector('mark');
      if (token) token.scrollIntoView({ behavior, block: 'nearest', inline: 'center' });
    }
  }
  function source(c) {
    const area = el('section', 'evidence');
    const nav = div('steps');
    const files = new Map([[primary(c).file, []]]);
    const audit = c.kind === 'audit';
    area.append(div('bar', el('h2', '', audit ? 'Source' : 'Source trace'), span('muted', c.package)));
    c.pins.forEach((p, i) => {
      if (!files.has(p.file)) files.set(p.file, []);
      files.get(p.file).push({ ...p, number: i + 1 });
      if (c.pins.length < 2) return;
      const b = button('step ' + accent(p), span('number', String(i + 1)), () => focusStep(i));
      b.id = 'step-' + i;
      b.title = visible(where(p) + ' · ' + p.label);
      b.setAttribute('aria-controls', 'pin-' + i);
      b.append(span('', audit ? 'Line ' + p.line : stepName(p)));
      nav.append(b);
    });
    if (nav.childElementCount) area.append(nav);
    for (const [file, pins] of files) {
      const pin = pins.find((p) => p.macro_call) || pins.find((p) => p.primary) || pins[0];
      const lines = new Map();
      for (const p of pins) for (const row of p.context || []) lines.set(row.line, row.text);
      for (const p of pins) lines.set(p.line, p.text);
      const target = where(pin);
      const head = div('strip', code(target));
      const box = div('source', head);
      const external = /^([\\/]rustc[\\/]|[A-Za-z]:[\\/]|\/)/.test(file);
      if (lines.size > new Set(pins.map((p) => p.line)).size) {
        const toggle = button('expand', '+ Context', () => {
          const open = box.classList.toggle('expanded');
          toggle.textContent = open ? '− Context' : '+ Context';
          toggle.setAttribute('aria-expanded', String(open));
        });
        toggle.setAttribute('aria-expanded', 'false');
        toggle.setAttribute('aria-label', 'Toggle surrounding lines in ' + visible(file));
        head.append(toggle);
      }
      if (!external) head.append(copy(target, 'Copy location'));
      let last = 0;
      for (const [line, raw] of [...lines].sort(([a], [b]) => a - b)) {
        const marks = pins.filter((p) => p.line === line);
        if (marks.length && last && line > last + 1) box.append(div('gap', '⋯'));
        if (marks.length) last = line;
        const text = Array.from(raw || ''),
          src = code('');
        let cursor = 0;
        for (const p of marks.sort((a, b) => a.col - b.col)) {
          const begin = Math.max(cursor, p.col - 1);
          const end = Math.min(text.length, p.end_line > line ? text.length : p.end_col - 1);
          if (!(end > begin)) continue;
          const token = el('mark', audit ? 'tail' : accent(p), text.slice(begin, end).join(''));
          src.append(visible(text.slice(cursor, begin).join('')), token);
          cursor = end;
        }
        src.append(visible(text.slice(cursor).join('')));
        if (!raw && external) src.append(el('em', 'muted', 'External source unavailable locally'));
        else if (!raw && pin.file_only) src.append(el('em', 'muted', 'File-level diagnostic'));
        const tone = marks.find((p) => p.macro_call || p.primary) || marks[0];
        const stamp = span('gutter', pin.file_only ? '·' : String(line));
        const row = div('row ' + (tone ? (audit ? 'tail' : accent(tone)) : 'context'), stamp, src);
        for (const p of marks) {
          const msg =
            p.role === 'signature' && c.lens?.argument
              ? 'The return lifetime is tied to ' + c.lens.argument + '.'
              : p.label;
          const note = div('annotation ' + (audit ? 'tail' : accent(p)), span('number', String(p.number)), msg);
          note.id = 'pin-' + (p.number - 1);
          row.append(note);
        }
        box.append(row);
      }
      if (c.lens?.experiment === 'accepted' && pins.some((p) => p.role === 'signature'))
        box.append(div('note', '✓  rustc accepted removing this lifetime tie.'));
      area.append(box);
    }
    if (c.lens?.type && !c.pins.some((p) => p.role === 'signature')) {
      const ties = c.lens.result_borrows_from;
      area.append(
        div(
          'signature',
          code(c.lens.callee + ' · ' + c.lens.type),
          ties.length ? div('', 'The return may borrow from ' + ties.join(' or ') + '.') : null,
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
    if (errors.length) summary.append(disclosure('Failures after this edit', el('pre', 'reason', errors.join('\n'))));
    return summary;
  }
  function testStatus(f) {
    const t = f.tests;
    if (!t) return 'Tests not run';
    if (t.new_failures) return t.new_failures + ' new test failure' + (t.new_failures === 1 ? '' : 's');
    if (t.incomplete) return 'Tests incomplete';
    if (t.after_failures?.length) return 'Existing failures';
    if (t.after_skipped?.length) return 'Some tests skipped';
    return t.passed ? 'Tests passed' : 'No tests ran';
  }
  function compilerProof(f) {
    // The text stream also includes the test summary. Keep it separate here.
    return f.tests
      ? f.proof.replace(/ · (?:tests ok|no tests ran|tests incomplete|existing failures|\d+ new test failures?)$/, '')
      : f.proof;
  }
  function preview(f) {
    const files = [...new Set(f.edits.map((e) => e.file))].join(', ');
    const title = span('diff-title', applicable(f) ? 'Diff ' + rank(f) : 'Review only');
    const strip = div('strip', title, code(files), copy(f.patch, 'Copy patch'));
    const panel = div('selection', strip, patch(f));
    const details = div('scope', span('', 'Checked · ' + (f.scope || 'selected target')), span('', testStatus(f)));
    panel.append(details);
    if (f.batch > 1)
      panel.append(
        div(
          'note',
          'Checked in a batch of ' +
            f.batch +
            '. The count includes other baseline errors. Apply rechecks this fix individually.',
        ),
      );
    for (const risk of f.risks || []) panel.append(div('risk', risk));
    if (f.tests) panel.append(tests(f));
    if (items[active].kind === 'audit')
      panel.append(div('risk', 'Removing a copy can change observable behavior. Review before applying.'));
    if (applicable(f)) {
      const cmd = command(f);
      panel.append(div('apply', code(cmd), copy(cmd, 'Copy command')));
    }
    return panel;
  }
  function choose(i) {
    if (!fixes[i]) return;
    if (comparing && secondary === i) secondary = pick;
    position.set(active, i);
    pick = i;
    document.querySelectorAll('.option').forEach((el, j) => el.setAttribute('aria-pressed', String(i === j)));
    if (comparing) return compare();
    $('#preview').replaceChildren(preview(fixes[pick]));
  }
  function compare() {
    const panel = $('#comparison');
    const controls = div('selectors');
    const sides = [pick, secondary];
    for (const [j, index] of sides.entries()) {
      const select = el('select', '');
      select.setAttribute('aria-label', j === 0 ? 'First fix' : 'Second fix');
      fixes.forEach((f, i) => {
        const option = el('option', '', (applicable(f) ? '#' + rank(f) : 'Review only') + ' · ' + f.title);
        option.disabled = i === sides[1 - j];
        select.append(option);
      });
      select.selectedIndex = index;
      select.onchange = () => {
        if (j === 0) choose(select.selectedIndex);
        else {
          secondary = select.selectedIndex;
          compare();
        }
        $('#comparison select:nth-child(' + (j + 1) + ')').focus();
      };
      controls.append(select);
    }
    const pair = sides.map((i) => fixes[i]);
    const matrix = el('table', 'matrix');
    const row = (title, get) => {
      const head = el('th', '', title);
      head.scope = 'row';
      const [a, b] = pair.map(get);
      matrix.append(el('tr', a === b ? 'same' : 'different', head, el('td', '', a), el('td', '', b)));
    };
    matrix.append(
      el(
        'tr',
        '',
        ...['Trade-off', ...pair.map((f) => rank(f) + '  ' + f.title)].map((t) => {
          const th = el('th', '', t);
          th.scope = 'col';
          return th;
        }),
      ),
    );
    for (const [key, label] of Object.entries({
      allocation: 'Allocation',
      effects: 'Behavior & order',
      api: 'API impact',
      synchronization: 'Synchronization',
      panic: 'Panic risk',
    }))
      row(label, (f) => f.dimensions?.[key] || 'Unknown');
    row('Checked packages', (f) => f.scope);
    row('Compiler', compilerProof);
    row('Tests', testStatus);
    const cards = pair.map((f) => div('side', el('h3', '', rank(f) + '  ' + f.title), preview(f)));
    panel.replaceChildren(controls, matrix, div('pair', ...cards));
  }
  function toggle() {
    if (!$('#compare')) return;
    comparing = !comparing;
    $('.grid').hidden = comparing;
    $('#comparison').hidden = !comparing;
    if (comparing) {
      secondary = pick === 0 ? 1 : 0;
      compare();
    } else {
      $('#comparison').replaceChildren();
      choose(pick);
    }
    $('#compare').textContent = comparing ? '← Back to fixes' : 'Compare 2';
    $('#compare').setAttribute('aria-pressed', String(comparing));
    $('#compare').focus({ preventScroll: true });
    $('#compare').scrollIntoView({ block: 'nearest' });
  }
  function changes(c) {
    const area = el('section', 'changes');
    const other = c.fixes.filter((f) => f.check !== 'ok');
    const audit = c.kind === 'audit';
    area.append(
      div(
        'bar',
        el('h2', '', audit ? 'Audit result' : fixes.length ? 'Checked fixes' : 'Next step'),
        span('muted', fixes.length ? fixes.filter(applicable).length + ' applicable' : ''),
      ),
    );
    if (audit && c.category !== 'copy') {
      const f = fixes[0],
        pub = c.category === 'public';
      const info = div('empty', el('b', '', pub ? 'Public API decision' : 'Review the private signature'));
      if (f) {
        info.append(div('', f.cost), div('proof', f.proof + ' · ' + (f.scope || 'checked target')));
        if (f.tests) info.append(tests(f));
        if (pub) info.append(div('', 'Review downstream callers before changing a public signature.'));
        if (f.patch) info.append(preview(f));
      }
      area.append(info);
      return area;
    }
    if (fixes.length) {
      const list = div('choices');
      let last = -1;
      fixes.forEach((f, i) => {
        if (last !== tier(f)) {
          last = tier(f);
          list.append(
            el(
              'h3',
              'group tier' + last,
              ['Local changes', 'Review behavior or API changes', 'Review only · unavailable to apply'][last],
            ),
          );
        }
        const b = button('option', span('name', span('rank', rank(f)), span('', f.title)), () => choose(i));
        const proof = span('proof', compilerProof(f));
        if (f.tests) proof.append(span(tier(f) === 2 ? 'reason' : '', ' · ' + testStatus(f)));
        b.append(span('expense', f.cost), proof);
        list.append(b);
      });
      const panel = div('preview');
      panel.id = 'preview';
      panel.setAttribute('aria-live', 'polite');
      area.append(list, panel);
    } else {
      const heading = c.kind === 'other' ? 'Other compiler error' : 'No verified repair';
      const fallback =
        c.kind === 'other'
          ? 'Fix this compiler error first, then run BorrowMap again. It can hide additional ownership errors.'
          : 'Inspect the compiler message and check the requested lifetime or ownership at the highlighted site.';
      area.append(div('empty', el('b', '', heading), div('', c.guidance || fallback)));
    }
    if (c.omitted_candidates) area.append(div('muted', c.omitted_candidates + ' alternatives skipped at the six-candidate limit.'));
    if (other.length) {
      const rows = other.map((f) =>
        disclosure(f.check + ' · ' + f.title, el('pre', 'reason', f.error || f.proof), f.patch && patch(f)),
      );
      area.append(disclosure('Other attempts (' + rows.length + ')', ...rows));
    }
    return area;
  }
  function show(i) {
    const c = items[i];
    if (!c) return;
    active = i;
    comparing = false;
    fixes = options(c);
    pick = position.get(i) || 0;
    if (items.length > 1) {
      $('#switcher select').selectedIndex = i;
      const [prev, next] = document.querySelectorAll('#switcher button');
      prev.disabled = i === 0;
      next.disabled = i === items.length - 1;
    }
    const heading = el(
      'h1',
      '',
      span(c.kind === 'audit' ? 'badge audit' : 'badge', label(c)),
      span('title', ...c.title.split('`').map((part, k) => (k % 2 ? code(part) : part))),
    );
    const title = div('headline', heading);
    const comparison = el('section', '');
    comparison.id = 'comparison';
    comparison.hidden = true;
    comparison.setAttribute('aria-label', 'Compare two candidate changes');
    if (fixes.length > 1 && fixes.every((f) => f.patch)) {
      const b = button('compare', 'Compare 2', toggle);
      b.id = 'compare';
      b.setAttribute('aria-controls', 'comparison');
      b.setAttribute('aria-pressed', 'false');
      title.append(b);
    }
    $('#case').replaceChildren(title, div('grid', source(c), changes(c)), comparison);
    if ($('#preview')) choose(pick);
    focusStep(steps.get(i) ?? c.pins.indexOf(primary(c)), false);
  }
  if (items.length) show(0);
  else
    $('#case').replaceChildren(
      el(
        'h1',
        '',
        report.ok ? (report.audit ? 'No audit findings' : 'No ownership errors found') : 'Compiler check incomplete',
      ),
      el(
        'p',
        'muted',
        report.tests?.summary ||
          (report.audit
            ? 'Examined ' + (report.examined || 0) + ' sites.'
            : 'No ownership errors were reported for the selected Cargo targets.'),
      ),
    );
  document.addEventListener('keydown', (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || e.target.closest('textarea,input')) return;
    if (e.key === '?') {
      e.preventDefault();
      return $('#help').open ? $('#help').close() : $('#help').showModal();
    }
    if ($('#help').open || e.shiftKey) return;
    if (comparing && e.key === 'Escape') return toggle();
    if (e.target.closest('select') && !(comparing && e.key === 'd')) return;
    if (e.key === 'j' || e.key === 'k') {
      show(active + (e.key === 'j' ? 1 : -1));
      $('.status').scrollIntoView({ block: 'start' });
    }
    if (/^[1-9]$/.test(e.key)) {
      const match = (f) => applicable(f) && f.number === Number(e.key);
      if (!fixes.some(match)) {
        const index = items.findIndex((c) => c.fixes.some(match));
        if (index < 0) return notice('No fix ' + e.key + ' in this report');
        show(index);
      }
      choose(fixes.findIndex(match));
      if (!comparing) $('.option[aria-pressed=true]').focus();
    }
    if (e.key === 'd') return toggle();
    if (e.key === 'c') {
      const f = fixes[pick];
      if (!f || !applicable(f)) return notice('No apply command for this choice');
      return copy(command(f), '').click();
    }
    if (comparing || e.target.closest('pre, .patch, .row code')) return;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      const n = (steps.get(active) ?? 0) + (e.key === 'ArrowRight' ? 1 : -1);
      const b = $('#step-' + n);
      if (!b) return;
      e.preventDefault();
      b.focus({ preventScroll: true });
      focusStep(n);
    }
    if ($('#preview') && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      choose(pick + (e.key === 'ArrowDown' ? 1 : -1));
      $('.option[aria-pressed=true]').focus();
    }
  });
})();
