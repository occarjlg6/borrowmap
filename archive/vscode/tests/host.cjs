// Run through --extensionDevelopmentPath and --extensionTestsPath as documented.
const assert = require('node:assert/strict');
const vs = require('vscode');
exports.run = async function run() {
  const ext = vs.extensions.getExtension('iamjose.borrowmap');
  assert.ok(ext);
  const root = vs.workspace.workspaceFolders[0].uri;
  const uri = vs.Uri.joinPath(root, 'app/src/report.rs');
  const lib = vs.Uri.joinPath(root, 'store/src/pricing.rs');
  const doc = await vs.workspace.openTextDocument(uri);
  await vs.window.showTextDocument(doc);
  await ext.activate();
  for (const name of ['open', 'explain', 'compare', 'undo'])
    assert.ok((await vs.commands.getCommands()).includes('borrowmap.' + name));
  const diagnostics = vs.languages.createDiagnosticCollection('rustc');
  const range = new vs.Range(5, 4, 5, 11);
  const d = new vs.Diagnostic(range, 'Cannot borrow catalog as mutable', vs.DiagnosticSeverity.Error);
  d.code = 'E0502';
  diagnostics.set(uri, [d]);
  const actions = await vs.commands.executeCommand('vscode.executeCodeActionProvider', uri, range);
  const ours = actions.map((a) => a.command?.command).filter((c) => c?.startsWith('borrowmap.'));
  assert.deepEqual(ours, ['borrowmap.explain', 'borrowmap.compare']);
  diagnostics.dispose();
  const provider = vs.languages.registerDefinitionProvider(
    { language: 'rust', scheme: 'file' },
    {
      provideDefinition: () => new vs.Location(lib, new vs.Position(9, 8)),
    },
  );
  const hovers = await vs.commands.executeCommand('vscode.executeHoverProvider', uri, new vs.Position(4, 27));
  assert.ok(
    hovers.some((h) => h.contents.some((c) => c.value?.replaceAll('&nbsp;', ' ').includes('catalog, sku'))),
    JSON.stringify(hovers),
  );
  provider.dispose();
  assert.ok(!vs.window.tabGroups.all.flatMap((g) => g.tabs).some((tab) => tab.label === 'BorrowMap'));
  console.log('BorrowMap host checks passed');
};
