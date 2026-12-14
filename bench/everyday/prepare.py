"""Recreate benchmark workspaces from pinned crates.io packages."""

import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile
import urllib.request

from collect import CACHE, PINS, config

HERE = Path(__file__).parent.resolve()


def unpack(name, pin, dest):
    version = pin["version"]
    key = f"{name}-{version}"
    package = CACHE / "archives" / (key + ".crate")
    package.parent.mkdir(parents=True, exist_ok=True)
    if package.exists():
        data = package.read_bytes()
    else:
        with urllib.request.urlopen(
            f"https://static.crates.io/crates/{name}/{key}.crate", timeout=90
        ) as response:
            data = response.read()
    if hashlib.sha256(data).hexdigest() != pin["sha256"]:
        raise RuntimeError(f"Checksum failed: {key}")
    package.write_bytes(data)
    # Private caches only. Never overlay an existing checkout.
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            archive.extractall(tmp, filter="data")
        src = Path(tmp) / key
        if not dest.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            src.rename(dest)
        else:
            for f in [src / "Cargo.toml", *(src / "src").rglob("*.rs")]:
                if (dest / f.relative_to(src)).read_bytes() != f.read_bytes():
                    raise RuntimeError(
                        f"Changed benchmark source at {dest/f.relative_to(src)}. Start from an empty .cache."
                    )


def prepare(names):
    for group, members in PINS.items():
        targets = [n for n in members if n in names]
        if not targets:
            continue
        root = CACHE / "src" / group
        for n, pin in members.items():
            unpack(n, pin, root / n if len(members) > 1 else root)
        if len(members) > 1:
            (root / "Cargo.toml").write_text(
                '[workspace]\nresolver = "2"\nmembers = ' + json.dumps(list(members)) + "\n"
            )
            shutil.copyfile(HERE / "locks" / f"{group}.lock", root / "Cargo.lock")
        for n in targets:
            print(f"Preparing {n}", flush=True)
            sp.run(["cargo", "check", "--locked", *config(n)[2]], cwd=root, check=True)
