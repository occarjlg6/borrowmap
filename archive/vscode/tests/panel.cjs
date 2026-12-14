// Optional Linux acceptance test with a desktop extension host. It checks a
// disposable copy of the bundled Rust fixture with the local CLI. The webview
// uses a custom scheme and a nested frame, so dispatch its real DOM actions.
const { _electron } = require('playwright');
const assert = require('node:assert/strict');
const path = require('node:path');
const os = require('node:os');
const fs = require('node:fs');
const ext = path.resolve(__dirname, '..');

async function test(run) {
  const proj = path.join(run, 'fixture');
  const source = path.join(proj, 'app/src/report.rs');
  fs.cpSync(path.resolve(ext, '../cli/fixtures/store-workspace'), proj, {
    recursive: true,
    filter: (f) => path.basename(f) !== 'target',
  });
  const before = fs.readFileSync(source, 'utf8');
  fs.mkdirSync(path.join(run, 'user/User'), { recursive: true });
  fs.writeFileSync(
    path.join(run, 'user/User/settings.json'),
    JSON.stringify({
      'window.dialogStyle': 'custom',
      'telemetry.telemetryLevel': 'off',
      'extensions.autoCheckUpdates': false,
      'workbench.startupEditor': 'none',
      'extensions.ignoreRecommendations': true,
      'files.autoSave': 'off',
    }),
  );
  const app = await _electron.launch({
    executablePath: process.argv[2],
    env: {
      ...process.env,
      VSCODE_CLI: '1',
      PATH: path.resolve(ext, '../cli/target/debug') + path.delimiter + process.env.PATH,
    },
    args: [
      '--disable-gpu',
      '--disable-telemetry',
      '--disable-workspace-trust',
      '--disable-extensions',
      '--skip-welcome',
      '--skip-release-notes',
      '--ozone-platform=headless',
      '--user-data-dir=' + path.join(run, 'user'),
      '--extensions-dir=' + path.join(run, 'extensions'),
      '--extensionDevelopmentPath=' + ext,
      proj,
      source,
    ],
  });
  try {
    const page = await app.firstWindow();
    page.setDefaultTimeout(18000);
    await page.locator('.monaco-workbench').waitFor();
    await page.getByText('Rust', { exact: true }).first().waitFor();
    await page.keyboard.press('Control+g');
    await page.locator('.quick-input-widget input').first().waitFor();
    await page.keyboard.type('6');
    await page.keyboard.press('Enter');
    await page.getByText('Ln 6, Col 1').first().waitFor();
    await page.keyboard.press('F1');
    await page.locator('.quick-input-widget input').first().waitFor();
    await page.keyboard.type('BorrowMap: Compare Fixes');
    await page.getByText('BorrowMap: Compare Fixes', { exact: true }).first().waitFor();
    await page.keyboard.press('Enter');
    await page.getByText('Check, compare and test').first().click();
    for (let i = 0; i < 120 && !page.frames().some((f) => f.url().includes('fake.html')); i++)
      await page.waitForTimeout(500);
    const view = page.frames().find((f) => f.url().includes('fake.html'));
    assert.ok(view, 'Expected the BorrowMap webview');
    const press = (selector) => view.locator(selector).first().dispatchEvent('click');
    await view.locator('[data-action=apply]').first().waitFor({ state: 'attached' });
    assert.match(await view.locator('body').innerText(), /E0502/);
    await press('#map');
    await press('[data-step="1"]');
    await press('[data-open="1"]');
    await page.getByText('Ln 10, Col 8').first().waitFor();
    await press('#fixes');
    await press('[data-action=apply]');
    await page.getByText('Apply', { exact: true }).first().click();
    await view.locator('[data-action=undo]').waitFor({ state: 'attached' });
    assert.equal(fs.readFileSync(source, 'utf8'), before, 'Apply should leave the saved source untouched');
    await press('[data-action=undo]');
    await view.locator('[data-action=undo]').waitFor({ state: 'detached' });
    await page
      .getByText(/Edit restored/)
      .first()
      .waitFor();
    console.log('BorrowMap panel checks passed');
  } finally {
    await app.close();
  }
}
const run = fs.mkdtempSync(path.join(os.tmpdir(), 'borrowmap-editor-'));
test(run).finally(() => fs.rmSync(run, { recursive: true, force: true }));
