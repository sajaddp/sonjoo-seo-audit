#!/usr/bin/env python3
"""Compare matched Sonjoo Crawl Benchmark Lab reports (stdlib only)."""
import argparse
import json
import math
from pathlib import Path
import sys

SCHEMA = 1
METRICS = {
    "uniquePagesPerSecond": "higher",
    "auditPagesPerSecond": "higher",
    "requestsPerSecond": "higher",
    "collectionRequestsPerSecond": "higher",
    "analysisRequestsPerSecond": "higher",
    "collectionSeconds": "lower",
    "analysisSeconds": "lower",
    "storageSeconds": "lower",
    "endToEndSeconds": "lower",
    "checkpointSeconds": "lower",
    "resumeSeconds": "lower",
    "controlSeconds": "lower",
    "peakRssBytes": "lower",
    "cpuSeconds": "lower",
    "peakDiskBytes": "lower",
    "reportBytes": "lower",
    "snapshotBytes": "lower",
    "databaseBytes": "lower",
}
CASE_KEYS = ("pages", "scenario", "mode", "policy", "concurrency", "effectivePerHostConcurrency", "rules", "budget")


def load(path):
    return json.loads(path.read_text())


def measurement(run, key):
    if key in run:
        return run[key]
    if key in run.get("measurement", {}):
        return run["measurement"][key]
    if key in run.get("recovery", {}):
        return run["recovery"][key]
    processes = run.get("processes", {}).values()
    if key == "cpuSeconds":
        return sum(p["cpuUserSeconds"] + p["cpuSystemSeconds"] for p in processes)
    return max((p[key] for p in processes if key in p), default=None)


def comparable(old, new):
    fields = [key for key in ("schemaVersion", "fixtureVersion", "seed", "profile") if old[key] != new[key]]
    fields.extend(f"environment.{key}" for key in ("fingerprint", "build", "lockfileSha256", "fixtureSha256")
                  if old["environment"].get(key) != new["environment"].get(key))
    return fields


def selected_cases(report, ids):
    chosen = [case for case in report["cases"] if case["id"] in ids]
    if {case["id"] for case in chosen} != set(ids):
        raise ValueError("a selected workload is missing from the report")
    return {**report, "cases": chosen}


def configuration(run):
    measured = run.get("measurement", {})
    config = measured.get("configuration")
    if config is None:
        return None
    stable = dict(config)
    stable.pop("_runtime", None)  # Contains only the ephemeral fixture origin in these artifacts.
    options = {key: value for key, value in measured.get("options", {}).items() if key != "url"}
    return stable, options


def gate(metric, tolerance, old_stats, candidate):
    samples = [measurement(run, metric) for run in candidate["samples"]]
    if len(samples) < 3 or any(type(sample) not in (int, float) or not math.isfinite(sample) for sample in samples):
        raise ValueError(f"{metric} requires at least three valid samples")
    if METRICS[metric] == "higher":
        return all(sample < old_stats["min"] * (1 - tolerance) for sample in samples)
    return all(sample > old_stats["max"] * (1 + tolerance) for sample in samples)


def compare(old, new, thresholds=None):
    if old["schemaVersion"] != SCHEMA or new["schemaVersion"] != SCHEMA:
        raise ValueError("unsupported benchmark result schema")
    mismatch = comparable(old, new)
    old_cases = {case["id"]: case for case in old["cases"]}
    new_cases = {case["id"]: case for case in new["cases"]}
    if len(old_cases) != len(old["cases"]) or len(new_cases) != len(new["cases"]):
        raise ValueError("duplicate case IDs")
    failed = False
    compared_thresholds = set()
    for case_id in sorted(old_cases.keys() | new_cases.keys()):
        before, after = old_cases.get(case_id), new_cases.get(case_id)
        print(f"\n{case_id}")
        if not before or not after:
            print("  incomparable: workload differs between reports")
            failed = True
            continue
        bad = before["status"] != "passed" or after["status"] != "passed"
        print(f"  status {before['status']} -> {after['status']}")
        failed |= bad
        old_correctness = [run.get("correctness") for run in before["samples"]]
        new_correctness = [run.get("correctness") for run in after["samples"]]
        if not bad and (not old_correctness or not new_correctness
                        or not isinstance(old_correctness[0], dict) or not old_correctness[0]
                        or any(item != old_correctness[0] for item in old_correctness + new_correctness)):
            print("  FAIL: recorded correctness differs")
            failed = True
        same_rules = all(run.get("measurement", {}).get("auditRuleCoverage") == before["samples"][0].get("measurement", {}).get("auditRuleCoverage")
                         for run in before["samples"] + after["samples"]) if before["samples"] else False
        different = mismatch + [key for key in CASE_KEYS if before.get(key) != after.get(key)]
        samples = before["samples"] + after["samples"]
        if samples and any(configuration(run) != configuration(samples[0]) for run in samples[1:]):
            different.append("effective worker configuration")
        if not same_rules:
            different.append("audit rule coverage")
        if different:
            print("  incomparable: " + ", ".join(different))
            failed = True
        if bad or different:
            continue
        for metric, direction in METRICS.items():
            left, right = before["statistics"].get(metric), after["statistics"].get(metric)
            if not left or not right:
                if thresholds and metric in thresholds and (left or right):
                    print(f"  FAIL: missing threshold metric {metric}")
                    failed = True
                continue
            old_value, new_value = left["median"], right["median"]
            delta = new_value - old_value
            relative = f"{delta / old_value:+.2%}" if old_value else "n/a"
            print(f"  {metric}: {old_value:.3f} -> {new_value:.3f} ({delta:+.3f}; {relative}; {direction} is better)")
            if thresholds and metric in thresholds:
                compared_thresholds.add(metric)
                if gate(metric, thresholds[metric], left, after):
                    print("    FAIL: every candidate sample exceeds the threshold beyond the baseline range")
                    failed = True
    if missing := set(thresholds or {}) - compared_thresholds:
        print("FAIL: no comparable measurements for " + ", ".join(sorted(missing)))
        failed = True
    return 1 if failed or not old_cases or not new_cases else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--case", action="append", help="compare only this workload ID (repeatable)")
    parser.add_argument("--thresholds", type=Path, help="JSON object mapping measured metric names to approved relative tolerances")
    args = parser.parse_args()
    try:
        old, new = load(args.baseline), load(args.candidate)
        if args.case:
            old, new = selected_cases(old, args.case), selected_cases(new, args.case)
        thresholds = load(args.thresholds) if args.thresholds else None
        if thresholds is not None:
            if not thresholds or not isinstance(thresholds, dict) or any(
                    name not in METRICS or type(tolerance) not in (int, float) or not 0 <= tolerance < 1
                    for name, tolerance in thresholds.items()):
                raise ValueError("thresholds must be a non-empty object of supported metrics with tolerances in [0, 1)")
            if any(report["environment"].get("runner") != "local" for report in (old, new)):
                raise ValueError("performance thresholds require a controlled reference machine, not shared hosted runners")
        return compare(old, new, thresholds)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        parser.exit(2, f"invalid benchmark comparison: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
