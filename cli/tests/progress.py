"""POSIX pseudo-terminal coverage. No real browser or project is opened."""
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import shutil
import struct
import subprocess as sp
import sys
import tempfile
import signal
import time
import termios
import threading


def capture(binary, root, flags, env, cols=80, lines=24, stderr=True):
    master, slave = pty.openpty()
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', lines, cols, 0, 0))
        # Drain while running. Darwin's small PTY output buffer can
        # fill mid-report, and closing its last slave loses unread bytes.
        chunks = []
        done = threading.Event()

        def drain():
            while True:
                ready = select.select([master], [], [], 0.05)[0]
                if ready:
                    data = os.read(master, 8192)
                    if not data:
                        return
                    chunks.append(data)
                elif done.is_set() and not select.select([master], [], [], 0)[0]:
                    return

        reader = threading.Thread(target=drain)
        reader.start()
        try:
            result = sp.run([binary, *flags, '--offline'], cwd=root, stdout=sp.PIPE if stderr else slave,
                            stderr=slave if stderr else sp.PIPE, timeout=60,
                            env=dict({k: v for k, v in env.items() if k != 'COLUMNS'},
                                     TERM='xterm', LINES=str(lines)))
        finally:
            done.set()
            reader.join()
        return result, b''.join(chunks).replace(b'\r\n', b'\n')
    finally:
        os.close(slave)
        os.close(master)


def main():
    binary = Path(sys.argv[1]).resolve()
    store = Path(__file__).resolve().parents[1] / 'fixtures/store-workspace'
    with tempfile.TemporaryDirectory() as td:
        root = Path(td) / 'project'
        root.mkdir()
        (root / 'src').mkdir()
        (root / 'Cargo.toml').write_text('[package]\nname="waiting"\nversion="0.1.0"\nedition="2021"\n')
        (root / 'src/main.rs').write_text('fn main() { let x:u32 = false; }\n')
        wrapper = root / 'slow'
        wrapper.write_text('#!/bin/sh\ncase " $* " in *" --crate-name waiting "*) sleep 0.65;; esac\nexec "$@"\n')
        wrapper.chmod(0o700)
        env = dict(os.environ, XDG_STATE_HOME=str(Path(td) / 'state'))
        env.pop('NO_COLOR', None)
        for flags in ([], ['--json'], ['--format', 'short']):
            result, output = capture(binary, root, flags, dict(env, RUSTC_WRAPPER=str(wrapper)))
            assert result.returncode == 3, result
            if flags:
                assert not output, output
            else:
                assert b'[borrowmap]' in output and b'Baseline' in output, output
            if '--json' in flags:
                assert json.loads(result.stdout)['other'][0]['code'] == 'E0308'

        workspace = Path(td) / 'store with spaces'
        shutil.copytree(store, workspace, ignore=shutil.ignore_patterns('target'))
        for cols, lines in [(60, 24), (80, 24), (120, 40)]:
            proc, output = capture(binary, workspace, [], dict(env, NO_COLOR='1'), cols, lines, stderr=False)
            assert proc.returncode == 1 and not proc.stderr, proc
            assert b'\x1b' not in output
            receipt = json.loads((workspace / 'target/borrowmap/latest.json').read_bytes())['report_id']
            screen = output.decode()
            expected = ['error[E0502]', 'app/src/report.rs:6:5', 'store/src/pricing.rs:10:',
                        '1  Own the result', 'Can apply', '2  Loosen the signature',
                        '3  Move the operation first', 'Checked packages',
                        '--- a/app/src/report.rs', '+++ b/app/src/report.rs',
                        '.to_owned()', '--verify-tests', 'Next',
                        f'cargo borrowmap apply 1 --report {receipt}',
                        f'cargo borrowmap show 2 --report {receipt}']
            assert all(s in screen for s in expected), ([s for s in expected if s not in screen], screen)
            positions = [screen.index(s) for s in expected]
            assert positions == sorted(positions), screen
            rows = screen.splitlines()
            assert all(len(line) <= cols for line in rows), screen
            assert 'cargo borrowmap show 2' in '\n'.join(rows[-lines:])
        # Keep the last authenticated report until a replacement is ready.
        # The wrapper and its child are in Cargo's group, outside our session.
        staller = Path(td) / 'stall'
        staller.write_text('#!/bin/sh\ncase " $* " in *" --crate-name app "*) sleep 30;; esac\nexec "$@"\n')
        staller.chmod(0o700)
        proc = sp.Popen([binary, '--offline', '--verify-tests', '--low-storage'], cwd=workspace, stdout=sp.DEVNULL,
                        stderr=sp.PIPE, env=dict(env, RUSTC_WRAPPER=str(staller)))
        try:
            assert select.select([proc.stderr], [], [], 20)[0], 'No piped progress'
            assert b'[borrowmap]' in proc.stderr.readline()
            start = time.monotonic()
            proc.send_signal(signal.SIGINT)
            _, err = proc.communicate(timeout=5)
            assert proc.returncode == 130 and b'stopped' in err, (err, proc.returncode)
            assert time.monotonic() - start < 3
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        assert not (workspace / 'target/borrowmap/scratch').exists(), 'Cancelled low-storage run retained a build'
        show = sp.run([binary, 'show', '1', '--report', receipt], cwd=workspace,
                      env=env, capture_output=True, timeout=10)
        assert not show.returncode and b'.to_owned()' in show.stdout, show
        failed = sp.run([binary, '--', '--offline', '--bin', 'absent'], cwd=workspace,
                        env=env, capture_output=True, timeout=10)
        assert failed.returncode == 2, failed
        sp.run([binary,'show','1','--report',receipt],cwd=workspace,env=env,capture_output=True,check=True)
        _, colored = capture(binary, workspace, [], env, stderr=False)
        assert re.search(rb'\x1b\[[\d;]+m', colored)
    print('Slow progress, quiet streams, NO_COLOR and 60×24 / 80×24 / 120×40 terminal layouts verified.')


if __name__ == '__main__':
    main()
