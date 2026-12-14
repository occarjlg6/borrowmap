"""Prepare the optional W6 archive. Only preparation may use the network."""
import hashlib
import io
from pathlib import Path
import subprocess as sp
import tarfile
import tempfile
import urllib.request

NAME = "tokio-util-0.7.20"
SHA256 = "e464cf451ba96ebfc6f9b6542f17ee8b8956e33f1e40d9690624e59d7a7f8a4b"
ARCHIVE = Path(__file__).resolve().parents[1] / ".cache" / (NAME + ".crate")
FLAGS = ["--locked", "--features", "rt"]


def verify(data):
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError(f"Unexpected archive checksum for {NAME}")
    return data


def unpack(dest):
    if not ARCHIVE.exists():
        raise ValueError("Prepare W6 with python3 bench/scale/published.py first.")
    data = verify(ARCHIVE.read_bytes())
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            archive.extractall(tmp, filter="data")
        (Path(tmp) / NAME).rename(dest)
    return dest / "src/sync/mpsc.rs"


def introduce_move(path):
    before = path.read_bytes()
    marker = b"sender: Some(sender.clone()),"
    if before.count(marker) != 1:
        raise ValueError("PollSender input changed")
    path.write_bytes(before.replace(marker, b"sender: Some(sender),"))


def inputs(root):
    """Include all source files, tests, manifests, license and lockfile."""
    return {p.relative_to(root): hashlib.sha256(p.read_bytes()).digest()
            for item in root.iterdir() if item.name != "target"
            for p in ([item] if item.is_file() else item.rglob("*")) if p.is_file()}


def prepare():
    ARCHIVE.parent.mkdir(parents=True, exist_ok=True)
    if not ARCHIVE.exists():
        with urllib.request.urlopen(f"https://static.crates.io/crates/tokio-util/{NAME}.crate",
                                    timeout=90) as response:
            data = verify(response.read())
        ARCHIVE.write_bytes(data)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / NAME
        unpack(root)
        host = next(line[6:] for line in sp.check_output(["rustc", "-vV"], text=True).splitlines()
                    if line.startswith("host: "))
        sp.run(["cargo", "fetch", "--locked", "--target", host], cwd=root, check=True)
    print(f"Prepared {NAME} for {host}")


if __name__ == "__main__":
    prepare()
