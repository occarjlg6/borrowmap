// Run against freshly generated artifacts. No development server is needed.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

async function test(browser, directory) {
  const page = await browser.newPage({ offline: true, colorScheme: 'light', viewport: { width: 1440, height: 900 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', e => { if (e.type() === 'error') errors.push(e.text()); });
  page.on('request', r => { if (/^https?:/.test(r.url())) errors.push(r.url()); });
  const doc = fs.readFileSync(path.join(directory, 'BorrowMap-Handbook.html'), 'utf8');
  await page.setContent(doc);
  const query = s => page.locator(s);
  const frame = page.frameLocator('iframe');
  const projects = await query('.launch').evaluateAll(buttons => buttons.map(b => b.dataset.report));
  assert.equal(new Set(projects).size, 44);
  assert.equal(projects.length, 44);
  assert(await page.evaluate(() => Array.from(document.querySelectorAll('a[href^="#"]')).every(
    a => document.getElementById(a.hash.slice(1)),
  )));
  const samples = await query('#data').evaluate(el => JSON.parse(el.textContent).reports);
  assert.doesNotMatch(JSON.stringify(samples), /"report_id"|"inputs"|\/(?:home|workspace|tmp|Users)\//);
  // Check that every current family has at least one selectable example.
  const source = fs.readFileSync(path.resolve(__dirname, '../../cli/src/lab/rank.rs'), 'utf8');
  const variants = /enum CandidateKind \{([^}]+)\}/.exec(source)[1].match(/\b[A-Z]\w*(?=,)/g);
  const observed = Object.values(samples).flatMap(r => r.cases)
    .flatMap(c => c.fixes).filter(f => f.number).map(f => f.kind);
  assert.deepEqual(new Set(observed), new Set([...variants, 'Combined']));
  for (const [name, lint] of [['document', 'dead_code'], ['snapshot', 'unused_assignments']]) {
    const example = samples[name].cases[0].fixes.find((f) => f.review_id === 'r1');
    assert(!example.number && example.advisory.includes(lint));
  }
  assert(samples.hits.cases[0].fixes.some((f) => f.kind === 'Field' && f.number === 3));
  assert.equal(samples.backends.matrix.completed, 2);
  assert(samples.backends.cases.every(c => c.fixes.every(f => f.permission === 'review-only')));
  const downloads = await query('#data').evaluate(el => JSON.parse(el.textContent).downloads);
  assert.deepEqual(Object.keys(downloads).sort(), ['borrowmap-practice', ...projects].sort());
  for (const [name, encoded] of Object.entries(downloads)) {
    assert.equal(Buffer.from(encoded, 'base64').readUInt32LE(0), 0x04034b50);
    assert.equal(await query('[data-zip="' + name + '"]').count(), 1);
  }
  // Sample real downloads without hitting the browser's rapid-download limit.
  for (const project of ['borrowmap-practice', 'greeting', 'stockroom']) {
    const next = page.waitForEvent('download');
    await query('[data-zip="' + project + '"]').click();
    const download = await next;
    assert.equal(download.suggestedFilename(), project + '.zip');
    const data = fs.readFileSync(await download.path());
    assert.deepEqual(data, Buffer.from(downloads[project], 'base64'));
    if (project === 'borrowmap-practice') assert.deepEqual(data, fs.readFileSync(path.join(directory, project + '.zip')));
  }
  await query('.wordmark').click();
  for (const [i, first] of ['logging', 'logging', 'done'].entries()) {
    await query('.pick button').nth(i).click();
    const output = await query('.observation:visible .result pre').textContent();
    assert(output.startsWith(first));
  }
  await query('.labfoot button').click();
  const waitForWorkspace = async name => {
    await frame.locator('#workspace').getByText(name, { exact: true }).waitFor();
  };
  await waitForWorkspace('greeting');
  assert.equal(await frame.locator('.option[aria-pressed=true] .rank').textContent(), '#3');
  await frame.locator('#compare').click();
  assert.equal(await frame.locator('#comparison .side').count(), 2);
  await page.keyboard.press('Escape');
  await frame.locator('#comparison').waitFor({ state: 'hidden' });
  assert(await query('#report').isVisible());
  await query('#close').click();
  assert(await query('.labfoot button').evaluate(el => el === document.activeElement));

  // Exercise all examples, including multiple errors and unnumbered choices.
  for (const name of projects) {
    await query('.launch[data-report="' + name + '"]').click();
    await waitForWorkspace(name);
    await frame.locator('#case .headline').waitFor();
    const text = await frame.locator('body').innerText();
    assert(!text.includes('cargo borrowmap apply '), name);
    if (name === 'greeting') assert.match(text, /cargo borrowmap show 1/);
    if (name === 'stockroom') assert.match(text, /stock\/src\/lib\.rs/);
    if (name === 'unresolved') assert.match(text, /No verified repair/);
    if (name === 'audit' || name === 'scores') {
      await frame.locator('#switcher select').selectOption({ index: 1 });
      assert.equal(await frame.locator('#switcher select').inputValue(), '1');
    }
    await query('#close').click();
  }
  for (const width of [1440, 1000, 768, 390, 320]) {
    await page.setViewportSize({ width, height: 810 });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'overflow at ' + width);
    if (width <= 880) await query('#menu').click();
    await query('#search').fill('E0499');
    assert((await query('#matches a').count()) >= 7);
    await query('#search').press('Enter');
    assert.equal(await page.evaluate(() => location.hash), '#check-two-runtime-indices');
    const y = await query('#check-two-runtime-indices').evaluate(el => el.getBoundingClientRect().top);
    assert(y > 55 && y < 120, 'scroll target under header');
    if (width <= 880) assert(!await query('aside').isVisible());
    else await query('#search').fill('');
  }
  await query('#scheme').click();
  await query('.launch[data-report="positions"]').click();
  await waitForWorkspace('positions');
  assert.equal(await frame.locator('html').getAttribute('data-mode'), 'dark');
  await query('#close').click();
  await page.keyboard.press('/');
  await query('#search').fill('get_disjoint_mut');
  assert.equal(await query('#matches a').first().getAttribute('href'), '#check-two-runtime-indices');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  assert(!await query('aside').isVisible());
  assert.deepEqual(errors, []);
  console.log('Offline handbook passed: 44 reports, 45 ZIPs, demo, comparison, search and five screen widths.');
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH, headless: true });
  try {
    await test(browser, process.argv[2]);
  } finally {
    await browser.close();
  }
})().catch(err => { console.error(err); process.exitCode = 1; });
