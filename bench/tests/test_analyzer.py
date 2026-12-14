"""LSP positions are measured in UTF-16 units. Compare exact saved bytes."""
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "real"))
from analyzer import ContentModified, Session, bytes_after, edits_for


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

    def test_stale_resolutions_restart_the_request_and_never_count_as_no_edit(self):
        client = Session.__new__(Session)
        uri = "file:///saved.rs"
        late = {"kind": "quickfix", "data": {}}
        valid = {"edit": {"changes": {uri: [change(0, 0, 0, "&")]}}}
        client.request = Mock(side_effect=[[late], ContentModified(), [valid]])
        edits, missing = client.quickfixes(uri, {}, {}, "name")
        self.assertEqual((len(edits), missing), (1, 0))
        self.assertEqual([call.args[0] for call in client.request.call_args_list],
                         ["textDocument/codeAction", "codeAction/resolve", "textDocument/codeAction"])
        client.request = Mock(side_effect=ContentModified())
        with self.assertRaises(ContentModified):
            client.quickfixes(uri, {}, {}, "name")
        self.assertEqual(client.request.call_count, 3)
        client.request = Mock(side_effect=ValueError("other"))
        with self.assertRaisesRegex(ValueError, "other"):
            client.quickfixes(uri, {}, {}, "name")
        self.assertEqual(client.request.call_count, 1)
