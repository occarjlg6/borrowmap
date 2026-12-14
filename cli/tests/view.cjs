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
    assert.match(full, /Cost\s+Proof/);
    assert.match(full, /rustc ok/);
    assert(full.indexOf('E0502') < full.indexOf('Cost'));
    assert.match(full, /cargo borrowmap apply 1/);
    const html = fs.readFileSync(path.join(dir, 'target', 'borrowmap', 'index.html'), 'utf8');
    const short = check('--format', 'short').trim().split(/\r?\n/);
    assert.equal(short.length, 1);
    assert.match(short[0], /^app\/src\/report\.rs:6:5: E0502 .+cargo borrowmap apply 1$/);
    return html;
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
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH, headless: true });
  const errors = [];
  try {
    async function open(width, data = null, mode = 'light') {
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
      await page.setContent(payload);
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
    for (const width of [320, 390, 768, 1100, 1440, 1920]) {
      const mode = width === 1440 ? 'dark' : 'light';
      const page = await open(width, null, mode);
      await fits(page);
      assert.equal(await page.locator('html').getAttribute('data-mode'), mode);
      assert.equal(await page.locator('.badge').textContent(), 'E0502');
      assert.equal(await page.locator('.source').count(), 2);
      assert.equal(await page.locator('.annotation').count(), example.pins.length);
      assert.match(await page.locator('.evidence').innerText(), /pricing\.rs:10:\d+/);
      assert.equal(await page.locator('.option').count(), fixes.length);
      assert.equal(
        await page.locator('.option[aria-pressed=true] .rank').textContent(),
        String(fixes[0].number),
      );
      assert((await page.locator('#preview .insert').count()) > 0);
      await page.locator('.option').first().focus();
      await page.keyboard.press('ArrowDown');
      assert.equal(await page.locator('.apply code').innerText(), 'cargo borrowmap apply ' + fixes[1].number);
      await page.locator('.option').first().click();
      await page.locator('#theme').click();
      assert.notEqual(await page.locator('html').getAttribute('data-mode'), mode);
      await page.evaluate(() =>
        Object.defineProperty(navigator, 'clipboard', { value: { writeText: (t) => (window.copied = t) } }),
      );
      await page.locator('.apply .copy').click();
      assert.equal(await page.evaluate(() => window.copied), 'cargo borrowmap apply ' + fixes[0].number);
      await page.locator('#preview .strip .copy').click();
      assert.equal(await page.evaluate(() => window.copied), fixes[0].patch);
      await page.locator('.source .copy').first().click();
      assert.equal(await page.evaluate(() => window.copied), 'app/src/report.rs:6:5');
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
    await page.getByText('Next →').click();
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
    assert.equal(await page.locator('.apply code').innerText(), 'cargo borrowmap apply ' + fixes[1].number);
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
    const empty = await open(640, { ...report, cases: [], other: [], ok: true });
    assert.match(await empty.locator('h1').innerText(), /No ownership errors/);
    await empty.close();
    assert.deepEqual(errors, []);
    console.log(
      'Offline report passed on six widths, both themes, keyboard, clipboard, diagnostics and untrusted input.',
    );
  } finally {
    await browser.close();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
