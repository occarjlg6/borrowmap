// Feed diagnostics from a Rust checkout to the same reader as cargo borrowmap.
// No rustc test program is linked or run. This samples stable-compatible
// diagnostics, not the compiler's own compiletest harness or its expectations.
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve, join, relative } from 'node:path';
import { spawnSync, execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const [path, ...versions] = process.argv.slice(2);
if (!path) throw new Error('node tests/rustc-ui.mjs /path/to/rust stable beta');
const root = resolve(path);
const work = mkdtempSync(join(tmpdir(), 'borrowmap-suite-'));
try {
  for (const version of versions.length ? versions : ['stable']) {
    const rustc = execFileSync('rustup', ['which', '--toolchain', version, 'rustc'], {
      encoding: 'utf8',
    }).trim();
    console.log(execFileSync(rustc, ['-V'], { encoding: 'utf8' }).trim());
    const suite = [];
    let inputs = 0;
    for (const group of ['borrowck', 'nll']) {
      const dir = join(root, 'tests/ui', group);
      for (const file of readdirSync(dir, { recursive: true }).sort()) {
        if (!file.endsWith('.rs') || file.split('/').includes('auxiliary')) continue;
        const src = readFileSync(join(dir, file), 'utf8');
        const edition = src.match(/edition:\s*(20\d\d)/)?.[1] || '2015';
        const res = spawnSync(
          rustc,
          [
            '--crate-name',
            'sample',
            '--edition',
            edition,
            '--emit',
            'metadata',
            '--error-format=json',
            '--out-dir',
            work,
            relative(root, join(dir, file)),
          ],
          { cwd: root, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024, timeout: 15000 },
        );
        if (res.error || res.signal) throw res.error || new Error(res.signal);
        inputs++;
        for (const line of res.stderr.split('\n').filter(Boolean)) {
          const message = JSON.parse(line);
          if (message.level === 'error' && message.spans?.length) suite.push(message);
        }
      }
    }
    const input = join(work, 'diagnostics.json');
    writeFileSync(input, JSON.stringify(suite));
    console.log(inputs, 'programs,', suite.length, 'errors with spans');
    execFileSync(
      'cargo',
      ['test', '--offline', '--locked', '--test', 'reader', 'rustc_suite', '--', '--ignored', '--nocapture'],
      {
        cwd: fileURLToPath(new URL('../', import.meta.url)),
        stdio: 'inherit',
        env: { ...process.env, BORROWMAP_DIAGNOSTICS: input, BORROWMAP_SOURCE: root },
      },
    );
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
