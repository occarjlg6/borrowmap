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
    assert.match(full, /Trade-off\s+Verification/);
    assert.match(full, /rustc ok/);
    assert(full.indexOf('E0502') < full.indexOf('Trade-off'));
    assert.match(full, /cargo borrowmap apply 1/);
    const html = fs.readFileSync(path.join(dir, 'target', 'borrowmap', 'index.html'), 'utf8');
    const short = check('--format', 'short').trim().split(/\r?\n/);
    assert.equal(short.length, 1);
    assert.match(short[0], /^app\/src\/report\.rs:6:5: E0502 .+cargo borrowmap apply 1 --report [a-f0-9]{16}$/);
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
    rust[9] = 'pub fn log(s:String){drop(s); println!("{s}");}';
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
  const apply = (f) => 'cargo borrowmap apply ' + f.number + ' --report ' + report.report_id;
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
      assert.equal(await page.locator('.option[aria-pressed=true] .rank').textContent(), String(fixes[0].number));
      assert((await page.locator('#preview .insert').count()) > 0);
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
      await page.locator('#preview .strip .copy').click();
      assert.equal(await page.evaluate(() => window.copied), fixes[0].patch);
      await page.locator('.source .copy').first().click();
      assert.equal(await page.evaluate(() => window.copied), 'app/src/report.rs:6:5');
      assert.equal(await page.locator('#switcher').isHidden(), true);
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
      assert.equal(await page.locator('.matrix tr').count(), 9);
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
    const candidate = {
      ...fixes[0],
      number: null,
      tests: {
        before: '1 passed',
        after: '1 failed',
        new_failures: 1,
        after_failures: ['store::test_price'],
      },
    };
    const changed = await open(390, { ...report, cases: [{ ...example, fixes: [candidate] }], other: [] });
    assert.match(await changed.locator('.proof').innerText(), /new test failure/);
    assert.match(await changed.locator('#preview').innerText(), /Review only/);
    assert.equal(await changed.locator('.apply').count(), 0);
    await changed.locator('.test-result summary').click();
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
        const ok = { ...fixes[0], tests: { before: '0 tests', after: '1 passed', passed: 1, new_failures: 0 } };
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
        assert.equal(await mixed.locator('.option[aria-pressed=true] .rank').innerText(), '1');
        assert.match(await mixed.locator('.option[aria-pressed=true] .proof').innerText(), /Tests passed/);
        const rankLines = await mixed
          .locator('.rank')
          .filter({ hasText: /^10$/ })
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
