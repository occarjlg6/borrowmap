"""Checks for the offline installer kit. All ZIPs below contain inert test data."""
import hashlib
from pathlib import Path
import tempfile
import unittest
import zipfile

import prepare as kit


class Kit(unittest.TestCase):
    rev = "c" * 40

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.site = self.root / "site"

    def artifact(self, host=kit.LINUX, *, kind="private preview only", bad=False, extra=None):
        path = self.root / f"cargo-borrowmap-{kit.VERSION}-{host}.zip"
        name = "cargo-borrowmap.exe" if host == kit.WINDOWS else "cargo-borrowmap"
        binary = b"inert fixture"
        checksum = hashlib.sha256(binary).hexdigest()
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr(name, binary + (b"!" if bad else b""))
            archive.writestr("BUILD.txt", f"BorrowMap {kit.VERSION} · {kind}\n"
                             f"{self.rev}\n{host}\nrustc\ncargo\nSHA-256 {name}  {checksum}\n")
            for key in ["GUIDE.md", "SECURITY.md", "notices/DEPENDENCIES.txt"]:
                archive.writestr(key, "fixture")
            if extra:
                archive.writestr(extra, "test")
        return f"{path}={hashlib.sha256(path.read_bytes()).hexdigest()}"

    def test_preview_has_no_remote_install_or_binaries(self):
        artifact = self.artifact()
        kit.prepare(self.site, [artifact], self.rev)
        self.assertIn("base=''", (self.site / "install.sh").read_text())
        self.assertIn("$ZipHash = ''", (self.site / "install.ps1").read_text())
        self.assertIn(artifact[-64:], (self.site / "install.html").read_text())
        for path in self.site.iterdir():
            self.assertNotIn("/releases/download/", path.read_text())
            self.assertNotRegex(path.read_text(), "@[A-Z]+@")
        with self.assertRaises(FileExistsError):
            kit.prepare(self.site, [artifact], self.rev)

    def test_refuse_unverified_archives(self):
        artifact = self.artifact()
        for source, commit, release in [
            ([artifact + "0"], self.rev, False),
            ([artifact[:-64] + "a" * 64], self.rev, False),
            ([artifact], "d" * 40, False),
            ([artifact, artifact], self.rev, False),
            ([artifact], self.rev, True),
            ([artifact], "'$(echo bad)'", False),
        ]:
            with self.assertRaises(ValueError):
                kit.prepare(self.site, source, commit, release)
            self.assertFalse(self.site.exists())
        for change in ({"bad": True}, {"extra": "../bad"}, {"extra": "Build.TXT"}):
            with self.assertRaises(ValueError):
                kit.prepare(self.site, [self.artifact(**change)], self.rev)
            self.assertFalse(self.site.exists())

    def test_release_requires_all_hosts_and_different_build_label(self):
        arches = [kit.WINDOWS, kit.LINUX, kit.APPLE]
        artifacts = [self.artifact(host, kind="release") for host in arches]
        with self.assertRaises(ValueError):
            kit.prepare(self.site, artifacts[:-1], self.rev, True)
        kit.prepare(self.site, artifacts, self.rev, True)
        for file in ("install.sh", "install.ps1", "install.html"):
            self.assertIn(f"{kit.GITHUB}/releases/download/v{kit.VERSION}", (self.site / file).read_text())
        self.assertIn(artifacts[0][-64:], (self.site / "install.ps1").read_text())


if __name__ == "__main__":
    unittest.main()
