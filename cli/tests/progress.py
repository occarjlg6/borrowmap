"""Verify the slow-command notice on a real terminal and JSON silence. POSIX only."""
import errno
import json
import os
from pathlib import Path
import pty
import subprocess as sp
import sys
import tempfile


def main():
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as td:
        root = Path(td) / 'project'
        root.mkdir()
        (root / 'src').mkdir()
        (root / 'Cargo.toml').write_text('[package]\nname="waiting"\nversion="0.1.0"\nedition="2021"\n')
        (root / 'src/main.rs').write_text('fn main() { let x:u32 = false; }\n')
        wrapper = root / 'slow'
        wrapper.write_text('#!/bin/sh\nif [ "$3" = "waiting" ]; then sleep 0.55; fi\nexec "$@"\n')
        wrapper.chmod(0o700)

        for flags in ([], ['--json'], ['--format', 'short']):
            master, slave = pty.openpty()
            try:
                result = sp.run([binary, *flags, '--offline'], cwd=root, stdout=sp.PIPE, stderr=slave,
                                env=dict(os.environ, RUSTC_WRAPPER=str(wrapper), TERM='xterm',
                                         XDG_STATE_HOME=str(Path(td) / 'state')), timeout=60)
                assert result.returncode == 3, result
                os.close(slave)
                slave = None
                try:
                    output = os.read(master, 8192)
                except OSError as e:
                    if e.errno != errno.EIO:
                        raise
                    output = b''
                if flags:
                    assert not output, output
                else:
                    assert b'[borrowmap]' in output and b'Baseline' in output, output
                if '--json' in flags:
                    assert json.loads(result.stdout)['other'][0]['code'] == 'E0308'
            finally:
                os.close(master)
                if slave is not None:
                    os.close(slave)
    print('Progress appeared only on slow interactive checks.')


if __name__ == '__main__':
    main()
