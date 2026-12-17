"""Exercise the platform's filesystem and its live Cargo artifact layout."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile


def main():
    binary = Path(sys.argv[1]).resolve()
    cargo = sp.check_output(['cargo', '--version'], text=True).strip()
    with tempfile.TemporaryDirectory() as td:
        base = Path(td).resolve()
        root = base / 'project with spaces'
        (root / 'src').mkdir(parents=True)
        env = dict(os.environ, XDG_STATE_HOME=str(base / 'state'), CARGO_TERM_COLOR='never')
        for key in ['CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET_DIR', 'CARGO_BUILD_BUILD_DIR']:
            env.pop(key, None)

        def run(*cmd, expect=0):
            proc = sp.run(cmd, cwd=root, env=env, capture_output=True, timeout=180)
            assert proc.returncode == expect, (cmd, proc.returncode, proc.stderr[-500:])
            return proc.stdout

        outside = base / 'outside'
        outside.mkdir()
        (outside / 'marker').write_text('external')
        link = root / 'docs'
        if os.name == 'nt':
            run('cmd.exe', '/d', '/c', 'mklink', '/J', 'docs', '..\\outside')
        else:
            link.symlink_to(outside, target_is_directory=True)
        (root / 'Cargo.toml').write_text(
            '[workspace]\n[package]\nname="probe"\nversion="0.1.0"\nedition="2021"\n'
            '[dependencies]\nserde_json="=1.0.157"\nsyn={version="=2.0.119",features=["full"]}\n')
        src = root / 'src/main.rs'
        template = (b'fn record(s: String) { println!("{s}"); }\r\nfn main() {\r\n'
                    b'    let _v = serde_json::Value::Null;\r\n'
                    b'    let _parsed = syn::parse_str::<syn::File>("fn demo() {}").unwrap();\r\n'
                    b'    let s = String::from("a");\r\n    record(s);\r\n')
        src.write_bytes(template + b'}\r\n')
        run('cargo', 'check', '--offline')
        clean = json.loads(run(binary, '--json', '--offline'))
        scratch = root / 'target/borrowmap/scratch'
        assert clean['baseline'] == 'workspace-locked' and not scratch.exists()
        broken = template + b'    println!("{s}");\r\n}\r\n'
        src.write_bytes(broken)
        alias = base / 'alias.rs'
        os.link(src, alias)
        artifacts = run('cargo', 'check', '--offline', '--message-format=json', expect=101)
        units = [json.loads(line) for line in artifacts.splitlines()]
        files = [Path(f) for m in units if m['reason'] == 'compiler-artifact' and
                 m['package_id'].startswith('registry+') for f in m['filenames']]
        assert files and all(p.exists() for p in files)

        def hashes():
            return [hashlib.sha256(p.read_bytes()).digest() for p in files]

        before = hashes()
        report = json.loads(run(binary, '--json', '--offline', expect=1))
        assert report['cases'][0]['code'] == 'E0382', report['cases'][0]['code']
        assert not (scratch / 'docs').exists() and (outside / 'marker').read_text() == 'external'
        assert report['baseline'] == 'workspace-locked'
        eligible = any(p.parent.name == 'out' and len(p.parent.parent.name) == 16 for p in files)
        # Older Cargo layouts are a valid cold fallback. A positive hit must
        # leave no copied registry artifacts behind and no changes upstream.
        if eligible:
            assert report['seeded_units'] > 0, (cargo, files[0])
            assert not list((scratch / 'target').rglob('libsyn-*.rmeta')), 'syn rebuilt in scratch'
            assert not list((scratch / 'target').rglob('libserde_json-*.rmeta')), 'serde_json rebuilt'
        assert hashes() == before and src.read_bytes() == alias.read_bytes() == broken
        # Refuse directory junctions on Windows as well as symlinks on
        # macOS/Linux, even when a trusted scratch marker already exists.
        redirect = scratch / "target" / "link"
        if os.name == 'nt':
            run("cmd.exe", "/d", "/c", "mklink", "/J", str(redirect), str(outside))
        else:
            redirect.symlink_to(outside, target_is_directory=True)
        for option in (("cache", "status"), ("clean", "--dry-run"), ("clean",)):
            run(binary, *option, expect=2)
        assert redirect.is_dir() and (outside / 'marker').read_text() == 'external'
        if os.name == 'nt':
            redirect.rmdir()
        else:
            redirect.unlink()
        cache = run(binary, "cache", "status")
        assert str(report["scratch_bytes"]).encode() + b' bytes' in cache
        preview = run(binary, "clean", "--dry-run")
        freed = run(binary, "clean")
        assert preview.split(b' in target/')[0].replace(b'Would free', b'Freed') == freed.split(b' in target/')[0]
        assert not scratch.exists() and hashes() == before
        run(binary, 'show', '1')
        # A digest-only receipt from 0.2 must not let either version apply
        # an analysis checked under the other version's assumptions.
        receipt, = (p for p in (base / 'state/borrowmap').iterdir() if not p.suffix)
        snapshot = (root / 'target/borrowmap/latest.json').read_bytes()
        legacy = hashlib.sha256(snapshot).hexdigest().encode()
        stamp = receipt.read_bytes()
        assert stamp == b'v4.2:' + legacy
        receipt.write_bytes(b'v4:' + legacy)
        run(binary, 'apply', '1', expect=2)
        receipt.write_bytes(legacy)
        for args in [('show', '1'), ('apply', '--dry-run', '1'), ('apply', '1')]:
            run(binary, *args, expect=2)
            assert src.read_bytes() == broken
        receipt.write_bytes(stamp)
        run(binary, 'apply', '1', '--report', report['report_id'])
        assert src.read_bytes() != broken and alias.read_bytes() == broken
        assert b'\n' not in src.read_bytes().replace(b'\r\n', b'')
        run('cargo', 'check', '--offline')
        # A link in the source path, even back into the same crate, must
        # never be used as an edit destination.
        src.write_bytes(broken)
        run(binary, '--offline', '--json', expect=1)
        # A local generator prevents an in-place baseline. Seed only
        # complete, origin-checked registry units in a fresh private build.
        shutil.rmtree(scratch)
        script = root / 'build.rs'
        script.write_text('fn main(){std::fs::write("generator-ran","ok").unwrap();}\n')
        cold = json.loads(run(binary, '--json', '--locked', '--offline', expect=1))
        assert cold['baseline'] == 'scratch' and (scratch / 'generator-ran').is_file()
        assert not (root / 'generator-ran').exists() and hashes() == before
        if eligible and sys.platform.startswith("linux") and cold.get('retained_units'):
            original = next(p for p in files if 'libsyn-' in p.name and p.suffix == '.rmeta')
            local = scratch / 'target' / original.relative_to(root / 'target')
            assert local.is_file() and not os.path.samefile(original, local)
        repeat = json.loads(run(binary, '--json', '--locked', '--offline', expect=1))
        assert repeat['retained_units'] == 0 and hashes() == before
        assert repeat['cases'][0]['fixes'][0]['patch'] == cold['cases'][0]['fixes'][0]['patch']
        script.unlink()
        run(binary, '--offline', '--json', expect=1)
        real = root / 'real-source'
        (root / 'src').rename(real)
        if os.name == 'nt':
            run('cmd.exe', '/d', '/c', 'mklink', '/J', 'src', 'real-source')
        else:
            (root / 'src').symlink_to(real, target_is_directory=True)
        run(binary, 'apply', '1', expect=2)
        assert (real / 'main.rs').read_bytes() == broken
        print(f'{cargo} · {report["seeded_units"]} seeded units · input, aliases and line endings verified')


if __name__ == '__main__':
    main()
