"""Exercise the small allowlist for independently reviewed workspace notices."""
import io
import json
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

preview = runpy.run_path(str(Path(__file__).resolve().parents[1] / ".github/scripts/preview.py"))


class Notices(unittest.TestCase):
    def test_workspace_license_is_bound_to_the_reviewed_revisions(self):
        pkg = dict(repository="https://github.com/madsmtm/objc2", license="MIT",
                   authors=["A contributor"])
        with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(io.BytesIO(), "w") as z:
            root = Path(tmp)
            for key, rev in preview["OBJC2"].items():
                prefix = f"notices/{key}/"
                vcs = root / ".cargo_vcs_info.json"
                vcs.write_text(json.dumps({"git": {"sha1": rev}}), encoding="utf-8")
                preview["workspace_notice"](z, pkg, key, root)
                self.assertIn(rev.encode(), z.read(prefix + "SOURCE.txt"))
                self.assertIn(b"Apple SDKs", z.read(prefix + "LICENSE.md"))
                self.assertIn(b"Permission is hereby granted", z.read(prefix + "LICENSE-MIT.txt"))
                for bad, name in [(pkg, "other-1.0.0"), (pkg, key + "1"),
                                  (dict(pkg, license="unknown"), key),
                                  (dict(pkg, repository="other"), key)]:
                    with self.assertRaises(RuntimeError):
                        preview["workspace_notice"](z, bad, name, root)
                vcs.write_text(json.dumps({"git": {"sha1": "f" * 40}}), encoding="utf-8")
                with self.assertRaises(RuntimeError):
                    preview["workspace_notice"](z, pkg, key, root)
