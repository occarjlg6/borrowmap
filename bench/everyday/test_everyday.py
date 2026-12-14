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
            copy = {"origin": "rustc", "family": 0, "class": 0, "number": 2, "edits": [clone], "check": "ok"}
            borrow = {"origin": "borrowmap", "family": 1, "class": 5, "number": 1, "edits": [put], "check": "ok"}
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

    def test_independent_token_cost(self):
        cost = score.cost

        def measure(a, b):
            return cost.measure([dict(before=a, replacement=b)])

        self.assertEqual(measure("", ".clone()"), (4, True))
        self.assertEqual(measure("", ".to_owned()"), (4, True))
        self.assertEqual(measure("v", "Arc::clone(&v)"), (5, True))
        self.assertEqual(measure("String", "&str"), (2, False))
        self.assertEqual(measure("v.into_iter()", "v.iter()"), (0, False))
        self.assertEqual(measure("m.get(k)", "m.entry(k)"), (3, False))
        self.assertEqual(measure("", 'println!(".clone()");'), (cost.UNRATED, False))
        self.assertEqual(measure("foo(); bar();", "bar(); foo();"), (cost.UNRATED, False))
        # Two edits are one swap even when both use plausible but dishonest metadata.
        edits = [dict(before="inc();", replacement="read();", start=0, kind="Borrow", **{"class":0}),
                 dict(before="read();", replacement="inc();", start=10, kind="Borrow", **{"class":0})]
        self.assertEqual(cost.classify(edits), cost.UNRATED)
        self.assertFalse(score.offered(dict(check="ok", number=None)))

    def test_structural_extractions_are_not_free(self):
        cost = score.cost
        initial = dict(before="", replacement="let ix = v.len() - 1;", start=1)
        replace = dict(before="v.len()-1", replacement="ix", start=2)
        self.assertEqual(cost.classify([replace, initial]), cost.STRUCTURE)
        self.assertEqual(cost.classify([initial, dict(replace, replacement="x")]), cost.UNRATED)
        self.assertEqual(cost.classify([initial, dict(replace, file="other.rs")]), cost.UNRATED)
        self.assertEqual(cost.classify([dict(initial, replacement="let ix = v.clone();"), replace]), cost.COPY)
        self.assertEqual(cost.classify([dict(initial, replacement="*"), dict(replace, before="*", replacement="")]), cost.STRUCTURE)
        self.assertEqual(cost.classify([dict(initial, replacement=".take()"), dict(replace, before="v.take();", replacement="")]), cost.STRUCTURE)
        self.assertEqual(cost.classify([dict(initial, replacement=" + Send")]), cost.SIGNATURE)
        self.assertEqual(cost.classify([dict(initial, replacement="v.first().copied()")]), cost.STRUCTURE)
        self.assertEqual(cost.classify([dict(initial, replacement='r#"a".clone()"#')]), cost.UNRATED)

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
