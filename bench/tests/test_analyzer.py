"""LSP positions are measured in UTF-16 units. Compare exact saved bytes."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "real"))
from analyzer import bytes_after, edits_for


def change(line, start, end, text):
    return {"range": {"start": {"line": line, "character": start},
                      "end": {"line": line, "character": end}}, "newText": text}


class EditorTests(unittest.TestCase):
    def test_multibyte_and_crlf(self):
        before = "λ🚃 = 1\r\ncafé = 2\r\n"
        edits = [change(0, 1, 3, "id"), change(1, 4, 4, "_name"), change(2, 0, 0, "// ok")]
        self.assertEqual(bytes_after(before, edits), "λid = 1\r\ncafé_name = 2\r\n// ok".encode())

    def test_reject_split_surrogates_bad_positions_and_overlaps(self):
        for edits in [[change(0, 1, 1, "")],
                      [change(3, 0, 0, "")],
                      [change(0, -1, 0, "")],
                      [change(0, 2, 6, "")],
                      [change(0, 0, 4, ""), change(0, 3, 4, "")]]:
            with self.assertRaises(ValueError):
                bytes_after("🚃AB\n", edits)

    def test_single_document_only(self):
        uri = "file:///test.rs"
        changes = [change(0, 0, 0, "&")]
        self.assertEqual(edits_for({"edit": {"changes": {uri: changes}}}, uri), changes)
        doc = {"textDocument": {"uri": uri}, "edits": changes}
        self.assertEqual(edits_for({"edit": {"documentChanges": [doc]}}, uri), changes)
        self.assertFalse(edits_for({"edit": {"changes": {uri: changes, "other": changes}}}, uri))
        self.assertFalse(edits_for({"edit": {"documentChanges": [doc, doc]}}, uri))
