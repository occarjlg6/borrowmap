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
        data = io.BytesIO()
        with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(data, "w", strict_timestamps=False) as z:
            root = Path(tmp)
            for key, rev in preview["OBJC2"].items():
                vcs = root / ".cargo_vcs_info.json"
                vcs.write_text(json.dumps({"git": {"sha1": rev}}), encoding="utf-8")
                preview["workspace_notice"](z, pkg, key, root)
                for bad, name in [(pkg, "other-1.0.0"), (pkg, key + "1"),
                                  (dict(pkg, license="unknown"), key),
                                  (dict(pkg, repository="other"), key)]:
                    with self.assertRaises(RuntimeError):
                        preview["workspace_notice"](z, bad, name, root)
                vcs.write_text(json.dumps({"git": {"sha1": "f" * 40}}), encoding="utf-8")
                with self.assertRaises(RuntimeError):
                    preview["workspace_notice"](z, pkg, key, root)

        # Reopen the serialized archive just as a recipient does. While
        # writing, Windows ZipInfo retains the native path in orig_filename.
        with zipfile.ZipFile(data) as z:
            self.assertIsNone(z.testzip())
            self.assertEqual(len(z.namelist()), 3 * len(preview["OBJC2"]))
            for key, rev in preview["OBJC2"].items():
                prefix = f"notices/{key}/"
                self.assertIn(rev.encode(), z.read(prefix + "SOURCE.txt"))
                self.assertIn(b"Apple SDKs", z.read(prefix + "LICENSE.md"))
                self.assertIn(b"Permission is hereby granted", z.read(prefix + "LICENSE-MIT.txt"))
