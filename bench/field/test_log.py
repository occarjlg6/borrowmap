"""Synthetic, disposable records only. Never open the developer's study."""
import datetime as dt
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import log


class StudyTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        home = Path(temp.name)
        self.enterContext(patch.object(log, "PRIVATE", home / "private"))
        self.day = dt.date(2026, 1, 1)
        self.report = home / "sensitive-project.json"
        self.report.write_text(json.dumps({
            "schema": 3, "workspace": "/sensitive-project",
            "cases": [
                {"code": "E0502", "id": "sensitive-name", "fixes": [
                    {"class": 0, "check": "partial"},
                    {"class": 0, "check": "ok", "patch": "sensitive-source",
                     "edits": [{"before": "String", "replacement": "&str"}]},
                    {"class": 0, "check": "ok", "edits": [{"before": "", "replacement": ".clone()"}]},
                ]},
                {"code": "E0382", "fixes": [{"class": 0, "check": "ok", "edits": [{"before": "", "replacement": ".clone()"}]}]},
                {"code": "E0507", "fixes": [{"class": 0, "check": "rejected"}]},
            ],
        }))

    def invoke(self, *args):
        return log.run(log.parser().parse_args(args), self.day)

    def add(self, incident, num, *options, rank=2, insight="yes"):
        return self.invoke("add", incident, str(self.report), "--case", str(num),
                           "--chosen", "release earlier", "--class", str(rank),
                           "--rustc", "no", "--insight", insight, *options)

    def test_schema_four_only_counts_available_edits(self):
        report = json.loads(self.report.read_text())
        report['schema'] = 4
        report['cases'][0]['fixes'][1]['tier'] = 'blocked'
        report['cases'][0]['fixes'][2].update(number=1, tier='local')
        self.report.write_text(json.dumps(report))
        self.assertEqual(log.first_accepted(self.report, 1), ('E0502', 4))
        self.assertEqual(log.first_accepted(self.report, 2), ('E0382', None))

    def test_independent_cost_and_blocked_results(self):
        report = json.loads(self.report.read_bytes())
        report["schema"] = 4
        fixes = report["cases"][0]["fixes"]
        fixes[2]["number"] = 1
        self.report.write_text(json.dumps(report))
        self.assertEqual(log.first_accepted(self.report, 1), ("E0502", 4))
        fixes[2]["edits"] = [{"before": "f();g();", "replacement": "g();f();"}]
        self.report.write_text(json.dumps(report))
        self.assertEqual(log.first_accepted(self.report, 1), ("E0502", 6))

    def test_metrics_and_projection(self):
        self.invoke("start")
        self.add("a", 1, "--changed", "--check-seconds", "2", "--borrowmap-seconds", "5")
        self.add("a", 2, "--changed")
        self.add("a", 3)
        self.invoke("add", "a", "--missed", "E0505", "--chosen", "borrow",
                    "--class", "0", "--insight", "no")
        self.invoke("add", "b", str(self.report), "--chosen", "change callee",
                    "--class", "2", "--rustc", "yes", "--insight", "no",
                    "--voluntary", "--check-seconds", "3", "--borrowmap-seconds", "4")
        result = self.invoke("summary")
        for key, n in {"errors": 5, "Read": 4, "Offered": 3, "Cheapest": 2, "Worse": 1,
                       "New": 1, "Wait": 2.0, "timed_incidents": 2}.items():
            self.assertEqual(result[key], n)
        self.assertEqual(result["gate1"]["changed_edits"], 1)
        self.assertEqual(result["gate1"]["voluntary_returns"], 1)
        self.assertEqual(json.loads((log.PRIVATE / "metrics.json").read_bytes()), result)
        for file in log.PRIVATE.iterdir():
            self.assertNotIn(b"sensitive", file.read_bytes())

    def test_gate_requires_real_incidents_and_elapsed_time(self):
        self.assertEqual(self.invoke("summary")["gate1"]["status"], "not started")
        self.assertIsNone(self.invoke("start")["Wait"])
        with self.assertRaises(ValueError):
            self.add("a", 1, "--voluntary")
        self.add("a", 1, "--changed")
        self.add("b", 1, "--changed", "--voluntary")
        self.add("c", 1, "--changed")
        self.assertEqual(self.invoke("summary")["gate1"]["status"], "observing")
        self.day += dt.timedelta(days=14)
        self.assertEqual(self.invoke("summary")["gate1"]["status"], "go signal")

    def test_no_opportunity_is_not_a_stop_signal(self):
        self.invoke("start")
        self.day += dt.timedelta(days=14)
        self.assertEqual(self.invoke("summary")["gate1"]["status"], "observing")
        self.add("a", 3, insight="no")
        self.assertEqual(self.invoke("summary")["gate1"]["status"], "stop signal")

    def test_refuse_duplicates_unsafe_aliases_invalid_reports_and_bad_times(self):
        self.invoke("start")
        self.add("a", 1, "--check-seconds", "1", "--borrowmap-seconds", "2")
        for action in [
            lambda: self.invoke("start"),
            lambda: self.add("a", 1),
            lambda: self.add("../outside", 1),
            lambda: self.add("a", 2, "--check-seconds", "1", "--borrowmap-seconds", "3"),
            lambda: self.add("b", 1, "--borrowmap-seconds", "nan", "--check-seconds", "1"),
            lambda: self.add("b", 4),
        ]:
            with self.assertRaises(ValueError):
                action()
        self.report.write_text('{"schema":3,"audit":true,"cases":[]}')
        with self.assertRaises(ValueError):
            self.add("b", 1)
        self.assertEqual(self.invoke("summary")["errors"], 1)


if __name__ == "__main__":
    unittest.main()
