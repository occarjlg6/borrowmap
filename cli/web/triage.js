// Navigation indexes immutable diagnostics, never the positions of filtered
// rows. Every entry point (chooser, summary, keys, jump) updates one selection.
function createTriage(items, audit, consumed, render, ui) {
  'use strict';
  const { $, el, span, button, code, label, where, primary, applicable } = ui;
  const noun = audit ? 'audit finding' : 'diagnostic';
  const all = items.map((c, i) => {
    const accepted = c.fixes.filter((f) => f.check === 'ok');
    const ready = accepted.some(applicable);
    const status = ready ? 'available' : accepted.length ? 'review' : 'manual';
    const target = where(primary(c));
    const text = [c.package, label(c), target, c.title, c.guidance, ...c.pins.map((p) => p.file),
      ...accepted.flatMap((f) => [
        f.title, f.review_id, f.advisory, ...(f.tests?.lost_features || []),
        ...(f.new_warnings || []).map((w) => w.code),
        ...(f.tests?.new_failure_details || []).map((t) => t.name),
      ])];
    return { i, pkg: c.package, error: label(c), target, status,
      failure: accepted.some((f) => f.tests?.new_failures),
      search: text.join(' ').toLowerCase() };
  });
  const switcher = $('#switcher');
  const select = el('select', '');
  select.setAttribute('aria-label', 'Select ' + noun);
  select.onchange = () => show(Number(select.value));
  const previous = button('', '← Previous', () => move(-1));
  const next = button('', 'Next →', () => move(1));
  const jump = button('', 'Go to fix', () => $('#go').showModal());
  jump.setAttribute('aria-keyshortcuts', 'g');
  const large = all.length > 3;
  const hasHighId = items.some((c) => c.fixes.some((f) => f.number > 9 || f.review_id));
  if (items.length > 1) {
    switcher.hidden = false;
    switcher.setAttribute('aria-label', audit ? 'Audit findings' : 'Compiler diagnostics');
    switcher.append(select, previous, next);
    if (large || hasHighId) switcher.append(jump);
  }
  let index = 0, visible = all;
  const names = { available: consumed ? 'Previously available' : 'Can apply',
    review: 'Review only', manual: 'No verified fix', failed: 'New test failures' };
  const filter = (title, values) => {
    const field = el('select', '', new Option(title, ''));
    field.setAttribute('aria-label', title);
    for (const [value, text] of values) {
      const o = el('option', '', text);
      o.value = value;
      field.append(o);
    }
    field.onchange = refresh;
    return field;
  };
  const values = (key) => [...new Set(all.map((r) => r[key]))].sort().map((s) => [s, s]);
  const pkg = filter('All packages', values('pkg'));
  const error = filter(audit ? 'All kinds' : 'All errors', values('error'));
  const state = filter('All statuses', Object.entries(names));
  const search = el('input', '');
  search.type = 'search';
  search.placeholder = 'Search files and findings';
  search.setAttribute('aria-label', search.placeholder);
  search.setAttribute('aria-keyshortcuts', '/');
  search.oninput = refresh;
  const count = span('count');
  count.setAttribute('role', 'status');
  const clear = button('', 'Clear filters', () => {
    reset();
    // Disabling a focused button drops focus onto the document body.
    // Send keyboard users straight back to their selected finding.
    select.focus({ preventScroll: true });
  });
  search.onkeydown = (event) => {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      search.value = '';
      refresh();
    } else if (event.key === 'Enter' && visible.length) {
      event.preventDefault();
    } else return;
    (visible.length ? select : clear).focus({ preventScroll: true });
  };
  const rows = el('div', 'index');
  const summary = el('details', 'results', el('summary', '', 'All matching findings'), rows);
  if (large) {
    const bar = $('#triage');
    bar.hidden = false;
    bar.append(el('div', 'filters', search, pkg, error, state, clear), el('div', 'results-bar', count, summary));
  }
  function options() {
    select.replaceChildren();
    visible.forEach((r, i) => {
      const o = el('option', '', (i + 1) + ' / ' + visible.length + '    ' + r.error + '   ' + r.target);
      o.value = String(r.i);
      select.append(o);
    });
    if (!large) return;
    count.textContent = visible.length + ' of ' + all.length + ' findings';
    summary.hidden = !visible.length;
    rows.replaceChildren();
    for (const row of visible) {
      const result = button('result', code(row.pkg), () => {
        summary.open = false;
        show(row.i);
        select.focus();
      });
      result.append(code(row.error), code(row.target), span(row.status, names[row.status]));
      result.dataset.index = String(row.i);
      rows.append(result);
    }
  }
  function reset(target = index) {
    search.value = pkg.value = error.value = state.value = '';
    refresh(null, target);
  }
  function refresh(event, target = index) {
    const query = search.value.trim().toLowerCase().split(/\s+/);
    visible = all.filter((row) =>
      (!pkg.value || row.pkg === pkg.value) && (!error.value || row.error === error.value) &&
      (!state.value || (state.value === 'failed' ? row.failure : state.value === row.status)) &&
      query.every((term) => row.search.includes(term)));
    clear.disabled = !(search.value || pkg.value || error.value || state.value);
    options();
    if (visible.length) {
      switcher.hidden = false;
      show(visible.find((r) => r.i === target)?.i ?? visible[0].i);
    } else {
      switcher.hidden = true;
      render(-1);
    }
  }
  function show(i) {
    const n = visible.findIndex((r) => r.i === i);
    if (n < 0) return reset(i);
    index = i;
    const wasStep = [previous, next].includes(document.activeElement);
    select.value = String(i);
    previous.disabled = n === 0;
    next.disabled = n === visible.length - 1;
    for (const row of rows.children) row.setAttribute('aria-current', String(row.dataset.index === String(i)));
    render(i);
    // Disabled controls lose focus in Chromium. A stable selector is
    // always available, even at the last matching item.
    if (wasStep) select.focus({ preventScroll: true });
  }
  function move(delta) {
    const row = visible[visible.findIndex((r) => r.i === index) + delta];
    if (row) show(row.i);
  }
  options();
  clear.disabled = true;
  return { show, move, large, search, select };
}
