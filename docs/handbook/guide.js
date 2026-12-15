(() => {
  'use strict';
  const $ = (q) => document.querySelector(q);
  const all = (q) => Array.from(document.querySelectorAll(q));
  const { viewer, reports, downloads } = JSON.parse($('#data').textContent);
  const mobile = matchMedia('(max-width: 880px)');
  const root = document.documentElement;
  root.dataset.tone = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  $('#scheme').onclick = () => {
    root.dataset.tone = root.dataset.tone === 'dark' ? 'light' : 'dark';
  };
  const reasons = [
    $('#reason').textContent,
    'Cloning preserves the order. The extra copy is unnecessary here because the helper only reads the string.',
    'Reordering avoids a copy, but now “done” appears before “logging”. This breaks the required output.',
  ];
  const picks = all('.pick button');
  picks.forEach((button, index) => {
    button.onclick = () => {
      picks.forEach((b, i) => {
        b.setAttribute('aria-pressed', String(i === index));
        $('#choice-' + i).hidden = i !== index;
      });
      $('#reason').textContent = reasons[index];
    };
  });

  // Search rendered chapter text and diagnostics, including examples without
  // an error code. Keep browser Find and fragment links usable throughout.
  const input = $('#search'), matches = $('#matches'), contents = $('#contents');
  const sections = all('article h2, article h3').map((heading) => {
    let text = '', project = '';
    for (let el = heading.nextElementSibling; el && !/^H[23]$/.test(el.tagName); el = el.nextElementSibling) {
      text += ' ' + el.textContent;
      const button = el.querySelector('[data-report]');
      if (button) project = button.dataset.report;
    }
    const findings = project ? reports[project].cases : [];
    const codes = [...new Set(findings.map(c => c.code || c.kind))].join(' ');
    const diagnostics = findings.map(c => c.title).join(' ');
    return { title: heading.textContent, id: heading.id, project, codes, diagnostics, text: text.replace(/\s+/g, ' ').trim() };
  });
  const clean = s => s.toLowerCase().replace(/\s+/g, ' ').trim();
  function filter() {
    const query = clean(input.value);
    matches.replaceChildren();
    contents.hidden = !!query;
    matches.hidden = !query;
    if (!query) return;
    const words = query.split(' ');
    const rows = sections.filter(s => {
      const corpus = clean([s.title, s.project, s.codes, s.diagnostics, s.text].join(' '));
      return words.every(w => corpus.includes(w));
    });
    const rank = s => clean(s.codes + ' ' + s.project).includes(query) ? 2 : clean(s.title).includes(query) ? 1 : 0;
    rows.sort((a, b) => rank(b) - rank(a));
    const label = document.createElement('div');
    label.className = 'group';
    label.setAttribute('role', 'status');
    label.textContent = rows.length ? rows.length + (rows.length === 1 ? ' topic' : ' topics') : 'No matches';
    matches.append(label);
    for (const s of rows) {
      const a = document.createElement('a'), small = document.createElement('small');
      a.href = '#' + s.id;
      const at = clean(s.text).indexOf(query);
      const start = at > 32 ? s.text.lastIndexOf(' ', at - 20) + 1 : 0;
      const hint = (start ? '…' : '') + s.text.slice(start, start + 75) + (s.text.length > start + 75 ? '…' : '');
      small.textContent = s.project ? s.project + ' · ' + s.codes : hint;
      a.append(s.title, small);
      matches.append(a);
    }
    matches.scrollTop = 0;
  }
  input.addEventListener('input', filter);
  function openMenu(open) {
    const expanded = mobile.matches && open;
    $('#side').classList.toggle('open', expanded);
    $('#shade').hidden = !expanded;
    $('#menu').setAttribute('aria-expanded', String(expanded));
    $('main').inert = expanded;
  }
  const expanded = () => $('#side').classList.contains('open');
  $('#menu').onclick = () => openMenu(!expanded());
  $('#shade').onclick = () => openMenu(false);
  mobile.addEventListener('change', () => openMenu(false));
  const chapters = all('#contents a').map(a => ({ a, el: document.getElementById(a.hash.slice(1)) }));
  function locate() {
    const atEnd = innerHeight + scrollY >= root.scrollHeight - 3;
    const y = $('header').getBoundingClientRect().bottom + 55;
    const current = atEnd ? chapters[chapters.length - 1] : chapters.filter(s => s.el.getBoundingClientRect().top <= y).pop() || chapters[0];
    if (current.a.hasAttribute('aria-current')) return;
    contents.querySelector('[aria-current]')?.removeAttribute('aria-current');
    current.a.setAttribute('aria-current', 'location');
    const box = contents.getBoundingClientRect(), row = current.a.getBoundingClientRect();
    if (row.top < box.top || row.bottom > box.bottom) contents.scrollTop += row.top - box.top - box.height / 3;
  }
  window.addEventListener('scroll', locate, { passive: true });
  window.addEventListener('resize', locate);
  locate();
  for (const link of all('a[href^="#"]')) {
    if (link.closest('#matches')) continue;
    link.addEventListener('click', () => {
      openMenu(false);
      const target = document.getElementById(link.hash.slice(1));
      target.tabIndex = -1;
      target.focus({ preventScroll: true });
    });
  }
  matches.addEventListener('click', e => {
    const a = e.target.closest('a');
    if (!a) return;
    e.preventDefault();
    openMenu(false);
    const target = document.getElementById(a.hash.slice(1));
    location.hash = a.hash;
    target.tabIndex = -1;
    target.focus({ preventScroll: true });
    target.scrollIntoView();
    if (mobile.matches) { input.value = ''; filter(); }
  });
  window.addEventListener('keydown', e => {
    if (e.altKey || e.ctrlKey || e.metaKey || $('#report').open) return;
    if (e.key === '/' && e.target !== input) {
      e.preventDefault();
      openMenu(true);
      input.focus();
      input.select();
    } else if (e.key === 'Enter' && e.target === input && !matches.hidden) {
      matches.querySelector('a')?.click();
    } else if (e.key === 'Escape') {
      if (input.value) {
        e.preventDefault();
        input.value = '';
        filter();
        input.focus();
      } else if (expanded()) {
        openMenu(false);
        $('#menu').focus();
      } else input.blur();
    }
  });

  let timer;
  function notice(msg) {
    clearTimeout(timer);
    $('#notice').textContent = msg;
    timer = setTimeout(() => { $('#notice').textContent = ''; }, 3000);
  }
  for (const button of all('.copy')) {
    button.onclick = async () => {
      const code = button.closest('.listing').querySelector('pre');
      try {
        await navigator.clipboard.writeText(code.textContent);
        notice('Copied');
      } catch {
        const range = document.createRange();
        range.selectNodeContents(code);
        const selection = getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        notice('Selected. Press Ctrl+C or ⌘C to copy.');
      }
    };
  }
  for (const button of all('[data-zip]')) {
    button.onclick = () => {
      const name = button.dataset.zip;
      const bytes = Uint8Array.from(atob(downloads[name]), ch => ch.charCodeAt(0));
      const link = document.createElement('a');
      link.download = name + '.zip';
      link.href = URL.createObjectURL(new Blob([bytes], { type: 'application/zip' }));
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    };
  }

  const modal = $('#report'), frame = $('iframe');
  $('#close').onclick = () => modal.close();
  modal.addEventListener('close', () => { frame.removeAttribute('srcdoc'); });
  for (const button of all('[data-report]')) {
    button.onclick = () => {
      const name = button.dataset.report;
      $('#example').textContent = name;
      frame.title = 'Recorded BorrowMap report for ' + name;
      const initial = button.closest('.lab') ? picks.indexOf($('.pick [aria-pressed=true]')) : 0;
      const snapshot = { ...reports[name], initial, tone: root.dataset.tone };
      const data = JSON.stringify(snapshot).replace(/</g, '\\u003c');
      frame.srcdoc = viewer.replace('<!--REPORT-->', () => data);
      modal.showModal();
    };
  }
})();
