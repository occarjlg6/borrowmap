// Bundle only the shared report templates and the existing Lezer Rust grammar.
const fs = require('node:fs');
const { buildSync } = require('esbuild');
process.chdir(__dirname);

const result = buildSync({
  entryPoints: ['extension.cjs'],
  platform: 'node',
  target: 'node18',
  external: ['vscode'],
  define: { BORROWMAP_VIEW: JSON.stringify(fs.readFileSync('../cli/web/view.js', 'utf8')) },
  bundle: true,
  minify: true,
  metafile: true,
  outfile: 'dist/extension.cjs',
  loader: { '.html': 'text', '.css': 'text' },
});
const names = new Set(Object.keys(result.metafile.inputs).flatMap((p) => p.match(/@lezer\/[^/]+/g) || []));
const notices = [...names]
  .sort()
  .map((name) => name + '\n' + fs.readFileSync('../../../node_modules/' + name + '/LICENSE', 'utf8'));
fs.writeFileSync('dist/NOTICE.txt', notices.join('\n\n'));
