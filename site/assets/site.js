/* BorrowMap website controls.
 *
 * Every display replays text recorded with cargo-borrowmap 0.5.0 and
 * rustc 1.100.1. The page works without this script: each module then
 * shows its recorded end state. The script makes no network requests and
 * stores nothing. It never assigns HTML strings; displays are built from
 * text nodes.
 */
'use strict';

(() => {
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const reduced = () => motion.matches;
  const COLS = 38;
  const SPIN = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

  /* ---------- Pixel displays ----------
   * A row is a list of segments. A segment is a string, or [text, class]. */
  function paint(lcd, rows) {
    const lines = rows.map((row) => {
      const ln = document.createElement('div');
      ln.className = 'ln';
      if (!row.length) ln.textContent = ' ';
      for (const seg of row) {
        if (typeof seg === 'string') {
          ln.append(seg);
          continue;
        }
        const span = document.createElement('span');
        span.className = seg[1];
        span.textContent = seg[0];
        ln.append(span);
      }
      return ln;
    });
    lcd.replaceChildren(...lines);
  }

  // Greedy word wrap at a column width.
  function wrap(text, width) {
    const out = [];
    let line = '';
    for (const word of text.split(' ')) {
      if (!line) line = word;
      else if (line.length + 1 + word.length <= width) line += ' ' + word;
      else {
        out.push(line);
        line = word;
      }
    }
    if (line) out.push(line);
    return out;
  }

  const plain = (s) => s.replace(/`/g, '');

  /* ---------- Radio groups ----------
   * Buttons with role="radio" in a role="radiogroup". Arrow keys move the
   * selection; in a grid, Up and Down move by one row. */
  function radioGroup(group, onSelect, columns) {
    const radios = Array.from(group.querySelectorAll('[role="radio"]'));
    const checked = () => radios.find((r) => r.getAttribute('aria-checked') === 'true');
    const rove = (target) => {
      radios.forEach((r) => {
        r.tabIndex = r === target ? 0 : -1;
      });
    };
    const select = (radio, focus) => {
      radios.forEach((r) => r.setAttribute('aria-checked', String(r === radio)));
      rove(radio);
      if (focus) radio.focus();
      onSelect(radio);
    };
    const clear = () => {
      radios.forEach((r) => r.setAttribute('aria-checked', 'false'));
      rove(radios[0]);
    };
    radios.forEach((r) => {
      r.disabled = false;
    });
    rove(checked() || radios[0]);
    group.addEventListener('click', (event) => {
      const radio = event.target.closest('[role="radio"]');
      if (radio && group.contains(radio)) select(radio, false);
    });
    group.addEventListener('keydown', (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey) return;
      const i = radios.indexOf(document.activeElement);
      if (i < 0) return;
      const n = radios.length;
      const cols = columns ? columns() : 1;
      let j;
      if (cols > 1) {
        if (event.key === 'ArrowRight') j = (i + 1) % n;
        else if (event.key === 'ArrowLeft') j = (i - 1 + n) % n;
        else if (event.key === 'ArrowDown') j = i + cols < n ? i + cols : i;
        else if (event.key === 'ArrowUp') j = i - cols >= 0 ? i - cols : i;
      } else if (event.key === 'ArrowDown' || event.key === 'ArrowRight') j = (i + 1) % n;
      else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') j = (i - 1 + n) % n;
      if (event.key === 'Home') j = 0;
      if (event.key === 'End') j = n - 1;
      if (j === undefined) return;
      event.preventDefault();
      if (j !== i) select(radios[j], true);
    });
    return { clear };
  }

  // Runs fn once, the first time el is at least half visible.
  function onFirstView(el, fn) {
    if (!('IntersectionObserver' in window)) return;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        io.disconnect();
        fn();
      }
    }, { threshold: 0.5 });
    io.observe(el);
  }

  // Keys that stay focusable while they do nothing.
  function setOff(key, off) {
    if (off) key.setAttribute('aria-disabled', 'true');
    else key.removeAttribute('aria-disabled');
  }
  const isOff = (key) => key.getAttribute('aria-disabled') === 'true';

  function flash(key) {
    key.classList.add('is-down');
    setTimeout(() => key.classList.remove('is-down'), 120);
  }

  /* ---------- Hero device: the terminal UI ---------- */
  function device(root) {
    const lcd = root.querySelector('[data-lcd]');
    const status = root.querySelector('[data-status]');
    const leds = Array.from(root.querySelectorAll('[data-led]'));
    const ledTexts = Array.from(root.querySelectorAll('[data-led-text]'));
    const keys = new Map(Array.from(root.querySelectorAll('[data-key]'), (k) => [k.dataset.key, k]));

    let screen = 'f1';
    let fix = 0;
    let spin = 0;
    let timers = [];
    let spinner = 0;
    let touched = false;

    const HEAD = [['BorrowMap', 'o'], '  greeting'];
    const PROMPT = [['~/greeting', 'd'], ' $ '];
    const NOTHING = [['Nothing in your files changes until'], ['you say so.']];
    const PROB = [[['Problem 1 of 1', 'd']], [['user', 'o'], ' is gone after line 7, but line 8'], ['needs it']];
    const TRIED = [['✓ ', 'g'], 'Tried on a copy: your code compiles.'];
    const SAVED = [
      [['  · Let log_name borrow name instead'], ['    of taking it']],
      [['  · Give away a copy and keep the'], ['    original']],
      [['  · Use user first, then give it away'], []],
    ];
    const run = (label) => [[SPIN[spin % SPIN.length], 'o'], ' ' + label + ' '.repeat(COLS - 6 - label.length) + '0:00'];
    const menu = (label, key, sel) => {
      const text = (sel ? ' › ' : '   ') + label + ' '.repeat(COLS - 5 - label.length) + key + ' ';
      return [sel ? [text, 'k'] : text];
    };
    const checking = (n) => [HEAD, [], run('Checking your code'), [],
      [['  ✓ ', 'g'], 'Rust found a problem'],
      ['    ', ['user', 'o'], ' is gone after line 7, but'],
      ['    line 8 needs it'],
      [['    src/main.rs, line 8', 'd']],
      n < 0 ? [['  › ', 'o'], 'Try fixes on a copy'] : [['  › ', 'o'], 'Try fixes on a copy', ['  ' + n + ' of 4 tried', 'd']],
      [], NOTHING[0], NOTHING[1], [['Esc', 'o'], '  Stop']];
    const saving = (phase) => [HEAD, [], run('Saving 1 fix'), [],
      phase ? [['  ✓ ', 'g'], 'Try the fix on a copy'] : [['  › ', 'o'], 'Try the fix on a copy'],
      phase ? [['  › ', 'o'], 'Run your tests'] : [['  · Run your tests', 'd']],
      [['  · Write the change to your files', 'd']], [],
      ['Nothing is written before the rest is'], ['done.'], [], [],
      phase ? [['Esc', 'o'], '  Stop    ', ['T', 'o'], '  Save without the tests'] : [['Esc', 'o'], '  Stop']];

    const SCREENS = {
      idle: () => [[...PROMPT, 'cargo borrowmap', [' ', 'cur']]],
      c0: () => [HEAD, [], run('Checking your code'), [], [['  › ', 'o'], 'Ask Rust what is wrong'], [['  · Try fixes on a copy', 'd']], [], NOTHING[0], NOTHING[1], [], [], [], [['Esc', 'o'], '  Stop']],
      c1: () => checking(-1),
      c2: () => checking(0),
      c3: () => checking(1),
      c4: () => checking(2),
      c5: () => checking(3),
      f1: () => [...PROB, ['Fix 1 of 3 · ', ['recommended', 'g']], ['Let ', ['log_name', 'o'], ' borrow ', ['name', 'o'], ' instead of'], ['taking it'],
        [['1 ', 'd'], ['- fn log_name(name: String) {', 'r']], [['1 ', 'd'], ['+ fn log_name(name: &str) {', 'g']],
        [['7 ', 'd'], ['-     log_name(user);', 'r']], [['7 ', 'd'], ['+     log_name(&user);', 'g']], [], TRIED],
      f2: () => [...PROB, ['Fix 2 of 3'], ['Give away a copy and keep the original'],
        [['7 ', 'd'], ['-     log_name(user);', 'r']], [['7 ', 'd'], ['+     log_name(user.clone());', 'g']], [], [],
        ['· Makes a copy each time this runs.'], [], TRIED],
      f3: () => [...PROB, ['Fix 3 of 3'], ['Use ', ['user', 'o'], ' first, then give it away'],
        [['7 ', 'd'], ['-     log_name(user);', 'r']], [['7 ', 'd'], '      println!("done: {user}");'], [['8 ', 'd'], ['+     log_name(user);', 'g']], [],
        [['! The order changes: ', 'y'], ['println!("done:', 'o']], [['  {user}")', 'o'], [' now runs before', 'y']], [['  log_name(user)', 'o'], ['.', 'y']], TRIED],
      s0: () => saving(0),
      s1: () => saving(1),
      s2: () => [HEAD, [], [['✓ ', 'g'], 'Saved 1 fix. Your code compiles.'], [], SAVED[fix][0], SAVED[fix][1],
        ['  Changed: src/main.rs'], [], ['  This project has no tests to run.'], [],
        menu('Finish', 'Q', true), menu('Look for copies you don’t need', 'L', false), menu('Undo the last save', 'U', false)],
      u0: () => [HEAD, [], run('Putting your files back')],
      u1: () => [HEAD, [], [['✓ ', 'g'], 'Undone. Your files are as they were.'], [], menu('Finish', 'Q', true), menu('Check again', 'C', false)],
      sk: () => [HEAD, [], [['! ', 'y'], 'Nothing was changed.'], [], ['  1 problem is still open:'], ['  · ', ['user', 'o'], ' is gone after line 7, but'], ['    line 8 needs it'], [['    src/main.rs, line 8', 'd']], [], menu('Finish', 'Q', true), menu('Check again', 'C', false)],
      qOpen: () => [[...PROMPT, 'cargo borrowmap'], ['BorrowMap · 1 problem is still open.'], [...PROMPT, [' ', 'cur']]],
      qSaved: () => [[...PROMPT, 'cargo borrowmap'], ['BorrowMap · Saved 1 fix in'], ['src/main.rs. This project has no'], ['tests to run.'], ['  Undo the last save with cargo'], ['  borrowmap undo'], [...PROMPT, [' ', 'cur']]],
      qUndone: () => [[...PROMPT, 'cargo borrowmap'], ['BorrowMap · Undone. Your files are as'], ['they were.'], [...PROMPT, [' ', 'cur']]],
    };
    const STATUS = {
      idle: 'Shell prompt in the greeting project.',
      c0: 'Checking your code.',
      c5: 'Rust found a problem. 3 of 4 fixes tried.',
      f1: 'Fix 1 of 3, recommended: Let log_name borrow name instead of taking it. Tried on a copy: your code compiles.',
      f2: 'Fix 2 of 3: Give away a copy and keep the original. Makes a copy each time this runs. Tried on a copy: your code compiles.',
      f3: 'Fix 3 of 3: Use user first, then give it away. The order changes. Tried on a copy: your code compiles.',
      s0: 'Saving 1 fix.',
      s2: 'Saved 1 fix. Your code compiles. This project has no tests to run.',
      u0: 'Putting your files back.',
      u1: 'Undone. Your files are as they were.',
      sk: 'Nothing was changed. 1 problem is still open.',
      qOpen: 'Quit. 1 problem is still open.',
      qSaved: 'Quit. Saved 1 fix in src/main.rs.',
      qUndone: 'Quit. Your files are as they were.',
    };
    const RUNNING = new Set(['c0', 'c1', 'c2', 'c3', 'c4', 'c5', 's0', 's1', 'u0']);
    const LEDS = {
      c0: 'p00', c1: 'p00', c2: 'p00', c3: 'p00', c4: 'p00', c5: 'p00',
      f1: 'd10', f2: 'd10', f3: 'd10', s0: 'ddp', s1: 'ddp', s2: 'ddd', u0: 'ddp', u1: 'd00', sk: 'd00',
    };
    const FIXES = ['f1', 'f2', 'f3'];

    function render() {
      paint(lcd, SCREENS[screen]());
      const isFix = FIXES.includes(screen);
      const shell = screen === 'idle' || screen.startsWith('q');
      const rest = !RUNNING.has(screen);
      const on = {
        run: rest && shell,
        next: isFix,
        s: isFix,
        u: screen === 's2',
        q: isFix || screen === 's2' || screen === 'u1' || screen === 'sk',
        c: screen === 'u1' || screen === 'sk',
        enter: isFix,
      };
      keys.forEach((key, id) => setOff(key, !on[id]));
      const led = LEDS[screen] || '000';
      leds.forEach((el, i) => {
        const c = led[i];
        el.classList.toggle('is-done', c === 'd');
        el.classList.toggle('is-on', c === '1' || c === 'p');
        el.classList.toggle('is-pulse', c === 'p' && !reduced());
        ledTexts[i].textContent = c === 'd' ? ': done' : c === 'p' ? ': running' : c === '1' ? ': current' : ': not started';
      });
      if (STATUS[screen]) status.textContent = STATUS[screen];
    }

    function stop() {
      timers.forEach(clearTimeout);
      timers = [];
      clearInterval(spinner);
      spinner = 0;
    }
    const later = (ms, fn) => timers.push(setTimeout(fn, ms));
    const show = (s) => {
      screen = s;
      render();
    };

    function play(steps, end) {
      stop();
      if (reduced()) {
        show(end);
        return;
      }
      spinner = setInterval(() => {
        spin += 1;
        if (RUNNING.has(screen)) paint(lcd, SCREENS[screen]());
      }, 90);
      let at = 0;
      for (const [s, ms] of steps) {
        later(at, () => show(s));
        at += ms;
      }
      later(at, () => {
        stop();
        show(end);
      });
    }

    function press(id) {
      const fx = FIXES.indexOf(screen);
      if (id === 'run' || id === 'c') play([['c0', 1000], ['c1', 600], ['c2', 340], ['c3', 340], ['c4', 340], ['c5', 520]], 'f1');
      else if (id === 'next') show(FIXES[(fx + 1) % 3]);
      else if (id === 'enter') {
        fix = fx;
        play([['s0', 700], ['s1', 700]], 's2');
      } else if (id === 's') show('sk');
      else if (id === 'u') play([['u0', 650]], 'u1');
      else if (id === 'q') show(screen === 's2' ? 'qSaved' : screen === 'u1' ? 'qUndone' : 'qOpen');
    }

    function trigger(id) {
      const key = keys.get(id);
      if (!key || isOff(key)) return;
      if (!touched) {
        touched = true;
        status.setAttribute('aria-live', 'polite');
      }
      press(id);
    }

    keys.forEach((key, id) => {
      key.disabled = false;
      key.addEventListener('click', () => trigger(id));
    });

    const SHORTCUTS = { r: 'run', arrowright: 'next', s: 's', u: 'u', q: 'q', c: 'c' };
    root.addEventListener('keydown', (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.defaultPrevented) return;
      const id = SHORTCUTS[event.key.toLowerCase()];
      if (!id) return;
      event.preventDefault();
      const key = keys.get(id);
      if (!isOff(key)) flash(key);
      trigger(id);
    });

    if (reduced()) {
      render();
    } else {
      show('idle');
      onFirstView(root, () => {
        later(900, () => {
          if (screen === 'idle') press('run');
        });
      });
    }
  }

  /* ---------- 01 Trial bench ---------- */
  function bench(root) {
    const lcd = root.querySelector('[data-bench-lcd]');
    const title = root.querySelector('[data-bench-title]');
    const status = root.querySelector('[data-bench-status]');
    const verdict = root.querySelector('[data-verdict]');
    const risk = root.querySelector('[data-risk]');
    const reset = root.querySelector('[data-bench-reset]');
    const out = {};
    root.querySelectorAll('[data-r]').forEach((dd) => {
      out[dd.dataset.r] = dd;
    });

    const SOURCE = [
      'fn log_name(name: String) {',
      '    println!("logging: {name}");',
      '}',
      '',
      'fn main() {',
      '    let user = String::from("Ada");',
      '    log_name(user);',
      '    println!("done: {user}");',
      '}',
    ];
    const BEFORE_STATUS = status.textContent;
    const CANDIDATES = {
      A: {
        name: 'Borrow the value',
        edits: { 7: '    log_name(&user);' },
        tone: 'r',
        ok: false,
        ms: 107,
        result: [[['✗ ', 'r'], 'cargo check · 107 ms'], [['error[E0308]', 'r'], ': mismatched types'], [[' --> src/main.rs:7:14', 'd']], [['expected `String`, found `&String`', 'o']]],
        check: 'error E0308',
        cost: 'borrow · no explicit copy',
        cls: 0,
        perm: 'not-offered',
        num: 'No number',
        risk: 'Not offered: the trial adds error E0308 in the same function.',
        verdict: 'A fails its trial: rustc reports E0308 because log_name still takes a String. BorrowMap gives it no number.',
        status: 'Candidate A changes line 7 to log_name(&user). cargo check fails in 107 ms with error E0308, mismatched types, at line 7: expected String, found &String.',
      },
      B: {
        name: 'Clone the moved value',
        edits: { 7: '    log_name(user.clone());' },
        tone: 'g',
        ok: true,
        ms: 49,
        result: [[['✓ ', 'g'], 'cargo check · 49 ms'], [['$ ', 'd'], 'cargo run'], ['logging: Ada'], ['done: Ada']],
        check: 'ok',
        cost: 'clone · may allocate',
        cls: 4,
        perm: 'can-apply',
        num: 'Number 2',
        risk: 'Copy cost and behavior depend on the type. A shared handle may still alias the original.',
        verdict: 'B compiles, and the program prints logging: Ada, then done: Ada. BorrowMap numbers it 2: the clone may allocate.',
        status: 'Candidate B changes line 7 to log_name(user.clone()). cargo check passes in 49 ms. cargo run prints logging: Ada, then done: Ada.',
      },
      C: {
        name: 'Use the value before moving it',
        edits: { 7: '    println!("done: {user}");', 8: '    log_name(user);' },
        tone: 'y',
        ok: true,
        ms: 45,
        result: [[['✓ ', 'g'], 'cargo check · 45 ms'], [['$ ', 'd'], 'cargo run'], ['done: Ada'], ['logging: Ada']],
        check: 'ok',
        cost: 'order of effects changes',
        cls: 1,
        perm: 'read-first',
        num: 'Number 3',
        risk: 'Statements run in a different order. Output, mutations and observed values can change.',
        verdict: 'C compiles, but the program prints done: Ada before logging: Ada. BorrowMap numbers it 3 and marks it read first.',
        status: 'Candidate C swaps lines 7 and 8. cargo check passes in 45 ms. cargo run prints done: Ada, then logging: Ada.',
      },
      D: {
        name: 'Let log_name borrow name as &str',
        edits: { 1: 'fn log_name(name: &str) {', 7: '    log_name(&user);' },
        tone: 'g',
        ok: true,
        ms: 50,
        result: [[['✓ ', 'g'], 'cargo check · 50 ms'], [['$ ', 'd'], 'cargo run'], ['logging: Ada'], ['done: Ada']],
        check: 'ok',
        cost: 'signature change',
        cls: 2,
        perm: 'can-apply',
        num: 'Number 1, recommended',
        risk: 'The report records no risks for this edit.',
        verdict: 'D compiles, and the program prints logging: Ada, then done: Ada. BorrowMap numbers it 1 and recommends it.',
        status: 'Candidate D changes line 1 to fn log_name(name: &str) and line 7 to log_name(&user). cargo check passes in 50 ms. cargo run prints logging: Ada, then done: Ada.',
      },
    };
    const tried = new Set();
    const firstRisk = risk.textContent;
    let timer = 0;
    let spinner = 0;

    const code = (edits, tone, errorLine) => SOURCE.map((text, i) => {
      const n = i + 1;
      if (edits && edits[n] !== undefined) return [[n + '+ ', tone], [edits[n], tone]];
      if (n === errorLine) return [[n + '! ', 'r'], text];
      return [[n + '  ', 'd'], text];
    });
    const BEFORE = [...code(null, '', 8), [],
      [['$ ', 'd'], 'cargo check'], [['error[E0382]', 'r'], ': borrow of moved value:'], ['`user`'], [[' --> src/main.rs:8:22', 'd']]];

    function readout(name, value, led) {
      const dd = out[name];
      dd.replaceChildren();
      if (led) {
        const dot = document.createElement('span');
        dot.className = 'led ' + led;
        dd.append(dot);
      }
      dd.append(value);
    }
    function classMeter(cls) {
      const dd = out.class;
      const meter = document.createElement('span');
      meter.className = 'cls';
      meter.setAttribute('aria-hidden', 'true');
      for (let i = 0; i <= 5; i += 1) {
        const cell = document.createElement('span');
        if (i === cls) cell.className = 'on';
        meter.append(cell);
      }
      dd.replaceChildren(meter, String(cls));
    }

    function stop() {
      clearTimeout(timer);
      clearInterval(spinner);
    }

    function showBefore() {
      stop();
      paint(lcd, BEFORE);
      title.textContent = 'before';
      status.textContent = BEFORE_STATUS;
      readout('check', 'error E0382', 'is-bad');
      readout('time', '308 ms, baseline');
      readout('cost', '–');
      readout('class', '–');
      readout('perm', '–');
      readout('num', '4 tried, 3 numbered');
      risk.textContent = firstRisk;
    }

    function finish(id) {
      const c = CANDIDATES[id];
      paint(lcd, [...code(c.edits, c.tone), [], ...c.result]);
      status.textContent = c.status;
      readout('check', c.check, c.ok ? 'is-ok' : 'is-bad');
      readout('time', c.ms + ' ms');
      readout('cost', c.cost);
      classMeter(c.cls);
      readout('perm', c.perm);
      readout('num', c.num);
      risk.textContent = c.risk;
      tried.add(id);
      const led = root.querySelector(`[data-score="${id}"]`);
      led.classList.toggle('is-ok', c.ok);
      led.classList.toggle('is-bad', !c.ok);
      root.querySelector(`[data-score-text="${id}"]`).textContent = c.ok ? ': compiles' : ': fails';
      let text = `Tried ${tried.size} of 4. ${c.verdict}`;
      if (tried.size === 4) text += ' All four tried: BorrowMap orders them D, B, C and gives A no number.';
      verdict.textContent = text;
    }

    function trial(id) {
      stop();
      const c = CANDIDATES[id];
      title.textContent = 'candidate ' + id;
      reset.removeAttribute('aria-disabled');
      if (reduced()) {
        finish(id);
        return;
      }
      let spin = 0;
      const frame = () => paint(lcd, [...code(c.edits, 'o'), [],
        [['$ ', 'd'], 'cargo check'], [[SPIN[spin % SPIN.length] + ' ', 'o'], 'Trying the edit on a copy'], [], []]);
      frame();
      ['check', 'time', 'cost', 'class', 'perm', 'num'].forEach((name) => readout(name, '…'));
      spinner = setInterval(() => {
        spin += 1;
        frame();
      }, 90);
      timer = setTimeout(() => {
        clearInterval(spinner);
        finish(id);
      }, Math.max(520, c.ms * 8));
    }

    const group = radioGroup(root.querySelector('[data-pick]'), (radio) => trial(radio.dataset.cand));
    reset.disabled = false;
    reset.setAttribute('aria-disabled', 'true');
    reset.addEventListener('click', () => {
      if (isOff(reset)) return;
      group.clear();
      showBefore();
      reset.setAttribute('aria-disabled', 'true');
    });
    root.querySelectorAll('[data-score]').forEach((led) => led.classList.remove('is-ok', 'is-bad'));
  }

  /* ---------- 02 Sequencer ---------- */
  function sequencer(root) {
    const key = root.querySelector('[data-seq-play]');
    const clock = root.querySelector('[data-seq-clock]');
    const rows = Array.from(root.querySelectorAll('[data-seq-row]'), (row) => ({
      row,
      fill: row.querySelector('.fill'),
      label: row.querySelector('.seq-ms'),
      start: Number(row.dataset.start),
      ms: Number(row.dataset.ms),
      bad: row.classList.contains('is-bad'),
    }));
    const TOTAL = rows.reduce((sum, r) => sum + r.ms, 0);
    const SLOW = 4;
    let raf = 0;
    let t0 = 0;

    function draw(t) {
      for (const r of rows) {
        const wait = t <= r.start;
        const running = !wait && t < r.start + r.ms;
        const width = wait ? 0 : Math.min(r.ms, t - r.start);
        r.fill.setAttribute('width', String(width));
        r.label.textContent = Math.floor(running ? width : r.ms) + ' ms';
        r.row.classList.toggle('is-wait', wait);
        r.row.classList.toggle('is-run', running);
        r.row.classList.toggle('is-bad', r.bad && !wait && !running);
      }
      paint(clock, [[String(Math.min(TOTAL, Math.floor(t))).padStart(4, '0') + ' MS']]);
    }

    function end() {
      cancelAnimationFrame(raf);
      raf = 0;
      draw(TOTAL);
      key.textContent = 'PLAY';
    }

    function tick(now) {
      if (!t0) t0 = now;
      const t = (now - t0) / SLOW;
      if (t >= TOTAL) {
        end();
        return;
      }
      draw(t);
      raf = requestAnimationFrame(tick);
    }

    function start() {
      if (reduced()) {
        end();
        return;
      }
      t0 = 0;
      draw(0);
      key.textContent = 'STOP';
      raf = requestAnimationFrame(tick);
    }

    key.disabled = false;
    key.addEventListener('click', () => (raf ? end() : start()));
    onFirstView(root, () => {
      if (!raf && !reduced()) start();
    });
  }

  /* ---------- 04 Pad bank ---------- */
  function padbank(root) {
    const PADS = [
      ['E0106', 'missing lifetime specifier', 'src/main.rs:1:41', 'expected named lifetime parameter', 'Return one of two inputs', 'choose'],
      ['E0277', '`Rc<String>` cannot be sent between threads safely', 'src/main.rs:6:35', '`Rc<String>` cannot be sent between threads safely', 'Share ownership between threads', 'sharing'],
      ['E0373', 'closure may outlive the current function, but it borrows `prefix`, which is owned by the current function', 'src/main.rs:2:5', 'may outlive borrowed value `prefix`', 'Return a closure that owns its input', 'capture'],
      ['E0382', 'borrow of moved value: `user`', 'src/main.rs:8:22', 'value borrowed here after move', 'Repair a moved string', 'greeting'],
      ['E0499', 'cannot borrow `v[_]` as mutable more than once at a time', 'src/main.rs:4:14', 'second mutable borrow occurs here', 'Check two runtime indices', 'positions'],
      ['E0502', 'cannot borrow `inbox` as immutable because it is also borrowed as mutable', 'src/main.rs:15:28', 'immutable borrow occurs here', 'Borrow one field after reading another', 'fields'],
      ['E0503', 'cannot use `self.limit` because it was mutably borrowed', 'src/main.rs:2:22', 'use of borrowed `*self`', 'Follow an error into a macro call', 'capacity'],
      ['E0505', 'cannot move out of `lock` because it is borrowed', 'src/main.rs:11:23', 'move out of `lock` occurs here', 'Release a lock before consuming its owner', 'guard'],
      ['E0506', 'cannot assign to `count` because it is borrowed', 'src/main.rs:4:5', '`count` is assigned to here but it was already borrowed', 'Remember a value before a write', 'snapshot'],
      ['E0515', 'cannot return value referencing local variable `label`', 'src/main.rs:3:5', 'returns a value referencing data owned by the current function', 'Return a locally built string', 'badge'],
      ['E0521', 'borrowed data escapes outside of function', 'src/main.rs:6:5', '`items` escapes the function body here', 'Read a value before building a deferred job', 'jobs'],
      ['E0596', 'cannot borrow `events` as mutable, as it is not declared as mutable', 'src/main.rs:3:5', 'cannot borrow as mutable', 'Start with an immutable binding', 'binding'],
      ['E0597', '`text` does not live long enough', 'src/main.rs:6:18', 'borrowed value does not live long enough', 'Move the value into a trait object', 'boxed'],
      ['E0716', 'temporary value dropped while borrowed', 'src/main.rs:2:16', 'creates a temporary value which is freed while still in use', 'Keep the owner of a temporary alive', 'trim'],
      ['', 'future cannot be sent between threads safely', 'src/main.rs:13:16', 'future returned by `update` is not `Send`', 'Keep a guard out of a suspended future', 'suspend'],
      ['', 'lifetime may not live long enough', 'src/main.rs:2:5', 'returning this value requires that `\'a` must outlive `\'static`', 'Return a borrowed trait object', 'boxes'],
    ];
    const lcd = root.querySelector('[data-pad-lcd]');
    const status = root.querySelector('[data-pad-status]');
    const link = root.querySelector('[data-pad-link]');
    const linkTitle = root.querySelector('[data-pad-title]');
    const project = root.querySelector('[data-pad-project]');
    const grid = root.querySelector('[data-pads]');
    const BASE = 'https://github.com/occarjlg6/borrowmap/blob/main/cli/README.md#';

    function show(i) {
      const [code, msg, loc, label, exercise, dir] = PADS[i];
      const tag = code ? `error[${code}]` : 'error';
      const head = wrap(`${tag}: ${msg}`, COLS);
      const rows = head.map((line, n) => (n === 0 ? [[tag, 'r'], line.slice(tag.length)] : [line]));
      rows.push([[' --> ' + loc, 'd']]);
      wrap(label, COLS).forEach((line) => rows.push([[line, 'o']]));
      rows.push([]);
      wrap(exercise, COLS - 10).forEach((line, n) => rows.push([[n === 0 ? 'Exercise  ' : '          ', 'd'], line]));
      paint(lcd, rows);
      const [, line, column] = loc.split(':');
      status.textContent = `${code || 'Error without a code'} in the ${dir} project: ${plain(msg)}, at src/main.rs line ${line}, column ${column}. Exercise: ${exercise}.`;
      link.href = BASE + exercise.toLowerCase().replace(/ /g, '-');
      linkTitle.textContent = exercise;
      project.textContent = 'Project: ' + dir;
    }

    project.textContent = 'Project: greeting';
    radioGroup(grid, (radio) => show(Number(radio.dataset.pad)), () => getComputedStyle(grid).gridTemplateColumns.split(' ').length);
  }

  /* ---------- 05 Exit status ---------- */
  function report(root) {
    const pre = root.querySelector('[data-out]');
    const cmd = root.querySelector('[data-out-cmd]');
    const led = root.querySelector('[data-out-led]');
    const parse = root.querySelector('[data-out-parse]');
    const note = root.querySelector('[data-out-note]');
    const project = root.querySelector('[data-out-project]');

    function show(code) {
      const tpl = root.querySelector(`template[data-out-tpl="${code}"]`);
      pre.replaceChildren(tpl.content.cloneNode(true));
      pre.scrollLeft = 0;
      pre.setAttribute('aria-label', `Output for exit status ${code}`);
      cmd.textContent = tpl.dataset.cmd;
      project.textContent = tpl.dataset.project;
      const ok = tpl.dataset.parse === 'ok';
      led.classList.toggle('is-ok', ok);
      led.classList.toggle('is-bad', !ok);
      parse.textContent = `exit ${code} · ${ok ? 'parse' : 'do not parse'}`;
      note.textContent = tpl.dataset.note;
    }

    radioGroup(root.querySelector('[data-exits]'), (radio) => show(radio.dataset.exit));
  }

  /* ---------- 06 Copy keys ---------- */
  function copyKeys() {
    const status = document.querySelector('[data-copy-status]');
    document.querySelectorAll('[data-copy]').forEach((button) => {
      const pre = document.getElementById(button.dataset.copy);
      const label = button.querySelector('[data-copy-label]');
      const dot = button.querySelector('.led');
      let timer = 0;
      const done = (text, ok) => {
        label.textContent = text;
        dot.classList.toggle('is-ok', ok);
        clearTimeout(timer);
        timer = setTimeout(() => {
          label.textContent = 'Copy';
          dot.classList.remove('is-ok');
        }, 2400);
      };
      button.addEventListener('click', async () => {
        const clone = pre.cloneNode(true);
        clone.querySelectorAll('.p').forEach((prompt) => prompt.remove());
        const text = clone.textContent.trim();
        try {
          if (!navigator.clipboard) throw new Error('no clipboard');
          await navigator.clipboard.writeText(text);
          done('Copied', true);
          status.textContent = 'Copied to the clipboard.';
        } catch {
          const range = document.createRange();
          range.selectNodeContents(pre);
          const selection = getSelection();
          selection.removeAllRanges();
          selection.addRange(range);
          done('Selected', false);
          status.textContent = 'The commands are selected. Copy them with your keyboard.';
        }
      });
    });
  }

  /* ---------- Navigation: mark the section in view ---------- */
  function sectionNav() {
    if (!('IntersectionObserver' in window)) return;
    const links = new Map();
    document.querySelectorAll('.nav a[href^="#"]').forEach((a) => links.set(a.getAttribute('href').slice(1), a));
    const visible = new Set();
    const update = (entries) => {
      entries.forEach((e) => (e.isIntersecting ? visible.add(e.target.id) : visible.delete(e.target.id)));
      let current = '';
      links.forEach((a, id) => {
        if (visible.has(id)) current = id;
      });
      links.forEach((a, id) => {
        if (id === current) a.setAttribute('aria-current', 'true');
        else a.removeAttribute('aria-current');
      });
    };
    // A band across the middle of the viewport. With the document as root,
    // browsers keep the margin when the page is shown in a cross-origin frame.
    const margin = '-45% 0px -50% 0px';
    let io;
    try {
      io = new IntersectionObserver(update, { root: document, rootMargin: margin });
    } catch (err) {
      io = new IntersectionObserver(update, { rootMargin: margin });
    }
    links.forEach((a, id) => {
      const section = document.getElementById(id);
      if (section) io.observe(section);
    });
  }

  /* ---------- Code blocks that scroll sideways get a tab stop ---------- */
  function scrollStops() {
    const blocks = Array.from(document.querySelectorAll('.cmd pre'));
    const update = () => blocks.forEach((pre) => {
      if (pre.scrollWidth > pre.clientWidth + 1) pre.tabIndex = 0;
      else pre.removeAttribute('tabindex');
    });
    update();
    if ('ResizeObserver' in window) new ResizeObserver(update).observe(document.documentElement);
  }

  const hero = document.querySelector('[data-device]');
  if (hero) device(hero);
  const benchRoot = document.querySelector('[data-bench]');
  if (benchRoot) bench(benchRoot);
  const seqRoot = document.querySelector('[data-seq]');
  if (seqRoot) sequencer(seqRoot);
  const padRoot = document.querySelector('[data-padbank]');
  if (padRoot) padbank(padRoot);
  const reportRoot = document.querySelector('[data-report]');
  if (reportRoot) report(reportRoot);
  copyKeys();
  scrollStops();
  sectionNav();
})();
