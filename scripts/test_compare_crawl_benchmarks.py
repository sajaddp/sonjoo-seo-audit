#!/usr/bin/env python3
"""Unit tests for the Crawl Benchmark Lab comparator and repeated-run gate."""
from contextlib import redirect_stdout
from copy import deepcopy
import io
import unittest

from compare_crawl_benchmarks import compare, gate, selected_cases


def report():
    return {"schemaVersion": 1, "fixtureVersion": 1, "seed": 77, "profile": "baseline",
            "environment": {"build": "release", "fingerprint": "reference", "lockfileSha256": "lock"},
            "cases": [{"id": "workload", "status": "passed", "pages": 1000, "rules": "all-default",
                       "statistics": {"collectionSeconds": {"min": 8, "median": 9, "max": 10}},
                       "samples": [{"correctness": {"eligiblePages": 1000}, "measurement": {"collectionSeconds": value}}
                                   for value in (8, 9, 10)]}]}


class ComparisonTests(unittest.TestCase):
    def result(self, baseline, candidate, thresholds=None):
        with redirect_stdout(io.StringIO()) as text:
            status = compare(baseline, candidate, thresholds)
        return status, text.getvalue()

    def test_identical_runs_are_comparable(self):
        old = report()
        self.assertEqual(self.result(old, deepcopy(old))[0], 0)

    def test_incompatible_environment_and_correctness_are_failures(self):
        old, changed = report(), report()
        changed["environment"]["fingerprint"] = "different machine"
        self.assertIn("incomparable", self.result(old, changed)[1])
        changed = report()
        changed["cases"][0]["samples"][0]["correctness"]["eligiblePages"] -= 1
        status, text = self.result(old, changed)
        self.assertEqual(status, 1)
        self.assertIn("correctness differs", text)

    def test_missing_evidence_configuration_and_requested_metric_are_rejected(self):
        baseline, candidate = report(), report()
        for artifact in (baseline, candidate):
            for sample in artifact["cases"][0]["samples"]:
                sample.pop("correctness")
        self.assertEqual(self.result(baseline, candidate)[0], 1)
        baseline, candidate = report(), report()
        for sample in baseline["cases"][0]["samples"]:
            sample["measurement"]["configuration"] = {"delay": 100}
        for sample in candidate["cases"][0]["samples"]:
            sample["measurement"]["configuration"] = {"delay": 0}
        self.assertIn("effective worker configuration", self.result(baseline, candidate)[1])
        self.assertEqual(self.result(report(), report(), {"peakRssBytes": .10})[0], 1)

    def test_incomplete_result_is_never_compared_as_passed(self):
        new = report()
        new["cases"][0]["status"] = "blocked"
        self.assertEqual(self.result(report(), new)[0], 1)

    def test_regression_requires_every_sample_to_exceed_the_baseline_range(self):
        old, new = report(), report()
        for sample in new["cases"][0]["samples"]:
            sample["measurement"]["collectionSeconds"] = 13
        self.assertEqual(self.result(old, new)[0], 0)
        self.assertEqual(self.result(old, new, {"collectionSeconds": .20})[0], 1)
        new["cases"][0]["samples"][0]["measurement"]["collectionSeconds"] = 11
        self.assertEqual(self.result(old, new, {"collectionSeconds": .20})[0], 0)
        fast = {"samples": [{"uniquePagesPerSecond": 80} for _ in range(3)]}
        self.assertTrue(gate("uniquePagesPerSecond", .10, {"min": 100}, fast))

    def test_filtering_selects_only_known_case_ids(self):
        old = report()
        old["cases"].append({"id": "fixture-limited", "status": "inconclusive"})
        self.assertEqual(self.result(selected_cases(old, ["workload"]), report())[0], 0)
        with self.assertRaises(ValueError):
            selected_cases(old, ["unknown"])


if __name__ == "__main__":
    unittest.main()
