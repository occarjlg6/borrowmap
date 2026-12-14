// The workspace extension runs only in the trusted, desktop extension host.
// The webview gets no filesystem or command capability. Its messages select
// entries already present in the host's compiler report by id and index.
const vscode = require('vscode');
const { workspace, window, languages, commands, Uri, Range } = vscode;
const { execFile } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs/promises');
const { randomUUID } = require('node:crypto');
const {
  relevant,
  inside,
  sourcePath,
  column,
  patch,
  sources,
  html,
  reconcile,
  cloneEdit,
  markDrafts,
} = require('./core.cjs');
const template = require('../cli/web/index.html');
const style = require('../cli/web/style.css');

const rust = { scheme: 'file', language: 'rust' };
const relative = (root, file) => path.relative(root, file).split(path.sep).join('/');

async function provideHover(document, position, token) {
  const range = document.getWordRangeAtPosition(position);
  if (!range) return;
  const line = document.lineAt(position.line).text;
  if (!/^\s*(?:::<.*>)?\s*\(/.test(line.slice(range.end.character))) return;
  const name = document.getText(range);
  const defs = await commands.executeCommand('vscode.executeDefinitionProvider', document.uri, position);
  if (token.isCancellationRequested || defs?.length !== 1) return;
  const def = defs[0];
  const uri = def.targetUri || def.uri;
  if (uri.scheme !== 'file' || !uri.fsPath.endsWith('.rs')) return;
  const pos = (def.targetSelectionRange || def.targetRange || def.range).start;
  const source = await workspace.openTextDocument(uri);
  const start = source.lineAt(pos.line).range.start;
  const header = source.getText(new Range(start, source.positionAt(source.offsetAt(start) + 4096)));
  const args = sources(header, name);
  if (!args.length || token.isCancellationRequested) return;
  const hint = new vscode.MarkdownString('**Result may borrow from** ');
  hint.appendText(args.join(', '));
  return new vscode.Hover(hint, range);
}

function provideCodeActions(doc, range, ctx) {
  const diagnostics = ctx.diagnostics.filter(relevant);
  if (!diagnostics.length) return [];
  return [
    ['Explain this borrow', 'borrowmap.explain'],
    ['Compare fixes', 'borrowmap.compare'],
  ].map(([title, command]) => {
    const action = new vscode.CodeAction(title, vscode.CodeActionKind.QuickFix);
    action.diagnostics = diagnostics;
    action.command = { title, command, arguments: [doc.uri, diagnostics[0].range.start.line + 1] };
    return action;
  });
}

async function project(uri) {
  if (!workspace.isTrusted) throw new Error('BorrowMap requires a trusted workspace.');
  const folder =
    (uri && workspace.getWorkspaceFolder(uri)) ||
    (workspace.workspaceFolders?.length === 1
      ? workspace.workspaceFolders[0]
      : await window.showWorkspaceFolderPick({ placeHolder: 'Choose a Cargo workspace' }));
  if (!folder || folder.uri.scheme !== 'file') throw new Error('Open the Cargo workspace folder in VS Code.');
  let at = folder.uri.fsPath;
  const parts =
    uri && inside(at, uri.fsPath) ? path.relative(at, path.dirname(uri.fsPath)).split(path.sep) : [];
  for (let i = 0; i <= parts.length; i++) {
    const manifest = path.join(at, 'Cargo.toml');
    const info = await fs.lstat(manifest).catch(() => undefined);
    if (info?.isFile()) return at;
    if (i < parts.length) at = path.join(at, parts[i]);
  }
  throw new Error('Open the folder containing the workspace Cargo.toml.');
}

function readReport(root, args, candidate) {
  // Let the CLI wait for Cargo and clean up its scratch copies. Stopping only
  // the CLI would leave build scripts and tests running without a parent.
  return window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'BorrowMap', cancellable: false },
    (progress) =>
      new Promise((resolve, reject) => {
        const child = execFile(
          'cargo-borrowmap',
          args,
          { cwd: root, windowsHide: true, maxBuffer: 64 * 1024 * 1024 },
          (err, out, stderr) => {
            if (err)
              return reject(
                new Error(
                  err.code === 'ENOENT'
                    ? 'Install cargo-borrowmap on the extension host PATH.'
                    : stderr.trim().slice(-800) || err.message,
                ),
              );
            try {
              resolve(JSON.parse(out));
            } catch {
              reject(new Error('The local command did not return a BorrowMap JSON report.'));
            }
          },
        );
        child.stdin.on('error', () => {}); // early CLI refusal also arrives on stderr
        child.stdin.end(candidate ? JSON.stringify(candidate) : '');
        progress.report({
          message: args.includes('--metadata')
            ? 'Reading Cargo metadata…'
            : args.includes('--lab')
              ? 'Checking, testing and comparing edits…'
              : 'Checking workspace…',
        });
      }),
  );
}

async function unsaved(root, compare) {
  const dirty = workspace.textDocuments.filter(
    (d) =>
      d.uri.scheme === 'file' &&
      d.isDirty &&
      inside(root, d.fileName) &&
      /(?:\.rs|Cargo\.toml|Cargo\.lock)$/.test(d.fileName),
  );
  if (!dirty.length) return;
  if (!compare || dirty.some((d) => !d.fileName.endsWith('.rs'))) {
    throw new Error(
      'Save project changes before checking, or choose Compare Fixes to try Rust edits on a copy.',
    );
  }
  const edits = [];
  for (const d of dirty) {
    const file = relative(root, d.fileName);
    const before = await fs.readFile(await sourcePath(root, file), 'utf8');
    edits.push({ file, start: 0, end: Buffer.byteLength(before), before, replacement: d.getText() });
  }
  return { title: 'Your unsaved edits', edits };
}

function activate(context) {
  const status = window.createStatusBarItem(vscode.StatusBarAlignment.Left, 15);
  status.command = 'borrowmap.open';
  status.name = 'BorrowMap';
  status.tooltip = 'BorrowMap · Open the case view';
  const previews = new Map();
  const scheme = 'borrowmap-preview';
  let session,
    undo,
    busy = false,
    sourceVersion = 0;
  const decorations = new Map();
  const subscribe = (...items) => context.subscriptions.push(...items);

  function updateStatus() {
    const unique = new Set();
    for (const [uri, diagnostics] of languages.getDiagnostics()) {
      if (!uri.fsPath.endsWith('.rs')) continue;
      for (const d of diagnostics.filter(relevant))
        unique.add(uri.toString() + '#' + d.range.start.line + ':' + d.range.start.character);
    }
    const active = session?.report.cases.filter((c) => !c.closed) || [];
    const borrowed =
      unique.size ||
      (session?.stale ? 0 : active.filter((c) => c.kind !== 'run' && c.kind !== 'experiment').length);
    const failed = session?.stale ? 0 : active.filter((c) => c.kind === 'run').length;
    status.text =
      'BorrowMap · ' +
      borrowed +
      ' case' +
      (borrowed === 1 ? '' : 's') +
      (failed ? ' · ' + failed + ' failed' : '');
    if (
      (borrowed || failed) &&
      (window.activeTextEditor?.document.languageId === 'rust' || session?.panel.active)
    )
      status.show();
    else status.hide();
  }

  function decorate() {
    const pins = (!session?.stale && session?.selected?.pins) || [];
    for (const editor of window.visibleTextEditors) {
      if (editor.document.languageId !== 'rust') continue;
      const file = session && relative(session.root, editor.document.fileName);
      const positions = new Map();
      pins.forEach((pin, i) => {
        if (pin.file !== file || pin.line < 1 || pin.line > editor.document.lineCount || i >= 9) return;
        if (!decorations.has(i)) {
          const svg =
            '<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18"><circle fill="#146956" cx="9" cy="9" r="8"/><text x="9" y="13" font-size="12" font-family="sans-serif" fill="white" text-anchor="middle">' +
            (i + 1) +
            '</text></svg>';
          const item = window.createTextEditorDecorationType({
            gutterIconPath: Uri.parse('data:image/svg+xml;base64,' + Buffer.from(svg).toString('base64')),
            gutterIconSize: 'contain',
          });
          decorations.set(i, item);
          subscribe(item);
        }
        positions.set(i, editor.document.lineAt(pin.line - 1).range);
      });
      for (const [i, item] of decorations)
        editor.setDecorations(item, positions.has(i) ? [positions.get(i)] : []);
    }
  }

  function stale() {
    if (!session || session.stale) return;
    session.stale = true;
    session.panel.webview.postMessage({ type: 'stale' });
    decorate();
    updateStatus();
  }

  function applyChanges(changes, reverse = false) {
    const edit = new vscode.WorkspaceEdit();
    for (const entry of changes) {
      const { doc, before, after } = entry;
      if (doc.isClosed || doc.getText() !== (reverse ? after : before))
        throw new Error('The source has changed. Check it again before applying edits.');
      const old = reverse ? after : before;
      const replacement = reverse ? before : after;
      // Preserve breakpoints, scroll and selection outside the changed lines.
      const a = old.split('\n'),
        b = replacement.split('\n');
      let left = 0,
        right = 0;
      while (left + 1 < Math.min(a.length, b.length) && a[left] === b[left]) ++left;
      while (
        left + right + 1 < Math.min(a.length, b.length) &&
        a[a.length - right - 1] === b[b.length - right - 1]
      )
        ++right;
      const end = a.length - right;
      const range = new Range(
        doc.lineAt(left).range.start,
        end === a.length ? doc.positionAt(old.length) : doc.lineAt(end).range.start,
      );
      edit.replace(doc.uri, range, b.slice(left, b.length - right).join('\n') + (right ? '\n' : ''));
    }
    return workspace.applyEdit(edit);
  }

  async function undoLast() {
    if (!undo) return;
    const entries = [];
    for (const e of undo.changes) {
      const doc = await workspace.openTextDocument(Uri.file(await sourcePath(undo.root, e.file)));
      entries.push({ ...e, doc });
    }
    if (!(await applyChanges(entries, true))) throw new Error('The editor could not undo that edit.');
    undo = undefined;
    await commands.executeCommand('setContext', 'borrowmap.canUndo', false);
    session?.panel.webview.postMessage({ type: 'undone' });
    stale();
    window.showInformationMessage('Edit restored. Save to include the original in the next check.');
  }

  async function proposed(current, c, fixIndex, apply) {
    const f = c.fixes?.[fixIndex];
    if (current.stale || c.closed || !f?.edits?.length || (apply && (f.check !== 'ok' || f.touchesDraft)))
      return;
    const byFile = new Map();
    for (const edit of f.edits) {
      if (!byFile.has(edit.file)) byFile.set(edit.file, []);
      byFile.get(edit.file).push(edit);
    }
    const changes = [];
    for (const [file, edits] of byFile) {
      const doc = await workspace.openTextDocument(Uri.file(await sourcePath(current.root, file)));
      const draft = current.drafts.get(file);
      const before = draft ? await fs.readFile(doc.fileName, 'utf8') : doc.getText();
      if (draft && (draft.before !== before || draft.replacement !== doc.getText()))
        throw new Error('The saved file or draft changed. Compare again.');
      const after = patch(before, edits);
      changes.push({ doc, before, after, file, draft });
    }
    if (!apply) {
      for (const { doc, before, after, file, draft } of changes) {
        const snapshot = (text) => {
          const uri = Uri.from({ scheme, path: '/' + randomUUID() + '/' + path.basename(file) });
          previews.set(uri.toString(), text);
          return uri;
        };
        const left = draft ? snapshot(before) : doc.uri;
        const right = f.inEditor ? doc.uri : snapshot(after);
        await commands.executeCommand('vscode.diff', left, right, file + ' · ' + f.title, {
          preview: false,
          preserveFocus: true,
          viewColumn: current.column,
        });
      }
      return;
    }
    const confirmed = await window.showInformationMessage(
      'Apply “' + f.title + '” as an editor edit?',
      {
        modal: true,
        detail:
          changes.map((e) => e.file).join('\n') +
          '\nReview the changes before saving. Applying does not run Cargo.',
      },
      'Apply',
    );
    if (!confirmed || current !== session || current.stale) return;
    if (!(await applyChanges(changes))) throw new Error('The editor could not apply that edit.');
    undo = {
      root: current.root,
      changes: changes.map(({ file, before, after }) => ({ file, before, after })),
    };
    await commands.executeCommand('setContext', 'borrowmap.canUndo', true);
    current.panel.webview.postMessage({ type: 'applied', caseId: c.id, fixIndex });
    await window.showTextDocument(changes[0].doc, {
      viewColumn: current.column,
      preserveFocus: true,
      preview: false,
    });
    window.showInformationMessage('Edit applied. Review and save the changed files, then check again.');
  }

  async function message(current, m) {
    if (!workspace.isTrusted || session !== current || !m) return;
    const c = current.report.cases.find((x) => x.id === m.caseId);
    if (m.type === 'selected') {
      current.selected = c;
      decorate();
      return;
    }
    if (m.type === 'close') return current.panel.dispose();
    if (m.type === 'undo') return undoLast();
    if (m.type === 'verify' || m.type === 'check') return run('recheck');
    if (!c || c.closed) return;
    if (m.type === 'open' && Number.isSafeInteger(m.pinIndex)) {
      const pin = c.pins[m.pinIndex];
      if (!pin) return;
      const file = await sourcePath(current.root, pin.file);
      const doc = await workspace.openTextDocument(Uri.file(file));
      const line = doc.lineAt(pin.line - 1);
      const pos = column(line.text, pin.col);
      await window.showTextDocument(doc, {
        viewColumn: current.column,
        selection: new Range(line.lineNumber, pos, line.lineNumber, pos),
      });
    }
    if ((m.type === 'preview' || m.type === 'apply') && Number.isSafeInteger(m.fixIndex))
      return proposed(current, c, m.fixIndex, m.type === 'apply');
  }

  async function run(mode, uri, line) {
    const active = window.activeTextEditor;
    if (uri?.scheme !== 'file' || typeof uri.fsPath !== 'string') uri = active?.document.uri;
    if (!Number.isSafeInteger(line)) line = (active?.selection.active.line ?? 0) + 1;
    const root = mode === 'recheck' ? session.root : await project(uri);
    const version = sourceVersion;
    let trial;
    if (mode === 'whyClone') {
      const d = active?.document;
      if (!d || d.languageId !== 'rust' || !inside(root, d.fileName))
        throw new Error('Place the cursor on a clone in this workspace.');
      const edit = cloneEdit(relative(root, d.fileName), d.getText(), d.offsetAt(active.selection.active));
      if (!edit) throw new Error('Place the cursor on a .clone() call or Rc::clone(&name).');
      trial = { title: 'Check without this clone', experiment: true, edits: [edit] };
    }
    const plan = await readReport(root, ['--metadata']);
    if ((await fs.realpath(plan.workspace)) !== (await fs.realpath(root)))
      throw new Error('Open the Cargo workspace root in VS Code to inspect it.');
    const candidate = await unsaved(root, mode === 'compare');
    const compare = 'Check, compare and test';
    const options = trial ? ['Try without clone'] : mode === 'compare' ? [compare] : ['Check only', compare];
    const choice = await window.showInformationMessage(
      'Run Cargo in this workspace?',
      {
        modal: true,
        detail:
          root +
          '\n' +
          plan.packages.length +
          ' packages · ' +
          plan.scripts +
          ' build scripts · ' +
          plan.macros +
          ' procedural macros in workspace members.\nCargo can execute project and dependency code, including build scripts and procedural macros. ' +
          (trial
            ? 'This checks the workspace with and without the selected clone on a copy.'
            : 'Compare also tries edits on copies and executes tests.') +
          (candidate ? ' Unsaved Rust edits will be included as a candidate.' : ''),
      },
      ...options,
    );
    if (!choice) return;
    const args = ['--yes', '--json'];
    if (choice === compare) args.push('--lab', '--tests');
    if (trial) args.push('--lab');
    if (candidate || trial) args.push('--candidate', '-');
    const report = await readReport(root, args, trial || candidate);
    if (version !== sourceVersion)
      throw new Error('Source changed during the check. Save your changes and try again.');
    if (!Array.isArray(report.cases) || (await fs.realpath(report.workspace)) !== (await fs.realpath(root)))
      throw new Error('Open the Cargo workspace root in VS Code to inspect this report.');
    const drafts = markDrafts(report, candidate);
    const previous = session?.root === root ? session : undefined;
    if (previous) reconcile(previous.report, report);
    if (undo?.root !== root) {
      undo = undefined;
      await commands.executeCommand('setContext', 'borrowmap.canUndo', false);
    }
    report.canUndo = !!undo;
    if (uri && inside(root, uri.fsPath) && ['explain', 'compare', 'whyClone'].includes(mode))
      report.selection = {
        file: relative(root, uri.fsPath),
        line,
        tab: mode === 'explain' ? 'map' : 'fixes',
      };
    const creating = !session;
    const panel =
      session?.panel ||
      window.createWebviewPanel(
        'borrowmap',
        'BorrowMap',
        { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
        {
          enableScripts: true,
          enableCommandUris: false,
          localResourceRoots: [],
          retainContextWhenHidden: true,
        },
      );
    const column = active?.viewColumn || session?.column || vscode.ViewColumn.One;
    session?.listener.dispose();
    const current = (session = { root, report, column, panel, drafts, stale: false });
    if (creating) {
      panel.onDidDispose(() => {
        if (session?.panel !== panel) return;
        session.listener.dispose();
        session = undefined;
        decorate();
        updateStatus();
      });
      subscribe(panel);
    }
    current.listener = panel.webview.onDidReceiveMessage((m) => {
      if (m?.type === 'selected') message(current, m).catch(failure);
      else void guarded(() => message(current, m));
    });
    panel.webview.html = html(template, style, BORROWMAP_VIEW, report);
    panel.reveal(panel.viewColumn, true);
    decorate();
    updateStatus();
  }

  const failure = (e) => window.showErrorMessage('BorrowMap · ' + e.message);
  async function guarded(fn) {
    if (busy || !workspace.isTrusted) return;
    busy = true;
    try {
      return await fn();
    } catch (e) {
      failure(e);
    } finally {
      busy = false;
    }
  }
  for (const name of ['open', 'explain', 'compare', 'whyClone', 'undo']) {
    subscribe(
      commands.registerCommand('borrowmap.' + name, (uri, line) =>
        guarded(() => (name === 'undo' ? undoLast() : run(name, uri, line))),
      ),
    );
  }

  subscribe(
    status,
    languages.onDidChangeDiagnostics(updateStatus),
    window.onDidChangeActiveTextEditor(updateStatus),
    window.onDidChangeVisibleTextEditors(decorate),
    languages.registerCodeActionsProvider(
      rust,
      { provideCodeActions },
      { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] },
    ),
    languages.registerHoverProvider(rust, { provideHover }),
    workspace.registerTextDocumentContentProvider(scheme, {
      provideTextDocumentContent: (u) => previews.get(u.toString()),
    }),
    workspace.onDidCloseTextDocument((d) => previews.delete(d.uri.toString())),
    workspace.onDidChangeTextDocument((e) => {
      if (
        e.document.uri.scheme !== 'file' ||
        !e.contentChanges.length ||
        !/(?:\.rs|Cargo\.(?:toml|lock))$/.test(e.document.fileName)
      )
        return;
      ++sourceVersion;
      if (session && inside(session.root, e.document.fileName)) stale();
    }),
    window.onDidChangeTextEditorSelection(({ textEditor, selections }) => {
      if (!session || session.stale || textEditor.document.languageId !== 'rust' || !selections.length)
        return;
      session.panel.webview.postMessage({
        type: 'locate',
        file: relative(session.root, textEditor.document.fileName),
        line: selections[0].active.line + 1,
      });
    }),
  );
  updateStatus();
}
module.exports = { activate };
