"""Guard the evidence pipeline with synthetic records, never protected examples."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import evaluate
from scale.run import tails


class EvidenceTests(unittest.TestCase):
    def test_safety_matrix_preserves_all_review_labels(self):
        names = {f"C{i:02}" for i in range(1, 56)}
        names.remove("C48")
        names.update({"C12b", "C14b", "C30b", "C45b", "C45c", "C45d", "C48b", "R14", "links"})
        self.assertEqual(len(names), len(evaluate.ALL_CASES))
        self.assertEqual(names, set(evaluate.ALL_CASES))

    def test_duplicates_toolchains_and_missing_tests_fail_closed(self):
        rows = [dict(id=str(n), read=True, offered=True, compiles=True,
                     behavior="passed", qualified=True) for n in range(2)]
        panel = dict(binary="build", panel="reductions", rubric=evaluate.RUBRIC, rustc="compiler",
                     rows=rows, counts=dict(errors=2, offered=2, read=2, behavior_passed=2,
                                            regressions=0, novel_within_cost_and_tested=2))
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "panel.json"

            def check(data):
                path.write_text(json.dumps(data))
                return evaluate.contracts(path, "reductions", 2, "build", "compiler")

            self.assertEqual(check(panel), panel)
            for record in [dict(panel, binary="older"), dict(panel, rustc="other"),
                           dict(panel, rubric="reported-by-generator"), dict(panel, rows=rows * 2),
                           dict(panel, rows=[rows[0], rows[0]]),
                           dict(panel, rows=[rows[0], dict(rows[1], behavior="no_offer")]),
                           dict(panel, rows=[rows[0], dict(rows[1], compiles=False)])]:
                with self.assertRaises(ValueError):
                    check(record)

    def test_quickfix_unknowns_are_excluded(self):
        rows = [dict(id=i, qualified=True, after_sha256="hash") for i in range(5)]
        observed = [dict(id=i, matched=i != 1, unsupported=int(i == 2),
                         edits=["hash"] if i == 3 else []) for i in reversed(range(5))]
        panel = dict(corpus="sample", rows=rows)
        obs = dict(corpus="sample", version="test", rows=observed)
        self.assertEqual(evaluate.quickfix_comparison(panel, obs),
                         dict(analyzer="test", comparable=3, with_edit=1,
                              identical_after=1, qualified_distinct=2))
        for invalid in [dict(obs, corpus="another"), dict(obs, rows=observed[1:]),
                        dict(obs, rows=observed + observed)]:
            with self.assertRaises(ValueError):
                evaluate.quickfix_comparison(panel, invalid)

    def test_before_and_after_require_the_same_inputs_but_retain_old_failure(self):
        row = dict(id="case", read=True, offered=True, compiles=True, behavior="test_failed", qualified=False)
        old = dict(binary="old", panel="reductions", corpus="sample", rubric=evaluate.RUBRIC, rustc="compiler",
                   rows=[row], counts=dict(errors=1, offered=1, read=1, behavior_passed=0,
                                           regressions=1, novel_within_cost_and_tested=0))
        candidate = dict(old, binary="current")
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            path = folder / "original-reductions.json"
            path.write_text(json.dumps(old))
            with self.assertRaises(ValueError):
                evaluate.contracts(path, "reductions", 1, "old", "compiler")
            baseline = evaluate.previous_run(folder, [candidate], "compiler")
            self.assertEqual(baseline["reductions"]["regressions"], 1)
            for changed in [old, dict(candidate, corpus="another"), dict(candidate, rows=[dict(row, id="B")])]:
                with self.assertRaises(ValueError):
                    evaluate.previous_run(folder, [changed], "compiler")

    def test_review_quick_fixes_cannot_score_unsupported_edits_or_duplicate_cases(self):
        ids = evaluate.overlap.ELIGIBLE
        self.assertEqual(len(set(ids)), 55)
        rows = [dict(id=key, matched=n != 1, unsupported=int(n == 2), offered=n != 4,
                     after_sha256="hash", cross_document=n == 3, edits=["hash"]) for n, key in enumerate(ids)]
        counts = dict(cases=55, matched=54, comparable=52, with_edit=52, offered=51, same_after=51)
        panel = dict(rows=rows, counts=counts, binary="build", version="server")
        self.assertEqual(evaluate.review_overlap(panel, "build", "server"), {"analyzer": "server", **counts})
        for bad in [dict(panel, binary="different"), dict(panel, version="v0"),
                    dict(panel, rows=rows[:-1] + [rows[0]]), dict(panel, counts=dict(counts, same_after=52))]:
            with self.assertRaises(ValueError):
                evaluate.review_overlap(bad, "build", "server")

    def test_published_archive_and_round_trip_must_match(self):
        timing = {k: {"n": 20} for k in ("check", "borrowmap", "show")}
        row = dict(package=evaluate.published.NAME, sha256=evaluate.published.SHA256,
                   restored=True, package_files=2, latency=timing, runs=[])
        def check(sample):
            data = dict(binary="candidate", rustc="compiler", samples={"W6": sample})
            return evaluate.published_package(data, "candidate", "compiler")

        self.assertNotIn("runs", check(row))
        for bad in [dict(row, package="other"), dict(row, sha256="changed"),
                    dict(row, restored=False), dict(row, package_files=0),
                    dict(row, latency=dict(timing, show={"n": 1}))]:
            with self.assertRaises(ValueError):
                check(bad)
        with self.assertRaises(ValueError):
            evaluate.published.verify(b"unexpected archive")

    def test_project_panel_keeps_no_offers_in_the_denominator(self):
        def panel(passed, qualified):
            return dict(counts=dict(errors=10, behavior_passed=passed,
                                    novel_within_cost_and_tested=qualified))

        low = evaluate.production_sample(panel(5, 4), panel(6, 4))
        self.assertEqual(low, dict(cases=20, behavior_passed=11, qualified=8,
                                   required=9, meets_45_percent=False))
        self.assertTrue(evaluate.production_sample(panel(5, 4), panel(6, 5))["meets_45_percent"])
        with self.assertRaises(ValueError):
            evaluate.production_sample(panel(10, 10))

    def test_p95_nearest_rank_separates_first_run(self):
        rows = [("first-broken", dict(time_s=2000))]
        for label in ["borrowmap", "check", "show"]:
            rows.extend((label, dict(time_s=n)) for n in range(20, 0, -1))
        self.assertEqual(tails(rows)["borrowmap"], dict(n=20, p95_s=19))

    def test_each_scale_budget_is_binding(self):
        def row():
            return dict(medians=dict(borrowmap=dict(time_s=.3, rustc=6),
                                     clean=dict(time_s=.2, scratch_mb=0),
                                     show=dict(time_s=.01, rustc=0),
                                     **{"first-broken": dict(first_output_s=.2, time_s=.9, scratch_mb=2)}))
        rows = {f"W{i}": row() for i in range(1, 6)}
        self.assertTrue(all(evaluate.scale_targets(rows).values()))
        for case, step, field, value in [("W1", "borrowmap", "rustc", 7),
                                         ("W2", "show", "rustc", 1),
                                         ("W3", "borrowmap", "time_s", 2.4),
                                         ("W4", "clean", "scratch_mb", 1),
                                         ("W4", "first-broken", "time_s", 1.8),
                                         ("W4", "first-broken", "scratch_mb", 10),
                                         ("W5", "borrowmap", "time_s", 2)]:
            changed = row()
            changed["medians"][step][field] = value
            self.assertFalse(all(evaluate.scale_targets({**rows, case: changed}).values()))
        with self.assertRaises(ValueError):
            evaluate.scale_targets({"W1": row()})
