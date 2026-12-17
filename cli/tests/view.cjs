// Run from the checkout with Node, Playwright, Chromium and the Rust toolchain.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { chromium } = require('playwright');
const cwd = path.resolve(__dirname, '..');

function buildExample() {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'borrowmap-view-'));
  try {
    const dir = path.join(temp, 'store-workspace');
    fs.cpSync(path.join(cwd, 'fixtures', 'store-workspace'), dir, {
      recursive: true,
      filter: (f) => path.basename(f) !== 'target',
    });
    const check = (...flags) => {
      const result = spawnSync(
        'cargo',
        [
          'run',
          '--quiet',
          '--locked',
          '--offline',
          '--',
          '--manifest-path',
          path.join(dir, 'Cargo.toml'),
          ...flags,
          '--',
          '--offline',
        ],
        { cwd, encoding: 'utf8', timeout: 120_000 },
      );
      assert.ifError(result.error);
      assert.equal(result.status, 1, result.stderr);
      assert(!result.stdout.includes('\x1b'), 'Captured text contains terminal controls');
      return result.stdout;
    };
    const full = check('--html');
    assert.match(full, /app\/src\/report\.rs:6:5/);
    assert.match(full, /store\/src\/pricing\.rs:10:\d+/);
    assert.match(full, /Own the result · Can apply/);
    assert.match(full, /rustc ok/);
    assert(full.indexOf('E0502') < full.indexOf('Can apply'));
    assert.match(full, /cargo borrowmap apply 1/);
    const html = fs.readFileSync(path.join(dir, 'target', 'borrowmap', 'index.html'), 'utf8');
    const short = check('--format', 'short').trim().split(/\r?\n/);
    assert.equal(short.length, 1);
    assert.match(short[0], /^app\/src\/report\.rs:6:5: E0502 .+cargo borrowmap apply 1 --report [a-f0-9]{16} --manifest-path .*Cargo.toml.*$/);
    return html;
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}

// Portable reduction of the 2,500-line case with independent errors
// at the top, middle and bottom. Use the actual compiler report.
function largeReport() {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'borrowmap-large-'));
  try {
    fs.mkdirSync(path.join(temp, 'src'));
    fs.writeFileSync(path.join(temp, 'Cargo.toml'),
      '[workspace]\n[package]\nname="large"\nversion="0.1.0"\nedition="2021"\n');
    const rust = Array.from({ length: 2500 }, (_, i) => 'pub fn id_' + i + '() -> u32 { ' + i + ' }');
    rust[9] = 'fn consume(_: String) {} pub fn log(s:String){consume(s); println!("{s}");}';
    rust[1249] = 'pub fn read(v:Vec<u32>){let _n=v.into_iter().count(); println!("{v:?}");}';
    rust[2499] = 'pub fn start(n:u32){std::thread::spawn(||println!("{n}"));}';
    fs.writeFileSync(path.join(temp, 'src/lib.rs'), rust.join('\n') + '\n');
    const res = spawnSync('cargo', ['run', '--quiet', '--offline', '--locked', '--',
      '--manifest-path', path.join(temp, 'Cargo.toml'), '--offline', '--json'],
      { cwd, encoding: 'utf8', timeout: 120_000 });
    assert.ifError(res.error);
    assert.equal(res.status, 1, res.stderr);
    const data = JSON.parse(res.stdout);
    assert.deepEqual(data.cases.map((c) => c.code).sort(), ['E0373', 'E0382', 'E0382']);
    for (const c of data.cases) {
      const first = c.fixes.find((f) => f.number);
      assert(first, c.title);
      assert.equal(first.remaining, 2);
      assert.doesNotMatch(first.proof, /rustc ok/);
      assert.doesNotMatch(first.title, /on each iteration/);
    }
    return data;
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}

async function main() {
  const html = process.argv[2] ? fs.readFileSync(process.argv[2], 'utf8') : buildExample();
  const script = /(<script type="application\/json" id="report">)([\s\S]*?)(<\/script>)/;
  const report = JSON.parse(html.match(script)[2]);
  const example = report.cases[0];
  const fixes = example.fixes.filter((f) => f.check === 'ok');
  assert(fixes.length >= 2);
  const apply = (f) => 'cargo borrowmap apply ' + f.number + ' --report ' + report.report_id + (report.selection?.manifest_suffix || '');
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH, headless: true });
  const errors = [];
  try {
    const loadTimes = [];
    async function open(width, data = null, mode = 'light', measure = false) {
      const page = await browser.newPage({
        offline: true,
        colorScheme: mode,
        viewport: { width, height: 800 },
      });
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('request', (req) => errors.push('Network request ' + req.url()));
      const payload = data
        ? html.replace(
            script,
            (_, before, body, after) => before + JSON.stringify(data).replaceAll('<', '\\u003c') + after,
          )
        : html;
      const start = performance.now();
      await page.setContent(payload);
      if (measure) {
        assert(await page.evaluate(() => document.querySelector('.badge')?.offsetWidth > 0));
        loadTimes.push(Math.round(performance.now() - start));
      }
      page.setDefaultTimeout(3000);
      assert.deepEqual(errors, []);
      return page;
    }
    async function fits(page) {
      assert(
        await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        'Content wider than viewport',
      );
      assert(
        await page.evaluate(() =>
          [...document.querySelectorAll('button,select,summary')].every(
            (b) => !b.offsetWidth || (b.offsetWidth >= 24 && b.offsetHeight >= 24),
          ),
        ),
      );
    }
    {
      const filtered = JSON.parse(JSON.stringify(report));
      filtered.subset = { query: 'id:' + fixes[1].number, matches: 1, total: 1 };
      for (const f of filtered.cases[0].fixes) f.filter_match = f.number === fixes[1].number;
      const page = await open(900, filtered);
      const match = page.locator('.option[aria-pressed=true]');
      assert.equal(await match.locator('.rank').textContent(), '#' + fixes[1].number);
      assert.match(await match.innerText(), /Matches filter/);
      assert.equal(await page.locator('.option').count(), fixes.length);
      await page.close();
    }
    for (const [width, mode] of [320, 390, 600, 768, 900, 1100, 1440, 1920].flatMap((w) => [
      [w, 'light'],
      [w, 'dark'],
    ])) {
      const page = await open(width, null, mode);
      await fits(page);
      assert.equal(await page.locator('html').getAttribute('data-mode'), mode);
      assert.equal(await page.locator('.badge').textContent(), 'E0502');
      assert.equal(await page.locator('.source').count(), 2);
      assert.equal(await page.locator('.annotation').count(), example.pins.length);
      assert.match(await page.locator('.evidence').innerText(), /pricing\.rs:10:\d+/);
      assert.equal(await page.locator('.option').count(), fixes.length);
      assert.equal(await page.locator('.option[aria-pressed=true] .rank').textContent(), '#' + fixes[0].number);
      assert((await page.locator('#preview .insert').count()) > 0);
      await page.locator('#run').click();
      assert(await page.locator('.coverage').isVisible());
      await page.locator('#run').click();
      assert(await page.locator('.coverage').isHidden());
      if (width <= 820) {
        await page.locator('.jump-fixes').click();
        assert(await page.locator('.changes h2').evaluate(h => h === document.activeElement));
        await page.locator('.jump-source').click();
        assert(await page.locator('.evidence h2').evaluate(h => h === document.activeElement));
      }
      await page.locator('.option').first().focus();
      await page.keyboard.press('ArrowDown');
      assert.equal(await page.locator('.apply code').innerText(), apply(fixes[1]));
      await page.locator('.option').first().click();
      await page.locator('#theme').click();
      assert.notEqual(await page.locator('html').getAttribute('data-mode'), mode);
      await page.evaluate(() =>
        Object.defineProperty(navigator, 'clipboard', { value: { writeText: (t) => (window.copied = t) } }),
      );
      await page.locator('.apply .copy').click();
      assert.equal(await page.evaluate(() => window.copied), apply(fixes[0]));
      await page.locator('#preview .after').click();
      assert.equal(await page.locator('#preview .remove:visible').count(), 0);
      assert(await page.locator('#preview .insert').first().isVisible());
      await page.locator('#preview .strip .copy').click();
      await page.locator('#preview .after').click();
      assert(await page.locator('#preview .remove').first().isVisible());
      assert.equal(await page.evaluate(() => window.copied), fixes[0].patch);
      await page.locator('.source .copy').first().click();
      assert.equal(await page.evaluate(() => window.copied), 'app/src/report.rs:6:5');
      assert.equal(await page.locator('#switcher').isHidden(), true);
      assert.equal(await page.locator('.group').first().textContent(), 'Can apply');
      assert.equal(await page.locator('h2:visible').count(), 2);
      assert.equal(await page.locator('#workspace').getAttribute('title'), report.workspace);
      assert.equal(await page.locator('#preview .strip code').innerText(), fixes[0].edits[0].file);
      assert.equal(await page.locator('.source .context:visible').count(), 0);
      await page.locator('.expand').first().click();
      assert((await page.locator('.source .context:visible').count()) > 0);
      await page.locator('#step-1').click();
      assert.equal(await page.locator('.row.focused #pin-1').count(), 1);
      await page.keyboard.press('ArrowRight');
      assert.equal(await page.locator('#step-2').getAttribute('aria-current'), 'step');
      await page.keyboard.press('2');
      assert.equal(await page.locator('#preview .strip code').innerText(), 'store/src/pricing.rs');
      assert.match(await page.locator('#preview .scope').innerText(), /app, store/);
      await page.keyboard.press('c');
      assert.equal(await page.evaluate(() => window.copied), apply(fixes[1]));
      await page.keyboard.press('d');
      assert.equal(await page.locator('.pair .patch:visible').count(), 2);
      await page.keyboard.press('c');
      assert.match(await page.locator('#notice').innerText(), /beside the fix/);
      assert.equal(await page.locator('.matrix tr:not(.matches-row)').count(), 9);
      assert(await page.locator('.matrix .matches').isVisible());
      assert.match(await page.locator('.matrix').innerText(), /Compiler/);
      await page.locator('.matrix .matches').click();
      assert.equal(await page.locator('.matrix tr.same[hidden]').count(), 0);
      await page.locator('.matrix .matches').click();
      assert.match(await page.locator('.matrix').innerText(), /API impact/);
      const positions = await page
        .locator('.side')
        .evaluateAll((nodes) => nodes.map((n) => n.getBoundingClientRect().x));
      assert.equal(positions[0] !== positions[1], width > 820);
      await page.getByLabel('Second fix').selectOption({ index: 2 });
      assert.equal(await page.locator('.side .apply code').last().innerText(), apply(fixes[2]));
      await fits(page);
      await page.keyboard.press('Escape');
      assert.equal(await page.locator('#preview .apply code').innerText(), apply(fixes[1]));
      await page.keyboard.press('?');
      assert(await page.locator('#help').isVisible());
      await page.keyboard.press('Escape');
      assert(await page.locator('#help').isHidden());
      await page.locator('.evidence summary').first().click();
      await fits(page);
      await page.close();
    }

    // Displaying an odd diagnostic is safe. Turning invisible controls
    // into an executable clipboard command or a manual copy must fail.
    const hidden = await open(960, {
      ...report, selection: { ...report.selection, manifest_suffix: '\nunexpected second line' },
      cases: [{ ...example, fixes: [{ ...fixes[0], patch: fixes[0].patch + '\u202e' }] }], other: [],
    });
    await hidden.evaluate(() =>
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: (s) => (window.copied = s) } }),
    );
    for (const selector of ['.apply .copy', '#preview .strip .copy']) {
      await hidden.locator(selector).click();
      assert.match(await hidden.locator('#notice').textContent(), /hidden control characters/);
      assert.equal(await hidden.evaluate(() => window.copied), undefined);
      assert.equal(await hidden.locator('textarea').count(), 0);
    }
    await hidden.close();

    // Include repeated spans, untrusted text, a partial fix and a failed fix.
    const text = '</script><img src=x onerror=alert(1)>💡'.repeat(6);
    const pin = {
      ...example.pins[0],
      text: '🙂test ' + text,
      col: 2,
      end_col: 6,
      primary: true,
      context: [],
    };
    const failed = {
      ...example,
      pins: [pin, { ...pin, primary: false, label: text }],
      lens: null,
      guidance: 'Requires a design change',
      title: text,
      fixes: ['partial', 'rejected'].map((check) => ({ ...fixes[0], check, error: 'new error ' + text })),
    };
    const variations = { ...report, cases: [example, failed], other: [] };
    const page = await open(320, variations);
    await page.locator('.option').nth(1).click();
    await page.getByText('Next →', { exact: true }).click();
    assert.equal(await page.evaluate(() => document.activeElement.tagName), 'SELECT');
    assert.equal(await page.locator('.title').textContent(), text);
    assert.equal(await page.locator('img').count(), 0);
    assert.equal(await page.locator('mark').first().textContent(), 'test');
    assert.equal(await page.locator('.apply').count(), 0);
    assert.match(await page.locator('.empty').innerText(), /Requires a design change/);
    await page.locator('.changes > details > summary').click();
    for (const s of await page.locator('details details summary').all()) await s.click();
    assert.match(await page.locator('.changes').innerText(), /new error/);
    await fits(page);
    await page.getByText('← Previous').click();
    assert.equal(await page.locator('.apply code').innerText(), apply(fixes[1]));
    await page.close();
    const auditCase = {
      ...example,
      kind: 'audit',
      category: 'public',
      fixes: [{ ...fixes[0], number: null, patch: '', edits: [] }],
    };
    const audit = await open(1100, { ...report, cases: [auditCase], other: [], audit: true });
    assert.match(await audit.locator('.changes').innerText(), /Public API decision/);
    assert.equal(await audit.locator('.patch,.apply').count(), 0);
    await audit.close();
    const builds = await open(390, {
      ...report, audit: true, other: [],
      cases: [{
        ...auditCase, impact: 'low', impact_reason: 'This function has an empty body.',
        matrix_evidence: [
          {configuration: 'm1', result: 'compiled', review_id: 'r1', tests: 'Tests not requested'},
          {configuration: 'm2', result: 'unconfirmed', reason: 'Probe absent'},
        ],
        fixes: [{...fixes[0], number: null, review_id: 'r1', edits: [], tier: 'blocked',
          permission: 'review-only', configuration: 'm1', advisory: 'Comparison only'}],
      }],
      matrix: {partial: true, omitted_count: 0, rows: [
        {name:'m1', status:'complete', reason:'Defaults', command:'cargo borrowmap audit'},
        {name:'m2', status:'complete', reason:'Feature', command:'cargo borrowmap audit -F backend'},
        {name:'m3', status:'failed', reason:'Unavailable', command:'cargo borrowmap audit -F extra',
          problem:'<img src=x onerror=alert(1)>'},
      ]},
    });
    await builds.getByText('Evidence by build').click();
    const evidence = await builds.locator('.changes').innerText();
    assert.match(evidence, /empty body/);
    assert.match(evidence, /m1 · compiled · r1 · Tests not requested/);
    assert.match(evidence, /m2 · unconfirmed · Probe absent/);
    assert.match(evidence, /m3 · failed/);
    assert.equal(await builds.locator('.changes img').count(), 0);
    assert.doesNotMatch(evidence, /borrowmap apply/);
    await fits(builds);
    await builds.close();
    const warning = {
      ...fixes[0],
      tier: 'blocked', number: null, review_id: 'r1', edits: [],
      advisory: 'The method this change bypasses is now unused.',
      new_warnings: [{ code: 'dead_code', file: 'src/lib.rs', line: 42, message: 'method is never used' }],
    };
    const caution = await open(390, { ...report, cases: [{ ...example, fixes: [warning] }], other: [] });
    assert.match(await caution.locator('#preview').innerText(), /bypasses is now unused/);
    assert.match(await caution.locator('.option .proof .warning').innerText(), /Compiler warning/);
    await caution.getByText('Newly reported warnings (1)', { exact: true }).click();
    assert.match(await caution.locator('#preview').innerText(), /src\/lib.rs:42/);
    assert.equal(await caution.locator('.apply').count(), 0);
    assert.match(await caution.locator('#preview').innerText(), /show r1/);
    await fits(caution);
    await caution.close();
    const candidate = {
      ...fixes[0],
      number: null, permission: 'review-only', tests_verdict: 'new-failure', tests_label: '1 new test failure',
      tests: {
        before: '1 passed',
        after: '1 failed',
        new_failures: 1,
        after_failures: ['store::test_price'],
      },
    };
    // A broken compiler baseline is common. Keep the separate reason the
    // tests could not run visible even if no candidate can be previewed.
    const unavailable = await open(390, { ...report, ok: false,
      tests: {scope: 'selected', summary: 'No results', incomplete: true,
        unsuccessful: true, errors: ['could not compile integration test fees']},
      cases: [failed], other: [] });
    assert.match(await unavailable.locator('#coverage').innerText(), /Baseline tests incomplete/);
    assert(await unavailable.locator('#coverage .reason').isVisible());
    assert.match(await unavailable.locator('#coverage .reason').innerText(), /integration test fees/);
    await fits(unavailable);
    await unavailable.close();
    const changed = await open(390, { ...report, cases: [{ ...example, fixes: [candidate] }], other: [] });
    assert.match(await changed.locator('.proof').innerText(), /new test failure/);
    assert.match(await changed.locator('#preview').innerText(), /Review only/);
    assert.equal(await changed.locator('.apply').count(), 0);
    await changed.locator('.test-result summary').first().click();
    assert.match(await changed.locator('.test-result').innerText(), /store::test_price/);
    await changed.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: null }));
    await changed.locator('.source .copy').first().click();
    assert.equal(await changed.locator('textarea').inputValue(), 'app/src/report.rs:6:5');
    await fits(changed);
    await changed.close();
    for (const width of [1440, 900, 600])
      for (const theme of ['light', 'dark']) {
        const library = {
          ...pin,
          file: '/rustc/version/library/core/src/option.rs',
          text: '',
          primary: false,
          label: 'defined here',
        };
        const ok = { ...fixes[0], tests_verdict: 'after-only', tests_label: 'app tested only after the edit', tests: { before: '0 tests', after: '1 passed', passed: 1, new_failures: 0,
          edited: ['app'], before_skipped: ['app'], edited_tested_after_only: ['app'] } };
        const many = {
          ...example,
          pins: [...example.pins, library],
          fixes: [
            { ...candidate, tier: 'blocked' },
            { ...fixes[1], number: 10 },
            ok,
            { ...fixes[1], number: null, check: 'rejected', error: ' '.repeat(350) + '^^^^' },
          ],
        };
        const mixed = await open(
          width,
          {
            ...report,
            git: { head: 'abc1234', dirty: true },
            timestamp: report.timestamp - 3600,
            cases: [many],
            other: [{ ...example, kind: 'other', code: 'E0308', fixes: [], lens: null }],
          },
          theme,
        );
        assert.match(await mixed.locator('#revision').innerText(), /abc1234 \*/);
        assert(await mixed.locator('#snapshot.old').isVisible());
        assert.equal(await mixed.locator('.option[aria-pressed=true] .rank').innerText(), '#1');
        assert.match(await mixed.locator('.option[aria-pressed=true] .proof .warning').innerText(), /app tested only after the edit/);
        const rankLines = await mixed
          .locator('.rank')
          .filter({ hasText: /^#10$/ })
          .evaluate((el) => {
            const r = document.createRange();
            r.selectNodeContents(el);
            return r.getClientRects().length;
          });
        assert.equal(rankLines, 1);
        const stdlib = mixed.locator('.source').last();
        assert.match(await stdlib.innerText(), /External source unavailable/);
        assert.equal(await stdlib.locator('.copy').count(), 0);
        await mixed.locator('.changes > details > summary').click();
        await mixed.locator('.changes details details summary').click();
        assert(
          await mixed
            .locator('pre.reason')
            .evaluate((el) => getComputedStyle(el).whiteSpace === 'pre' && el.scrollWidth > el.clientWidth),
        );
        await mixed.locator('.option').last().click();
        assert.equal(await mixed.locator('.apply').count(), 0);
        await mixed.keyboard.press('1');
        assert.equal(await mixed.locator('.apply code').innerText(), apply(ok));
        await mixed.keyboard.press('j');
        assert.match(await mixed.locator('.empty').innerText(), /Fix this compiler error first/);
        await mixed.keyboard.press('k');
        assert.equal(await mixed.locator('.badge').textContent(), 'E0502');
        await fits(mixed);
        await mixed.close();
      }
    if (!process.argv[2]) {
      const large = largeReport();
      for (const width of [1440, 900, 600]) {
        for (const mode of ['light', 'dark']) {
          const page = await open(width, large, mode, true);
          for (let i = 0; i < 3; i++) {
            await fits(page);
            await page.keyboard.press('j');
          }
          await page.close();
        }
      }
      console.log('2,500 lines, three errors, setContent through first layout (ms)', loadTimes);
      if (process.env.BORROWMAP_PERF) assert(Math.max(...loadTimes) < 250);
    }
    for (const width of [320, 960, 1440]) {
      const cases = Array.from({length: 20}, (_, i) => ({
        ...example,
        package: i < 10 ? 'store' : 'orders',
        code: i % 2 ? 'E0382' : 'E0502',
        title: 'Entry ' + (i + 1),
        guidance: i === 17 ? 'Review r1 manually. Check the behavior expected by new_contract.' : null,
        fixes: i === 17 ? [{ ...candidate, review_id: 'r1', tier: 'blocked',
          tests: { ...candidate.tests, new_failure_details: [
            {name: 'new_contract',kind: 'doc',package: 'orders',file: 'lib.rs'}],
            existing_failure_details: [{name:'prior',kind:'unit',package:'orders',file:'lib.rs'}] } }]
          : [{ ...fixes[0], number: i + 1 }],
      }));
      const grid = await open(width, { ...report, cases, other: [] });
      await fits(grid);
      assert.equal(await grid.locator('.result').count(), 20);
      await grid.getByLabel('All packages').selectOption('orders');
      await grid.getByLabel('All errors').selectOption('E0382');
      assert.equal(await grid.locator('.result').count(), 5);
      await grid.getByLabel('All statuses').selectOption('failed');
      assert.equal(await grid.locator('.title').textContent(), 'Entry 18');
      assert.match(await grid.locator('.failed').innerText(), /new_contract/);
      assert.match(await grid.locator('.guidance').innerText(), /Review r1 manually/);
      assert.match(await grid.locator('.test-result summary').first().innerText(), /Already failing/);
      assert.match(await grid.locator('.inspect code').innerText(), /show r1 --report/);
      assert.equal(await grid.locator('.apply').count(), 0);
      await grid.keyboard.press('/');
      await grid.keyboard.type('missing');
      assert.match(await grid.locator('#case').innerText(), /No findings/);
      await grid.getByRole('button', {name:'Clear filters'}).click();
      const inSelector = () => grid.locator('#switcher select').evaluate((node) => node === document.activeElement);
      assert(await inSelector(), 'Clearing the last filter must restore keyboard navigation');
      await grid.keyboard.press('/');
      await grid.keyboard.type('new_contract');
      await grid.keyboard.press('Enter');
      assert(await inSelector());
      assert.equal(await grid.locator('.result').count(), 1);
      assert.equal(await grid.locator('.title').textContent(), 'Entry 18');
      await grid.keyboard.press('/');
      await grid.keyboard.press('Escape');
      assert(await inSelector());
      assert.equal(await grid.locator('.result').count(), 20);
      assert.equal(await grid.locator('.title').textContent(), 'Entry 18');
      await grid.keyboard.press('g');
      await grid.keyboard.type('12');
      await grid.keyboard.press('Enter');
      assert.equal(await grid.locator('.option .rank').textContent(), '#12');
      await grid.locator('.results summary').click();
      await fits(grid);
      await grid.locator('.result').nth(14).click();
      assert.equal(await grid.locator('.title').textContent(), 'Entry 15');
      await grid.getByRole('button', {name:'Go to fix'}).click();
      await grid.locator('#jump').fill('r1');
      await grid.locator('#find').click();
      assert.equal(await grid.locator('.rank').innerText(), 'r1');
      await grid.keyboard.press('k');
      assert.equal(await grid.locator('.rank').innerText(), '#17');
      await grid.close();
    }
    if (!process.argv[2]) {
      // Exercise the first-run report with the actual compiler and the tutorial program.
      const greeting = fs.mkdtempSync(path.join(os.tmpdir(), 'borrowmap-greeting-'));
      try {
        fs.mkdirSync(path.join(greeting, 'src'));
        fs.writeFileSync(path.join(greeting, 'Cargo.toml'),
          '[workspace]\n[package]\nname="greeting"\nversion="0.1.0"\nedition="2021"\n');
        fs.writeFileSync(path.join(greeting, 'src/main.rs'), [
          'fn log_name(name: String) {', '    println!("logging: {name}");', '}', '',
          'fn main() {', '    let user = String::from("Ada");', '    log_name(user);',
          '    println!("done: {user}");', '}', '',
        ].join('\n'));
        const proc = spawnSync('cargo', ['run', '--quiet', '--offline', '--locked', '--',
          '--manifest-path', path.join(greeting, 'Cargo.toml'), '--offline', '--json'],
          { cwd, encoding:'utf8', timeout:120_000 });
        assert.equal(proc.status, 1, proc.stderr);
        const data = JSON.parse(proc.stdout);
        const page = await open(1366, data);
        assert.equal(await page.locator('.source .row:visible').count(), 9);
        assert.match(await page.locator('.cause').innerText(), /log_name takes ownership of user on line 7/);
        assert.match(await page.locator('.scope').innerText(), /Tests not requested/);
        assert(await page.locator('.apply .copy').evaluate(b => b.getBoundingClientRect().bottom <= innerHeight));
        await page.locator('.step').last().click();
        assert.equal(await page.locator('mark.selected').textContent(), 'String');
        await page.keyboard.press('3');
        assert.equal(await page.locator('.reorder').innerText(), 'Runs println!("done: {user}") before log_name(user)');
        await page.close();
      } finally {
        fs.rmSync(greeting, { recursive: true, force: true });
      }
      const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'borrowmap history-'));
      try {
        const dir = path.join(temp, 'project');
        fs.cpSync(path.join(cwd, 'fixtures', 'store-workspace'), dir, {
          recursive: true, filter: (f) => path.basename(f) !== 'target',
        });
        const run = (status, ...args) => {
          const proc = spawnSync('cargo', ['run', '--quiet', '--offline', '--locked', '--',
            '--manifest-path', path.join(dir,'Cargo.toml'), ...args], {
            cwd, encoding:'utf8', env: { ...process.env, XDG_STATE_HOME:path.join(temp,'state') }, timeout:120_000,
          });
          assert.equal(proc.status, status, proc.stderr);
        };
        run(1, '--offline', '--verify-tests', '-p', 'app');
        const exportReport = () => {
          assert.equal(fs.existsSync(path.join(dir, 'target/borrowmap/index.html')), false);
          run(0, 'report', '--html');
        };
        exportReport();
        const page = await browser.newPage({offline:true,colorScheme:'light',viewport:{width:980,height:850}});
        page.setDefaultTimeout(3000);
        page.on('pageerror', (e) => errors.push(e.message));
        const file = path.join(dir,'target/borrowmap/index.html');
        let url = require('node:url').pathToFileURL(file).href;
        if (process.env.BORROWMAP_MEMORY_REPORT) {
          // Managed Chromium installations can prohibit file: navigation.
          // Route only the report document. No network or local server.
          url = 'http://borrowmap.test/index.html';
          await page.route(url, route => route.fulfill({ path: file, contentType: 'text/html' }));
        }
        page.on('request', (req) => {
          if (!req.isNavigationRequest() || req.url().split('#')[0] !== url) errors.push(req.url());
        });
        await page.addInitScript(() => Object.defineProperty(navigator, 'clipboard', {
          value: { writeText: async (s) => { window.copied = s; } },
        }));
        await page.goto(url);
        const snapshot = await page.locator('#report').evaluate((el) => JSON.parse(el.textContent));
        assert.equal(snapshot.inputs, undefined);
        assert.equal(snapshot.member_manifests, undefined);
        assert.equal(snapshot.workspace, 'project');
        await page.locator('.option').nth(1).click();
        await page.locator('#step-1').click();
        await page.locator('#theme').click();
        await page.locator('#compare').click();
        assert.match(page.url(), /fix=2/);
        await page.reload();
        assert.equal(await page.locator('html').getAttribute('data-mode'),'dark');
        assert.equal(await page.locator('#comparison .side:visible').count(),2);
        await page.keyboard.press('Escape');
        assert.equal(await page.locator('.option[aria-pressed=true] .rank').textContent(),'#2');
        assert.equal(await page.locator('#step-1').getAttribute('aria-current'),'step');
        await page.locator('.option').last().click();
        assert.match(await page.locator('.inspect').textContent(),/show r1 --report/);
        await page.reload();
        assert.equal(await page.locator('.option[aria-pressed=true] .rank').textContent(),'r1');
        run(0, 'apply', '1', '--report', snapshot.report_id);
        exportReport();
        await page.reload();
        assert.match(await page.locator('#history').textContent(), /Applied #1/);
        assert.equal(await page.locator('.apply,.inspect').count(),0);
        await page.keyboard.press('1');
        await page.keyboard.press('c');
        assert.equal(await page.evaluate(() => window.copied), undefined);
        await page.locator('#history .copy').click();
        assert.equal(await page.evaluate(() => window.copied),
          'cargo borrowmap undo --report ' + snapshot.report_id + snapshot.selection.manifest_suffix);
        run(0, 'undo', '--report', snapshot.report_id);
        exportReport();
        await page.reload();
        assert.match(await page.locator('#history').textContent(), /Undid #1/);
        assert.equal(await page.locator('.apply,.inspect,#history .copy').count(), 0);
        run(1, '--offline');
        exportReport();
        await page.reload();
        assert.equal(await page.locator('#history').isVisible(),false);
        assert.equal(await page.locator('.option[aria-pressed=true] .rank').textContent(),'#1');
        assert(!page.url().includes(snapshot.report_id));
        await fits(page);
        await page.close();
      } finally {
        fs.rmSync(temp,{recursive:true,force:true});
      }
    }

    const multiAudit = await open(900, { ...report, cases: [auditCase, auditCase], other: [], audit: true });
    assert.equal(await multiAudit.locator('#switcher select').getAttribute('aria-label'), 'Select audit finding');
    await multiAudit.close();
    const empty = await open(640, { ...report, cases: [], other: [], ok: true });
    assert.match(await empty.locator('h1').innerText(), /No ownership errors/);
    await empty.close();
    assert.deepEqual(errors, []);
    console.log(
      'Offline report passed on eight widths, both themes, keyboard, clipboard, diagnostics and untrusted input.',
    );
  } finally {
    await browser.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
