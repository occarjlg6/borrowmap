// The snapshot cannot run Cargo, write files or load remote resources.
// All values derived from the workspace render as text.
(() => {
  'use strict';
  // Keep the original text for copy actions and source column arithmetic.
  const visible = (s) =>
    s.replace(/[\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/g, (c) => '\\u{' + c.codePointAt(0).toString(16) + '}');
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
  // Only static paths enter SVG. All report text goes through el().
  const glyphs = {
    copy: 'M8 8h12v13H8z M15 5V3H3v13h2',
    clock: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0 M12 7v5l3 2',
    keys: 'M2 5h20v14H2z M6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15h8',
    sun: 'M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0 M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1',
    moon: 'M21 13A9 9 0 1 1 11 3a8 8 0 0 0 10 10Z',
    compare: 'M9 4 5 8l4 4M5 8h14M15 12l4 4-4 4M5 16h14',
    back: 'M20 12H4m7-7-7 7 7 7',
    file: 'M5 2h9l5 5v15H5z M14 2v6h5 M9 13l-2 2 2 2m6-4 2 2-2 2',
    check: 'M4.5 12.5 10 18l10-12',
    alert: 'M12 3 2 20h20Z M12 9v4m0 3v.1',
    error: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0 M12 7v6m0 3v.1',
    branch: 'M6 6v12m0-3c7 0 12-1 12-7M9 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    patch: 'M4 3h16v18H4z M9 9h6m-3-3v6m-3 4h6',
    terminal: 'M4 6l6 6-6 6m9 0h7',
    folder: 'M2 6a2 2 0 0 1 2-2h6l2 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z',
  };
  function icon(name) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', glyphs[name]);
    svg.append(path);
    return svg;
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
  function copy(text, label, patch = false) {
    const b = button('copy', icon('copy'), async () => {
      // Only a diff may contain layout controls. Use the same rule for
      // keyboard shortcuts, the clipboard API and manual selection.
      const content = patch ? text.replace(/\r\n|[\n\t]/g, '') : text;
      if (/[\x00-\x1f\x7f-\x9f]/.test(content) || visible(content) !== content)
        return notice('Cannot copy hidden control characters.');
      try {
        await navigator.clipboard.writeText(text);
        notice(label.replace(/^Copy /, '') + ' copied');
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
    b.append(span('', label));
    b.setAttribute('aria-label', label);
    b.title = label;
    return b;
  }
  const report = JSON.parse($('#report').textContent);
  const items = [...report.cases, ...(report.other || [])];
  const project = visible(report.workspace?.split(/[\\/]/).filter(Boolean).pop() || 'Workspace');
  const label = (c) =>
    c.kind === 'audit'
      ? { public: 'Public API', private: 'Private signature', copy: 'Copy' }[c.category] || 'Audit'
      : c.code || (c.kind === 'send' ? 'Send' : c.kind);
  const applicable = (f) => Number.isSafeInteger(f.number) && f.number > 0 &&
    (f.permission === 'can-apply' || f.permission === 'read-first');
  const tier = (f) => (!applicable(f) ? 2 : f.permission === 'read-first' ? 1 : 0);
  const handle = (f) => applicable(f) ? String(f.number) : f.review_id || '';
  const rank = (f) => applicable(f) ? '#' + f.number : handle(f) || '–';
  const options = (c) =>
    c.fixes.filter((f) => f.check === 'ok').sort((a, b) => tier(a) - tier(b) || (a.number || 0) - (b.number || 0));
  const recorded = report.example === true;
  const consumed = !!report.application;
  const suffix = report.selection?.manifest_suffix || '';
  const command = (f) => {
    if (consumed || !handle(f)) return '';
    const action = recorded || !applicable(f) ? 'show' : 'apply';
    return 'cargo borrowmap ' + action + ' ' + handle(f) +
      (recorded ? '' : ' --report ' + report.report_id + suffix);
  };
  const projectDate = new Date(report.timestamp * 1000);
  const initial = new URLSearchParams(location.hash.slice(1));
  const sameReport = initial.get('id') === report.report_id;
  // Never put source, filenames, workspace names or search queries in a URL.
  // A new report may reuse the same fix numbers for different issues.
  function remember() {
    if (recorded || !report.report_id || active < 0 || !items.length) return;
    const hash = new URLSearchParams({ id: report.report_id, issue: active + 1, mode: document.documentElement.dataset.mode });
    if (fixes[pick]) hash.set('fix', handle(fixes[pick]));
    if (steps.has(active)) hash.set('source', steps.get(active) + 1);
    if (comparing && fixes[secondary]) hash.set('compare', handle(fixes[secondary]));
    try {
      history.replaceState(null, '', '#' + hash);
    } catch { /* Some local-file or embedded viewers disable History. */ }
  }
  document.title = project + ' · BorrowMap';
  $('#workspace').textContent = project;
  $('#workspace').title = visible(report.workspace);
  if (report.git) {
    $('#revision').textContent = report.git.head + (report.git.dirty ? ' *' : '');
    $('#revision').title = 'Git HEAD' + (report.git.dirty ? ' with changes to tracked files' : '');
  }
  $('#compiler').textContent = 'rustc ' + report.by.version;
  $('#workspace').before(icon('folder'));
  $('#age').before(icon('clock'));
  $('#keys').prepend(icon('keys'));
  $('#keys').append(el('kbd', '', '?'));
  const theme = (dark) => {
    document.documentElement.dataset.mode = dark ? 'dark' : 'light';
    const b = $('#theme');
    b.title = dark ? 'Light mode' : 'Dark mode';
    b.setAttribute('aria-label', b.title);
    b.replaceChildren(icon(dark ? 'sun' : 'moon'));
  };
  const mode = recorded ? report.tone : initial.get('mode');
  theme(mode ? mode === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches);
  $('#theme').onclick = () => {
    theme(document.documentElement.dataset.mode !== 'dark');
    remember();
  };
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
  if (recorded) {
    $('#age').textContent = 'Recorded example';
    $('#footer').append(code(report.by.command), span('', 'Example · Read only'));
  } else {
    age();
    setInterval(age, 30000);
    $('#footer').append(code(report.by.command), span('', projectDate.toLocaleString() + ' · Read only'));
  }
  if (consumed) {
    const status = $('#history');
    const { state, numbers, timestamp } = report.application;
    const changed = (numbers || []).map((n) => '#' + n).join(', ');
    const when = timestamp ? ' · ' + new Date(timestamp * 1000).toLocaleString() : '';
    const title = state === 'unavailable' ? 'Local state directory unavailable' : state === 'undone' ? 'Undid ' + changed : state === 'stale' ? 'Sources changed' :
      'Applied ' + changed + when;
    status.hidden = false;
    status.append(el('strong', '', title), span('', 'Read-only snapshot. Run BorrowMap again before applying.'));
    if (state === 'applied') {
      const undo = 'cargo borrowmap undo --report ' + report.report_id + suffix;
      status.append(copy(undo, 'Copy undo command'));
    } else if (state === 'forgotten') status.append(span('', 'Undo record discarded.'));
  }
  const selection = report.selection;
  if (report.subset) {
    const s = report.subset;
    $('#coverage').append(div('warning', 'Filtered snapshot · ' + s.matches + ' of ' + s.total + ' findings · ' + s.query +
      ' · All alternatives retained for each match.'));
  }
  if (selection) {
    const names = selection.selected || [];
    const scope = [names.length <= 4 ? names.join(', ') : names.length + ' packages',
      selection.features, selection.targets?.join(' ') || 'default targets'];
    if (selection.profile) scope.unshift('Profile ' + selection.profile);
    if (report.tests) scope.push('Tests · ' + report.tests.scope + (report.invocation?.unit_only ? ' · unit only' : ''));
    else if (report.matrix?.verify_tests) scope.push('Tests requested per build');
    else scope.push('No tests requested');
    const panel = div('coverage', div('', scope.filter(Boolean).join(' · ')), code(selection.effective));
    const run = $('#run');
    run.hidden = false;
    if (!recorded) panel.append(div('muted', 'Saved snapshot. Run BorrowMap again after editing.'));
    function expand(open) {
      panel.hidden = !open;
      run.setAttribute('aria-expanded', String(open));
    }
    run.onclick = () => expand(panel.hidden);
    if (names.length > 4) panel.append(div('', 'Selected packages · ' + names.join(', ')));
    for (const [field, title] of [['omitted', 'Outside the selection'], ['inactive_features', 'Inactive features']]) {
      if (selection[field]?.length) panel.append(div('omitted', title + ' · ' + selection[field].join(', ')));
    }
    for (const hint of selection.hints || []) panel.append(div('hint', code(hint), copy(hint, 'Copy check')));
    if (report.tests) {
      panel.append(div('', 'Baseline tests · ' + report.tests.summary));
      testDetails(panel, report.tests, true);
    }
    if (report.matrix) {
      for (const row of report.matrix.rows) {
        const build = div('coverage', div('', row.name + ' · ' + row.status + ' · ' + row.reason), code(row.command));
        if (row.problem) build.append(div('warning', row.problem));
        if (row.tests) testDetails(build, row.tests, true);
        panel.append(build);
      }
      panel.append(div('muted', report.matrix.omitted_count + ' proposals outside the plan · review only'));
    }
    const coverage = $('#coverage');
    coverage.append(panel);
    if (report.matrix?.partial)
      coverage.append(div('warning', 'Partial comparison. Open build details to inspect incomplete configurations.'));
    expand(!!(report.ok && !items.length && (selection.omitted?.length || selection.inactive_features?.length)));
    if (report.tests?.incomplete || (report.ok && report.tests?.unsuccessful)) {
      const reason = report.tests.incomplete
        ? 'Baseline tests incomplete. Check the errors above before comparing results.'
        : 'The compiler check passed. Some tests failed or could not run.';
      coverage.append(div('warning', reason));
      expand(true);
    }
  }
  if (report.audit_counts) {
    const n = report.audit_counts;
    const pieces = [n.sites + ' sites examined', n.findings + ' findings', n.unconfirmed + ' unconfirmed'];
    if (report.audit_diff) pieces.push('Tracked changes only · ' + report.audit_diff.untracked_rust + ' untracked files excluded');
    $('#coverage').append(div('muted', pieces.join(' · ')));
  }
  if (report.scratch_bytes >= 1e9)
    $('#footer').append(div('warning', 'Scratch cache · ' + (report.scratch_bytes / 1e9).toFixed(1) +
      ' GB. Remove target/borrowmap/scratch between runs to free space and keep undo.'));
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
  const nav = createTriage(items, report.audit, consumed, show,
    { $, el, span, button, code, label, where, primary, applicable });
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
      origin: /borrow/.test(p.label) ? 'Borrow starts' : /deref/.test(p.label) ? 'Deref' : 'Origin',
      move: /move occurs because/.test(p.label) ? 'Owned value' : 'Value moves',
      context: /parameter takes ownership/.test(p.label) ? 'Parameter' :
        /in this function/.test(p.label) ? 'Function' : 'Context',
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
    remember();
    for (const b of document.querySelectorAll('.step')) b.setAttribute('aria-current', b === step ? 'step' : 'false');
    const target = $('#pin-' + n).closest('.row');
    for (const b of document.querySelectorAll('.tag'))
      b.setAttribute('aria-pressed', String(b.closest('.row') === target));
    for (const row of document.querySelectorAll('.row')) row.classList.toggle('focused', target === row);
    const token = target.querySelector('[data-pin="' + n + '"]');
    for (const mark of document.querySelectorAll('.source mark'))
      mark.classList.toggle('selected', mark === token);
    if (scroll) {
      const behavior = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth';
      target.scrollIntoView({ behavior, block: 'nearest', inline: 'nearest' });
      if (token) token.scrollIntoView({ behavior, block: 'nearest', inline: 'center' });
    }
  }
  // Colour is decorative. Preserve the compiler's Unicode offsets and text even
  // for partial snippets, macros or tokens we don't recognise.
  function rust(node, src) {
    const tokens = /\/\/.*|"(?:[^"\\]|\\.)*"|\b(?:fn|pub|use|let|mut|if|else|match|for|in|while|impl|async|await|struct|enum|trait|move|return|mod|const|static|type|where|ref|true|false|as|loop|break|continue|self)\b|\b[A-Z]\w*|\b[a-z_]\w*!(?=[([{])|\b[a-z_]\w*(?=\()|\b\d+\b/g;
    let pos = 0;
    for (const match of src.matchAll(tokens)) {
      const t = match[0];
      const style = t.startsWith('//') ? 'comment' : t.startsWith('"') ? 'string'
        : t.endsWith('!') ? 'macro' : /^[A-Z0-9]/.test(t) ? 'type'
        : src[match.index + t.length] === '(' ? 'fn' : 'keyword';
      node.append(visible(src.slice(pos, match.index)), span('syn-' + style, t));
      pos = match.index + t.length;
    }
    node.append(visible(src.slice(pos)));
  }
  function rich(s) {
    return s.split('`').map((part, i) => i % 2 ? code(part) : part);
  }
  function cause(c) {
    return c.cause ? div('cause', c.cause) : null;
  }
  // Rust toolchain directories can occupy more space than the diagnostic.
  // Keep the full location in the tooltip and the original compiler output.
  function shortPath(file) {
    if (file.length <= 56) return file;
    const tail = file.split(/[\\/]/).slice(-3).join('/');
    return tail.length < file.length ? '…/' + tail : file;
  }
  function describePin(p, lens) {
    if (p.role === 'signature' && lens?.argument)
      return 'Return lifetime tied to `' + lens.argument + '`';
    const note = p.label?.match(/^move occurs because (`[^`]+` has type `[^`]+`), which does not implement the `Copy` trait$/);
    if (note) return note[1] + ' and cannot be copied implicitly';
    const token = Array.from(p.text || '').slice(p.col - 1, p.end_col - 1).join('');
    if (p.label === 'in this function' && /^[a-zA-Z_]\w*$/.test(token))
      return 'Function `' + token + '`';
    if (p.label === 'this parameter takes ownership of the value' && /^[a-zA-Z_]\w*$/.test(token))
      return 'Takes ownership through a `' + token + '` parameter';
    return p.label || stepName(p);
  }
  function source(c) {
    const area = el('section', 'evidence');
    const nav = div('steps');
    const files = new Map([[primary(c).file, []]]);
    const audit = c.kind === 'audit';
    area.append(div('bar', el('h2', '', audit ? 'Source' : 'Source trace'),
      span('muted', c.package)));
    c.pins.forEach((p, i) => {
      if (!files.has(p.file)) files.set(p.file, []);
      files.get(p.file).push({ ...p, index: i });
      const msg = describePin(p, c.lens);
      const b = button('step ' + (audit ? 'tail' : accent(p)), span('point'), () => focusStep(i));
      b.id = 'step-' + i;
      b.title = visible(where(p) + ' · ' + msg);
      b.setAttribute('aria-controls', 'pin-' + i);
      b.append(span('line-ref', p.file_only ? 'File' : 'L' + p.line), span('annotation', ...rich(msg.replace(/^[a-z]/, ch => ch.toUpperCase()))));
      if (p.file !== primary(c).file) b.append(span('file-ref', shortPath(p.file)));
      const prev = c.pins[i - 1];
      if (p.role === 'context' && prev?.role === 'context' && prev.file === p.file && prev.line === p.line) {
        const prior = nav.lastElementChild;
        if (!prior.classList.contains('related')) nav.append(div('related', prior, b));
        else prior.append(b);
      } else nav.append(b);
    });
    for (const [file, pins] of files) {
      const pin = pins.find((p) => p.macro_call) || pins.find((p) => p.primary) || pins[0];
      const lines = new Map();
      for (const p of pins) for (const row of p.context || []) lines.set(row.line, row.text);
      for (const p of pins) lines.set(p.line, p.text);
      const target = where(pin);
      const location = code(where({ ...pin, file: shortPath(file) }));
      location.title = visible(target);
      const head = div('strip', icon('file'), location);
      const box = div('source', head);
      const external = /^([\\/]rustc[\\/]|[A-Za-z]:[\\/]|\/)/.test(file);
      if (lines.size > new Set(pins.map((p) => p.line)).size) {
        // Keep small, single-file examples readable as a continuous function.
        const toggle = button('expand', '', () => expand(!box.classList.contains('expanded')));
        function expand(open) {
          box.classList.toggle('expanded', open);
          toggle.textContent = open ? 'Less context' : 'More context';
          toggle.setAttribute('aria-expanded', String(open));
        }
        expand(files.size === 1 && lines.size <= 12);
        toggle.setAttribute('aria-label', 'Toggle surrounding lines in ' + visible(file));
        head.append(toggle);
      }
      if (!external) head.append(copy(target, 'Copy location'));
      let last = 0, prev = 0;
      for (const [line, raw] of [...lines].sort(([a], [b]) => a - b)) {
        const marks = pins.filter((p) => p.line === line);
        if (marks.length && last && line > last + 1) box.append(div('gap', '⋯'));
        if (prev && line > prev + 1) box.append(div('gap context', '⋯'));
        prev = line;
        if (marks.length) last = line;
        const text = Array.from(raw || ''), src = code('');
        let cursor = 0;
        for (const p of marks.sort((a, b) => a.col - b.col)) {
          const begin = Math.max(cursor, p.col - 1);
          const end = Math.min(text.length, p.end_line > line ? text.length : p.end_col - 1);
          if (!(end > begin)) continue;
          const token = el('mark', audit ? 'tail' : accent(p), text.slice(begin, end).join(''));
          token.dataset.pin = p.index;
          rust(src, text.slice(cursor, begin).join(''));
          src.append(token);
          cursor = end;
        }
        rust(src, text.slice(cursor).join(''));
        if (!raw && external) src.append(el('em', 'muted', 'External source unavailable locally'));
        else if (!raw && pin.file_only) src.append(el('em', 'muted', 'File-level diagnostic'));
        const tone = marks.find((p) => p.macro_call || p.primary) || marks[0];
        const stamp = span('gutter', pin.file_only ? '·' : String(line));
        const row = div('row ' + (tone ? (audit ? 'tail' : accent(tone)) : 'context'), stamp, src);
        for (const p of marks) {
          const pinId = span('');
          pinId.id = 'pin-' + p.index;
          stamp.append(pinId);
        }
        if (tone) {
          const tag = button('tag', stepName(tone), () => focusStep(tone.index, false));
          tag.setAttribute('aria-label', 'Trace ' + visible(where(tone)));
          row.append(tag);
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
        div('signature', code(c.lens.callee + ' · ' + c.lens.type),
          ties.length ? div('', 'The return may borrow from ' + ties.join(' or ') + '.') : null));
    }
    if (c.borrow_hint && fixes[0]?.kind !== 'Signature') {
      const h = c.borrow_hint;
      area.append(div('signature', 'Consider letting ', code(h.function), ' borrow ', code(h.parameter),
        ' as ', code(h.type), ' at ', code(h.file + ':' + h.line), '.'));
    }
    if (nav.childElementCount) area.append(nav);
    if (c.rendered) area.append(disclosure('Original compiler diagnostic', el('pre', '', c.rendered)));
    return area;
  }
  // The original unified diff stays untouched for copying. Display both line
  // numbers so a moved or inserted statement is easy to locate in the editor.
  function patch(f) {
    const box = div('patch');
    const lines = (f.patch || '').replace(/\n$/, '').split('\n');
    const many = lines.filter((s, i) => s.startsWith('--- a/') && lines[i + 1]?.startsWith('+++ b/')).length > 1;
    let before, after;
    function append(line, change) {
      const cls = line[0] === '-' ? 'remove' : line[0] === '+' ? 'insert' : '';
      const row = code('');
      row.className = cls;
      const prefix = span('diff-numbers', span('', cls === 'insert' ? '' : String(before++)),
        span('', cls === 'remove' ? '' : String(after++)), span('', line[0]));
      prefix.setAttribute('aria-hidden', 'true');
      row.append(prefix);
      if (cls) row.append(span('sr-only', cls === 'insert' ? 'Added ' : 'Removed '));
      if (change) {
        const [start, end] = change;
        const chars = Array.from(line);
        row.append(visible(chars.slice(1, start).join('')),
          el('strong', '', chars.slice(start, chars.length - end).join('')),
          visible(chars.slice(chars.length - end).join('')));
      } else row.append(visible(line.slice(1)));
      box.append(row);
    }
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (line.startsWith('--- a/') && lines[i + 1]?.startsWith('+++ b/') && lines[i + 2]?.startsWith('@@ ')) {
        if (many) box.append(div('filename', code(line.slice(6))));
        before = undefined;
        i++;
        continue;
      }
      const hunk = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
      if (hunk) {
        if (before !== undefined) box.append(div('hunk', '⋯'));
        before = Number(hunk[1]);
        after = Number(hunk[2]);
      } else if (before === undefined || !/^[+ -]/.test(line)) {
        box.append(el('code', 'raw', line));
      } else if (line.startsWith('-') && !lines[i - 1]?.startsWith('-') &&
          lines[i + 1]?.startsWith('+') && !lines[i + 2]?.startsWith('+')) {
        const next = lines[++i], a = Array.from(line), b = Array.from(next);
        let start = 1, end = 0;
        const common = Math.min(a.length, b.length);
        while (start < common && a[start] === b[start]) start++;
        while (start + end < common && a.at(-end - 1) === b.at(-end - 1)) end++;
        append(line, [start, end]);
        append(next, [start, end]);
      } else append(line);
    }
    return box;
  }
  function testDetails(box, t, baseline = false) {
    const kind = (k) => k === 'doc' ? 'doctest' : k;
    const failure = (v) => [kind(v.kind), v.package, v.kind === 'doc' ? '' : v.file, v.name].filter(Boolean).join(' · ');
    const fresh = t.new_failure_details || [];
    const old = baseline ? t.failure_details : t.existing_failure_details;
    const problem = [...new Set(t.errors || [])];
    for (const result of fresh.slice(0, 3)) box.append(div('failed', el('b', '', result.baseline_passed === false ? 'Failed after edit · no baseline' : 'New failure'), code(failure(result))));
    if (fresh.length > 3)
      box.append(disclosure((fresh.length - 3) + ' more failures with this edit',
        el('pre', 'reason', fresh.slice(3).map(failure).join('\n'))));
    if (problem.length) box.append(el('pre', 'reason', problem.join('\n')));
    if (old?.length) box.append(disclosure('Already failing (' + old.length + ')', el('pre', '', old.map(failure).join('\n'))));
    if (!fresh.length && !old?.length && t.after_failures?.length)
      box.append(disclosure('Failures after this edit', el('pre', 'reason', t.after_failures.join('\n'))));
    const counts = Object.entries(t.by_kind || {}).flatMap(([key, counts]) => {
      const n = counts.passed + counts.failed;
      return n ? [kind(key) + ' ' + n] : [];
    });
    if (t.ignored) counts.push('ignored ' + t.ignored);
    if (counts.length) box.append(div('kinds', counts.join(' · ')));
    if (t.exercised?.length && (t.exercised.length > 1 || t.untested_dependents?.length))
      box.append(div('kinds', 'Tested packages · ' + t.exercised.join(', ')));
    if (t.edited_tested_after_only?.length)
      box.append(div('warning', 'Tested only after the edit · ' + t.edited_tested_after_only.join(', ')));
    if (t.untested_dependents?.length)
      box.append(div('warning', 'Without test coverage here · ' + t.untested_dependents.join(', ')));
    if (t.custom?.length)
      box.append(div('warning', 'Custom harnesses · counts unavailable · ' + t.custom.join(', ')));
    for (const note of t.notes || []) box.append(div('warning', note));
    if (t.targets?.length) {
      const lines = t.targets.map((v) =>
        [kind(v.kind), v.package, v.file, v.custom_unparsed ? 'counts unavailable' :
          v.passed + ' passed · ' + v.failed + ' failed · ' + v.ignored + ' ignored'].join(' · '));
      box.append(disclosure('Test targets (' + lines.length + ')', el('pre', '', lines.join('\n'))));
    }
  }
  function tests(f) {
    const t = f.tests;
    const summary = div('test-result', span('', 'Tests'), t.before + ' → ' + t.after);
    testDetails(summary, t);
    return summary;
  }
  function testStatus(f) {
    return f.tests_label || 'Test evidence unavailable';
  }
  function testTone(t) {
    if (!t) return 'muted';
    if (t.new_failures || t.incomplete || t.timed_out || t.lost_features?.length ||
        t.outside_selection?.length) return 'reason';
    if (!t.passed || t.custom?.length || t.after_failures?.length || t.after_skipped?.length ||
        t.empty_edited?.length || t.edited_tested_after_only?.length || t.untested_dependents?.length)
      return 'warning';
    return '';
  }
  function compilerProof(f) {
    return f.compiler_proof || (f.tests
      ? f.proof.replace(/ · (?:tests ok|no tests ran|tests incomplete|existing failures|\d+ new test failures?)$/, '')
      : f.proof);
  }
  function preview(f) {
    const files = [...new Set(f.edits.map((e) => e.file))].join(', ') || (f.patch || '').split('\n')
      .filter((line) => line.startsWith('--- a/')).map((line) => line.slice(6)).join(', ');
    const title = span('diff-title', (applicable(f) ? 'Patch ' : 'Review only · ') + rank(f));
    const strip = div('strip', icon('patch'), title, code(files), copy(f.patch, 'Copy patch', true));
    const diff = patch(f);
    if (diff.querySelector('.diff-numbers')) {
      const after = button('after', 'After edit', () => {
        const on = diff.classList.toggle('after-edit');
        after.setAttribute('aria-pressed', String(on));
        after.textContent = on ? 'Show diff' : 'After edit';
      });
      after.setAttribute('aria-pressed', 'false');
      after.title = 'Toggle the edited lines in these excerpts';
      strip.insertBefore(after, strip.lastChild);
    }
    const panel = div('selection', strip, diff);
    const details = div('scope', span('', 'Checked · ' + (f.scope || 'selected target')),
      span(testTone(f.tests), testStatus(f)));
    panel.append(details);
    if (f.summary_warning && !f.advisory)
      panel.insertBefore(div('reorder', icon('alert'), span('', f.summary_warning)), strip);
    if (f.configuration) {
      const row = report.matrix?.rows.find((r) => r.name === f.configuration);
      if (row) panel.append(div('muted', 'Build ' + row.name, code(row.check)));
    }
    if (f.advisory) panel.append(div('risk', f.advisory));
    if (f.components?.length)
      panel.append(div('risk', 'Combined changes · ' + f.components.map((v) => v.title).join(' + ')));
    if (f.configuration_checks?.length)
      panel.append(disclosure('Default-feature checks (' + f.configuration_checks.length + ')',
        ...f.configuration_checks.map((v) => div('hint', code(v.command), span('', v.result)))));
    if (f.newly_visible?.length)
      for (const issue of f.newly_visible)
        panel.append(div('risk', 'Downstream · ', code(issue.code + ' · ' + where(issue.location)), ' · ', issue.title));
    if (f.batch > 1)
      panel.append(div('note', 'Checked in a batch of ' + f.batch +
        '. The count includes other baseline errors. Apply rechecks the selection.'));
    for (const risk of f.risks || []) {
      if (panel.querySelector('.reorder') && risk ===
          'Statements run in a different order. Output, mutations and observed values can change.') continue;
      panel.append(div('risk', risk));
    }
    if (f.new_warnings?.length)
      panel.append(disclosure('Newly reported warnings (' + f.new_warnings.length + ')',
        ...f.new_warnings.map((w) => div('hint', code(w.file + ':' + w.line), span('', '[' + w.code + '] ' + w.message)))));
    if (f.tests) {
      const t = f.tests;
      const evidence = tests(f);
      if (t.incomplete || t.new_failures || t.after_failures?.length || t.errors?.length) {
        panel.append(evidence);
      } else {
        const counts = t.by_kind && Object.entries(t.by_kind).filter(([, n]) => n.passed)
          .map(([k, n]) => n.passed + ' ' + (k === 'doc' ? 'doctest' : k)).join(', ');
        const detail = disclosure(counts ? 'Test details · ' + counts : 'Test details', evidence);
        detail.className = 'test-details';
        panel.append(detail);
      }
    }
    if (items[active].kind === 'audit' && items[active].category === 'copy')
      panel.append(div('risk', 'A removed copy can change observable behavior. Review before applying.'));
    const cmd = command(f);
    if (cmd) {
      const style = recorded || !applicable(f) ? 'inspect' : 'apply';
      panel.append(div(style, icon('terminal'), code(cmd),
        copy(cmd, style === 'apply' ? 'Copy apply command' : 'Copy preview')));
    }
    return panel;
  }
  function choose(i) {
    if (!fixes[i]) return;
    if (comparing && secondary === i) secondary = pick;
    position.set(active, i);
    pick = i;
    remember();
    document.querySelectorAll('.option').forEach((el, j) => el.setAttribute('aria-pressed', String(i === j)));
    if (comparing) return compare();
    $('#preview').replaceChildren(preview(fixes[pick]));
  }
  function decision(f) {
    const level = tier(f);
    const status = consumed ? 'Read only' : recorded ? 'Example' : 'Can apply';
    return span('group tier' + level, icon(['check', 'alert', 'error'][level]),
      [status, 'Read first', 'Review only'][level]);
  }
  let showMatches = false;
  function compare() {
    remember();
    const panel = $('#comparison');
    const controls = div('selectors');
    const sides = [pick, secondary];
    for (const [j, index] of sides.entries()) {
      const select = el('select', '');
      select.setAttribute('aria-label', j === 0 ? 'First fix' : 'Second fix');
      fixes.forEach((f, i) => {
        const option = el('option', '', rank(f) + ' · ' + f.title);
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
    // Never hide the compiler or test verdict, even if both choices failed.
    const matches = [...matrix.querySelectorAll('tr.same')].filter(tr => tr.rowIndex < matrix.rows.length - 2);
    if (matches.length && matrix.querySelector('.different')) {
      const reveal = button('matches', '', () => {
        showMatches = !showMatches;
        update();
      });
      function update() {
        for (const tr of matches) tr.hidden = !showMatches;
        reveal.textContent = (showMatches ? 'Hide' : 'Show') + ' matching rows (' + matches.length + ')';
        reveal.setAttribute('aria-expanded', String(showMatches));
      }
      update();
      const cell = el('td', '', reveal);
      cell.colSpan = 3;
      matrix.append(el('tr', 'matches-row', cell));
    }
    const cards = pair.map(f => div('side', div('bar', el('h3', '', rank(f) + '  ' + f.title), decision(f)), preview(f)));
    panel.replaceChildren(controls, matrix, div('pair', ...cards));
  }
  function toggle() {
    if (!$('#compare')) return;
    comparing = !comparing;
    $('.grid').hidden = comparing;
    $('.jump-fixes').hidden = comparing;
    $('#comparison').hidden = !comparing;
    if (comparing) {
      secondary = pick === 0 ? 1 : 0;
      compare();
    } else {
      $('#comparison').replaceChildren();
      choose(pick);
    }
    $('#compare').replaceChildren(icon(comparing ? 'back' : 'compare'),
      comparing ? 'Back to fixes' : 'Compare fixes', el('kbd', '', comparing ? 'Esc' : 'D'));
    $('#compare').setAttribute('aria-pressed', String(comparing));
    $('#compare').focus({ preventScroll: true });
    $('#compare').scrollIntoView({ block: 'nearest' });
  }
  function jumpToSection(selector) {
    const heading = $(selector + ' h2');
    heading.tabIndex = -1;
    heading.focus({preventScroll: true});
    heading.scrollIntoView({block: 'start'});
  }
  function changes(c) {
    const area = el('section', 'changes');
    const other = c.fixes.filter((f) => f.check !== 'ok');
    const audit = c.kind === 'audit';
    area.append(
      div(
        'bar',
        el('h2', '', audit ? 'Audit result' : fixes.length ? 'Checked fixes' : 'Next step'),
        button('jump-source', '↑ Source', () => jumpToSection('.evidence')),
        span('muted', consumed ? 'Read only' : fixes.length ? fixes.filter(applicable).length + ' applicable' : ''),
      ),
    );
    if (c.impact_reason) area.append(div('muted', c.impact_reason));
    if (report.matrix && c.matrix_evidence) {
      const builds = el('details', 'coverage');
      builds.append(el('summary', '', 'Evidence by build'));
      for (const row of report.matrix.rows) {
        const evidence = c.matrix_evidence.find(entry => entry.configuration === row.name);
        const status = evidence
          ? [evidence.result, evidence.review_id, evidence.tests || evidence.reason].filter(Boolean).join(' · ')
          : row.status === 'complete' ? 'No probe recorded' : row.status;
        const item = div('', row.name + ' · ' + status);
        if (row.problem) item.append(div('warning', row.problem));
        if (row.command) item.append(div('hint', code(row.command), copy(row.command, 'Copy audit')));
        builds.append(item);
      }
      area.append(builds);
    }
    if (audit && !report.matrix && c.category !== 'copy') {
      const f = fixes[0],
        pub = c.category === 'public';
      const info = div('empty', el('b', '', pub ? 'Public API decision' : 'Review the private signature'));
      if (f) {
        info.append(div('', f.cost), div('proof', f.proof + ' · ' + (f.scope || 'checked target')));
        if (!f.patch && f.tests) info.append(tests(f));
        if (pub) info.append(div('', 'Review downstream callers before changing a public signature.'));
        if (f.patch) info.append(preview(f));
      }
      area.append(info);
      return area;
    }
    if (fixes.length) {
      if (!fixes.some(applicable) && c.guidance) {
        area.append(div('risk guidance', c.guidance));
      }
      if (report.subset && fixes.every((f) => f.filter_match === false))
        area.append(div('warning', 'The filter matches an unchecked attempt. Other choices are included for context.'));
      const list = div('choices');

      fixes.forEach((f, i) => {
        const tag = decision(f);
        const b = button('option', span('rank', rank(f)), () => choose(i));
        const proof = span('proof', compilerProof(f) === 'rustc ok' ? 'Compiles' : compilerProof(f));
        if (f.filter_match === true) proof.append(span('', ' · Matches filter'));
        if (f.tests) proof.append(span(testTone(f.tests), ' · ' + testStatus(f)));
        if (f.advisory && f.new_warnings?.length) proof.append(span('warning', ' · Compiler warning'));
        b.append(span('name', ...rich(f.title)), tag, span('expense', f.cost, ' · ', proof));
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
    if (c.omitted_candidates) area.append(div('muted', c.omitted_candidates + ' alternatives skipped at the trial limit.'));
    if (other.length) {
      const rows = other.map((f) =>
        disclosure((f.filter_match ? 'Matches filter · ' : '') + f.check + ' · ' + f.title, el('pre', 'reason', f.error || f.proof), f.patch && patch(f)),
      );
      area.append(disclosure('Other attempts (' + rows.length + ')', ...rows));
    }
    return area;
  }
  function show(i) {
    const c = items[i];
    active = i;
    if (!c) {
      fixes = [];
      comparing = false;
      $('#case').replaceChildren(el('p', 'empty', 'No findings match. Clear filters or change your search.'));
      return;
    }
    comparing = false;
    fixes = options(c);
    pick = position.get(i) ?? Math.max(0, fixes.findIndex((f) => f.filter_match === true));
    const heading = el(
      'h1',
      '',
      span(c.kind === 'audit' ? 'badge audit' : 'badge', label(c)),
      span('title' + (/^[a-z]/.test(c.title) ? ' sentence' : ''), ...rich(c.title)),
    );
    const title = div('headline', div('diagnosis', heading, cause(c)));
    heading.querySelector('.badge').prepend(icon(c.kind === 'audit' ? 'branch' : 'error'));
    title.append(button('jump-fixes', fixes.length ? 'See fixes ↓' : 'Next step ↓', () => jumpToSection('.changes')));
    const comparison = el('section', '');
    comparison.id = 'comparison';
    comparison.hidden = true;
    comparison.setAttribute('aria-label', 'Compare two candidate changes');
    if (fixes.length > 1 && fixes.every((f) => f.patch)) {
      const b = button('compare', icon('compare'), toggle);
      b.append('Compare fixes', el('kbd', '', 'D'));
      b.id = 'compare';
      b.setAttribute('aria-controls', 'comparison');
      b.setAttribute('aria-pressed', 'false');
      title.append(b);
    }
    $('#case').replaceChildren(title, div('grid', source(c), changes(c)), comparison);
    if ($('#preview')) choose(pick);
    focusStep(steps.get(i) ?? c.pins.indexOf(primary(c)), false);
  }
  if (items.length) {
    const issue = sameReport ? Number(initial.get('issue')) - 1 : 0;
    const index = Number.isSafeInteger(issue) && items[issue] ? issue : 0;
    const available = options(items[index]);
    if (sameReport) {
      const i = available.findIndex((f) => handle(f) === initial.get('fix'));
      if (i >= 0) position.set(index, i);
      const n = Number(initial.get('source')) - 1;
      if (Number.isSafeInteger(n) && items[index].pins[n]) steps.set(index, n);
    } else if (recorded && available[report.initial]) position.set(index, report.initial);
    nav.show(index);
    if (sameReport && initial.get('compare')) {
      const j = available.findIndex((f) => handle(f) === initial.get('compare'));
      if (j >= 0 && j !== pick && $('#compare')) {
        toggle();
        secondary = j;
        compare();
      }
    }
  } else
    $('#case').replaceChildren(
      el(
        'h1',
        '',
        report.subset ? 'No matching findings' : report.ok ? (report.audit ? 'No audit findings' : 'No ownership errors found') : 'Compiler check incomplete',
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
  function jumpTo(raw) {
    const id = raw.trim().toLowerCase().replace(/^#/, '');
    if (!/^r?[1-9]\d*$/.test(id)) return false;
    const matches = (f) => handle(f) === id;
    if (!fixes.some(matches)) {
      const index = items.findIndex((c) => c.fixes.some(matches));
      if (index < 0) return false;
      nav.show(index);
    }
    if ($('#go').open) $('#go').close();
    choose(fixes.findIndex(matches));
    if (!comparing) ($('.option[aria-pressed=true]') || $('#switcher select'))?.focus();
    return true;
  }
  const go = $('#go');
  $('#jump').autofocus = true;
  $('#cancel').onclick = () => go.close();
  go.onclose = () => {
    $('#jump').value = '';
    $('#missing').textContent = '';
  };
  $('#find').onclick = () => {
    if (!jumpTo($('#jump').value)) {
      $('#missing').textContent = 'No such ID. Enter a printed fix number or a review ID such as r1.';
      $('#jump').select();
    }
  };
  $('#jump').onkeydown = (e) => { if (e.key === 'Enter') $('#find').click(); };
  document.addEventListener('keydown', (e) => {
    if (e.altKey || e.ctrlKey || e.metaKey || go.open || e.target.closest('textarea,input')) return;
    if (e.key === '?') {
      e.preventDefault();
      return $('#help').open ? $('#help').close() : $('#help').showModal();
    }
    if ($('#help').open || e.shiftKey) return;
    if (comparing && e.key === 'Escape') {
      e.preventDefault();
      return toggle();
    }
    if (e.key === '/' && nav.large) {
      e.preventDefault();
      return nav.search.focus();
    }
    if (e.key === 'g' && items.length) {
      e.preventDefault();
      go.showModal();
      return $('#jump').focus();
    }
    if (e.target.closest('select') && e.target !== nav.select && !(comparing && e.key === 'd')) return;
    if (e.key === 'j' || e.key === 'k') {
      if (active < 0 || !nav.select.isConnected) return;
      e.preventDefault();
      nav.move(e.key === 'j' ? 1 : -1);
      nav.select.focus({ preventScroll: true });
      $('.status').scrollIntoView({ block: 'start' });
      return;
    }
    if (/^[1-9]$/.test(e.key)) {
      e.preventDefault();
      if (!jumpTo(e.key)) notice('No #' + e.key + ' here. Press g to enter a fix or review ID.');
      return;
    }
    if (e.key === 'd') return toggle();
    if (e.key === 'c') {
      if (consumed) return notice('Read-only snapshot. Run BorrowMap again.');
      if (comparing) return notice('Use the copy button beside the fix you want.');
      const f = fixes[pick];
      if (!f || !command(f)) return notice('No command for this choice');
      return copy(command(f), 'Copy command').click();
    }
    if (e.target.closest('select')) return;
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
