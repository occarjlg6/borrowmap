"""Measure rust-analyzer quick fixes on the same saved, synthetic Rust programs.

Only inline, single-document LSP edits are comparable. Never execute commands
or apply server changes to disk. A missing diagnostic is an unknown comparison.
"""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess as sp
import tempfile
import threading
import time

import reductions
import upstream


def bytes_after(source, edits):
    # LSP defaults to UTF-16 code units while rustc reports UTF-8 bytes.
    # Work in string indices until the final digest. Keep original CRLF.
    lines = source.split('\n')
    offsets = [0]
    for line in lines[:-1]:
        offsets.append(offsets[-1] + len(line) + 1)

    def offset(pos):
        line, col = pos['line'], pos['character']
        if not (0 <= line < len(lines) and 0 <= col):
            raise ValueError('Invalid LSP position')
        units = lines[line].removesuffix('\r').encode('utf-16-le')
        if col * 2 > len(units):
            raise ValueError('Invalid LSP character position')
        prefix = units[:col * 2].decode('utf-16-le')
        return offsets[line] + len(prefix)

    parts = [(offset(e['range']['start']), offset(e['range']['end']), e['newText']) for e in edits]
    limit = len(source)
    for start, end, text in sorted(parts, reverse=True):
        if not 0 <= start <= end <= limit:
            raise ValueError('Overlapping LSP edits')
        source = source[:start] + text + source[end:]
        limit = start
    return source.encode()


def edits_for(action, uri):
    edit = action.get('edit') or {}
    changes = edit.get('changes') or {}
    if set(changes) == {uri} and not edit.get('documentChanges'):
        return changes[uri]
    docs = edit.get('documentChanges') or []
    if len(docs) == 1 and not changes and docs[0].get('textDocument', {}).get('uri') == uri:
        return docs[0]['edits']
    return []


def messages(pipe, received):
    try:
        while True:
            headers = {}
            while True:
                line = pipe.readline()
                if not line:
                    return
                if line in (b'\r\n', b'\n'):
                    break
                key, value = line.split(b':', 1)
                headers[key.lower()] = value.strip()
            received.put(json.loads(pipe.read(int(headers[b'content-length']))))
    finally:
        received.put(None)


class ContentModified(ValueError):
    """LSP -32801. Workspace indexing invalidated an in-flight request."""


class Session:
    def __init__(self, base, process, features):
        self.pipe = process.stdin
        self.inbox = queue.Queue()
        self.pending = {}
        self.diagnostics = {}
        self.quiescent = None
        self.checks = set()
        self.next = 0
        self.workspace = [{'name': 'contracts', 'uri': base.as_uri()}]
        self.options = {
            'cargo': {'allTargets': False, 'offline': True, 'buildScripts': {'enable': False}},
            'procMacro': {'enable': False}, 'checkOnSave': True,
            'check': {'allTargets': False, 'command': 'check', 'extraArgs': ['--offline']},
        }
        if features:
            self.options['cargo']['features'] = list(features)
        threading.Thread(target=messages, args=(process.stdout, self.inbox), daemon=True).start()
        capabilities = {
            'experimental': {'serverStatusNotification': True},
            'workspace': {'configuration': True, 'workspaceFolders': True},
            'window': {'workDoneProgress': True},
            'textDocument': {'codeAction': {
                'codeActionLiteralSupport': {'codeActionKind': {'valueSet': ['quickfix']}},
                'dataSupport': True, 'resolveSupport': {'properties': ['edit']},
            }},
        }
        self.request('initialize', {'processId': os.getpid(), 'rootUri': base.as_uri(),
                                    'capabilities': capabilities, 'initializationOptions': self.options,
                                    'workspaceFolders': self.workspace})
        self.send(method='initialized', params={})

    def send(self, **fields):
        raw = json.dumps(dict(jsonrpc='2.0', **fields)).encode()
        self.pipe.write(f'Content-Length: {len(raw)}\r\n\r\n'.encode() + raw)
        self.pipe.flush()

    def pump(self, deadline):
        timeout = deadline - time.monotonic()
        if timeout <= 0:
            raise TimeoutError('rust-analyzer timed out')
        try:
            msg = self.inbox.get(timeout=timeout)
        except queue.Empty as err:
            raise TimeoutError('rust-analyzer timed out') from err
        if msg is None:
            raise RuntimeError('Language server exited')
        method = msg.get('method')
        if not method:
            self.pending[msg['id']] = msg
        elif 'id' in msg:
            result = None
            if method == 'workspace/configuration':
                result = [self.options for _ in msg['params']['items']]
            if method == 'workspace/workspaceFolders':
                result = self.workspace
            self.send(id=msg['id'], result=result)
        elif method == 'experimental/serverStatus':
            self.quiescent = msg['params']['quiescent']
        elif method == '$/progress':
            token = msg['params']['token']
            if str(token).startswith('rust-analyzer/flycheck/'):
                event = msg['params']['value']['kind']
                if event == 'begin':
                    self.checks.add(token)
                elif event == 'end':
                    self.checks.discard(token)
        elif method == 'textDocument/publishDiagnostics':
            payload = msg['params']
            self.diagnostics[payload['uri']] = payload['diagnostics']

    def request(self, method, params):
        self.next += 1
        self.send(id=self.next, method=method, params=params)
        deadline = time.monotonic() + 45
        while self.next not in self.pending:
            self.pump(deadline)
        response = self.pending.pop(self.next)
        if response.get('error'):
            error = response['error']
            if error.get('code') == -32801:
                raise ContentModified(f"{method} invalidated by language server")
            raise ValueError(f"{method} failed: {error}")
        return response.get('result')

    def quickfixes(self, uri, diagnostic, span, source):
        # The measured buffers stay at version 1. On ContentModified, fetch
        # the entire action list again, including any deferred resolutions.
        # Never record a rejected request as an empty set of suggestions.
        for attempt in range(3):
            try:
                return self.read_actions(uri, diagnostic, span, source)
            except ContentModified:
                if attempt == 2:
                    raise

    def read_actions(self, uri, diagnostic, span, source):
        actions = self.request('textDocument/codeAction', {
            'textDocument': {'uri': uri}, 'range': span,
            'context': {'diagnostics': [diagnostic], 'only': ['quickfix'], 'triggerKind': 1},
        }) or []
        comparable = set()
        unsupported = 0
        for action in actions:
            if action.get('disabled') or not action.get('kind', 'quickfix').startswith('quickfix'):
                continue
            if not action.get('edit') and action.get('data') is not None:
                action = self.request('codeAction/resolve', action)
            edits = edits_for(action, uri)
            if not edits or action.get('command'):
                unsupported += 1
                continue
            comparable.add(upstream.digest(bytes_after(source, edits)))
        return sorted(comparable), unsupported


def measure(base, proc, sources, *, features=(), timeout=120):
    server = Session(base, proc, features)
    for uri, row in sources.items():
        server.send(method='textDocument/didOpen', params={'textDocument': {
            'uri': uri, 'languageId': 'rust', 'version': 1, 'text': row['before']}})

    def diagnostics(uri, row):
        def matches(v):
            if v.get('source') != 'rustc' or v.get('severity') != 1:
                return False
            if row.get('line') and v['range']['start']['line'] + 1 != row['line']:
                return False
            if row.get('title') and row['title'] not in v['message']:
                return False
            return (v.get('code') == row['family'] or
                    (not row['family'] and bool(row.get('title'))) or
                    (row['family'] == 'Send' and 'sent between threads safely' in v['message']))

        return [v for v in server.diagnostics.get(uri, []) if matches(v)]

    deadline = time.monotonic() + timeout
    # A first diagnostic can arrive while indexing or before the rest of
    # Cargo's diagnostics. Give the editor the complete set of ranges.
    while (not server.quiescent or server.checks
           or not all(diagnostics(uri, row) for uri, row in sources.items())):
        try:
            server.pump(deadline)
        except TimeoutError:
            if not server.quiescent or server.checks:
                raise TimeoutError('rust-analyzer did not finish indexing or checking') from None
            break
    snapshot = {uri: diagnostics(uri, row) for uri, row in sources.items()}
    output = []
    for uri, row in sources.items():
        matches = snapshot[uri]
        # rust-analyzer may emit one diagnostic per primary source range.
        # Union applicable actions across those ranges for a single error.
        result = dict(id=row['path'], matched=bool(matches), ranges=0, edits=[], unsupported=0)
        for diagnostic in matches:
            related = [i['location'] for i in diagnostic.get('relatedInformation', [])]
            ranges = [diagnostic['range']]
            for loc in related:
                if loc['uri'] == uri and loc['range'] not in ranges:
                    ranges.append(loc['range'])
            for span in ranges:
                result['ranges'] += 1
                edits, missing = server.quickfixes(uri, diagnostic, span, row['before'])
                result['edits'] = sorted(set(result['edits']).union(edits))
                result['unsupported'] += missing
        output.append(result)
    server.request('shutdown', None)
    server.send(method='exit')
    return output


def run_server(base, sources, **options):
    env = dict(os.environ, CARGO_NET_OFFLINE='true', CARGO_BUILD_JOBS='1', RAYON_NUM_THREADS='2')
    for key in ['CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET_DIR', 'CARGO_BUILD_BUILD_DIR']:
        env.pop(key, None)
    with sp.Popen(['rust-analyzer'], cwd=base, env=env, stdin=sp.PIPE, stdout=sp.PIPE) as proc:
        try:
            rows = measure(base, proc, sources, **options)
            if proc.wait(timeout=10):
                raise RuntimeError(f'Language server exited with status {proc.returncode}')
        finally:
            if proc.poll() is None:
                proc.kill()
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    version = sp.check_output(['rust-analyzer', '--version'], text=True).strip()
    with tempfile.TemporaryDirectory() as td:
        base = Path(td).resolve()
        sources = {}
        for record in reductions.cases():
            directory = base / record['path']
            (directory / 'src').mkdir(parents=True)
            (directory / 'Cargo.toml').write_text(
                f'[package]\nname="{record["path"]}"\nversion="0.1.0"\nedition="2021"\n')
            source = directory / 'src/lib.rs'
            source.write_bytes(record['before'].encode())
            sources[source.as_uri()] = record
        manifest = json.dumps([r['path'] for r in sources.values()])
        (base / 'Cargo.toml').write_text('[workspace]\nresolver="2"\nmembers=' + manifest + '\n')
        rows = run_server(base, sources)
    counts = dict(cases=len(rows), matched=sum(r['matched'] for r in rows),
                  with_edit=sum(bool(r['edits']) for r in rows),
                  unsupported=sum(r['unsupported'] for r in rows))
    corpus = upstream.digest(json.dumps(list(sources.values()), sort_keys=True).encode())
    data = dict(version=version, corpus=corpus, rows=rows, counts=counts)
    args.output.parent.mkdir(exist_ok=True, parents=True)
    args.output.write_text(json.dumps(data, indent=2) + '\n')
    print(version, counts)
    if counts['matched'] != len(rows):
        raise SystemExit('Incomplete comparison. Check the installed server and matching rust-src.')


if __name__ == '__main__':
    main()
