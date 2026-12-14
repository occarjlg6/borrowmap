"""Small synthetic checks for the benchmark itself. No measured project is a fixture."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import collect
import confirm
import floor
import measure
import mutate
import sample
import score


class Tests(unittest.TestCase):
    def setUp(self):
        cache = tempfile.TemporaryDirectory()
        self.addCleanup(cache.cleanup)
        self.root = Path(cache.name)
        (self.root / "src").mkdir()
        self.file = self.root / "src/demo.rs"
        self.good = "// λ\nfn alpha(){ sink(&a); }\nfn beta(){ sink(&b); }\n".encode()
        self.file.write_bytes(self.good)
        self.rows = mutate.proposals(self.root, "fiction")["call"]
        self.rows.sort(key=lambda r: r["offset"])
        for row in self.rows:
            row["errors"] = [[row["file"], row["line"], 18, "E0382"]]

    def test_independent_recheck(self):
        first, second = self.rows
        start = second["offset"] - 1
        fix = dict(file=second["file"], start=start, end=start, before="", replacement="&")
        standalone = list(confirm.isolated(self.rows, second, [fix]))
        changed = score.after(self.root, [second], standalone)
        self.assertEqual(changed, {})
        self.assertEqual(confirm.confirm(self.root, [], second, changed), ("reference", True))
        second["hints"] = []
        with patch("sample.check", return_value=(0.5, [{"level": "error"}])):
            self.assertEqual(
                confirm.confirm(self.root, [], second, {"src/demo.rs": b""}),
                ("additional_check", False),
            )
        self.assertEqual(self.file.read_bytes(), self.good)

    def test_isolation(self):
        with self.assertRaises(RuntimeError):
            with collect.changes(self.root, self.rows):
                self.assertEqual(self.file.read_bytes(), self.good.replace(b"&", b""))
                raise RuntimeError()
        self.assertEqual(self.file.read_bytes(), self.good)

    def test_distinct_functions(self):
        self.assertEqual(measure.batches(self.root, self.rows, 5), [self.rows])
        same = self.rows[0].copy()
        same["id"] = "other"
        self.assertEqual(
            measure.batches(self.root, [self.rows[0], same], 5), [[self.rows[0]], [same]]
        )
        self.assertEqual(len(measure.batches(self.root, self.rows, 1)), 2)

    def test_partition(self):
        cases = [dict(id=str(n)) for n in range(13)]
        with patch("verify.eligible", return_value=cases):
            hold = floor.select("test", "holdout")
            dev = floor.select("test", "dev")
            cases.reverse()
            self.assertEqual(hold, floor.select("test", "holdout"))
            self.assertEqual(len(hold), 5)
            self.assertEqual(hold + dev, floor.select("test", "all"))

    def test_score_uses_frequency_and_real_order(self):
        def case(row, start, compiler):
            file = row["file"]
            put = dict(file=file, start=start, end=start, before="", replacement="&")
            clone = dict(
                file=file, start=start + 1, end=start + 1, before="", replacement=".clone()"
            )
            copy = {"origin": "rustc", "family": 0, "class": 4, "edits": [clone], "check": "ok"}
            borrow = {"origin": "borrowmap", "family": 1, "class": 0, "edits": [put], "check": "ok"}
            return dict(
                code="E0382",
                kind="move",
                pins=[dict(primary=True, file=file, line=row["line"], col=18)],
                fixes=[dict(borrow, check="partial"), borrow, copy],
                suggestions=[dict(edits=[put])] if compiler else [],
            )

        first, second = self.rows
        record = dict(
            report=dict(
                cases=[
                    case(first, first["offset"], True),
                    case(second, second["offset"] - 1, False),
                ]
            ),
            check=0.25,
            cli=2.25,
        )
        scores = list(score.scores(self.root, "k", self.rows, record, 1))
        hints = floor.stats([v for i, v in scores if i == 0])
        full = floor.stats([v for i, v in scores if i == 1])
        self.assertEqual((hints["worse"], hints["cheapest"]), (2, 0))
        self.assertEqual(
            (full["read"], full["offered"], full["cheapest"], full["new"], full["exact"]),
            (2, 2, 2, 1, 2),
        )
        self.assertEqual((full["wait_n"], full["wait_median_s"]), (1, 2.0))

    def test_all_hint_marks(self):
        edit = dict(
            file_name="src/demo.rs",
            byte_start=self.rows[0]["offset"],
            byte_end=self.rows[0]["offset"],
            suggested_replacement="&",
            suggestion_applicability="MaybeIncorrect",
        )
        problem = dict(
            message="moved",
            code={"code": "E0382"},
            spans=[dict(file_name="src/demo.rs", line_start=2, column_start=18, is_primary=True)],
            children=[dict(spans=[edit]), dict(spans=[dict(edit, suggested_replacement="!")])],
        )
        with patch("sample.check", side_effect=[(1, [problem]), (2, [problem])]):
            record = sample.trial(self.root, [], self.rows[0])
        self.assertEqual([x["status"] for x in record["hints"]], ["ok", "rejected"])
        self.assertEqual(self.file.read_bytes(), self.good)


if __name__ == "__main__":
    unittest.main()
