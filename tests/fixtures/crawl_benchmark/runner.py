#!/usr/bin/env python3
"""Isolate, measure and validate production crawl workers."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
from http.client import HTTPException
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, build_opener

from generator import PROFILES, Site, check_count, definitions, node

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MIB = 2 ** 20
SAMPLE_SECONDS = 0.20
DATA = definitions()
OPENER = build_opener(ProxyHandler({}))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def command(*args):
    return subprocess.run(args, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          check=True, cwd=ROOT, timeout=20).stdout.strip()


def memory_limit():
    if sys.platform == "darwin":
        return int(command("sysctl", "-n", "hw.memsize"))
    mem = int(re.search(r"^MemTotal:\s+(\d+)", Path("/proc/meminfo").read_text(), re.M)[1]) * 1024
    cgroup_limit = Path("/sys/fs/cgroup/memory.max")
    if cgroup_limit.is_file():
        raw = cgroup_limit.read_text().strip()
        if raw.isdecimal():
            mem = min(mem, int(raw))
    return mem


def environment(build, profile):
    machine = {"architecture": platform.machine(), "os": platform.system(), "osVersion": platform.release(),
               "logicalCores": os.cpu_count(), "python": platform.python_version()}
    if sys.platform.startswith("linux"):
        cpu = re.search(r"^model name\s*:\s*(.+)", Path("/proc/cpuinfo").read_text(), re.M)
        machine["cpu"] = cpu[1] if cpu else platform.processor() or platform.machine()
    elif sys.platform == "darwin":
        machine["cpu"] = command("sysctl", "-n", "machdep.cpu.brand_string")
    if sys.platform.startswith("linux") or sys.platform == "darwin":
        machine["ramBytes"] = memory_limit()
    chromium = None
    browser_error = None
    if profile == "rendered":
        executable = os.environ.get("SONJOO_CHROMIUM")
        if executable and Path(executable).is_file():
            try:
                chromium = command(executable, "--version")
            except (OSError, subprocess.SubprocessError) as error:
                browser_error = f"Chromium capability check failed: {type(error).__name__}"
    machine.update({"rust": command("rustc", "-Vv"), "build": build, "chromium": chromium,
                    "sampler": {"rss": "simultaneous process-group RSS from ps (KiB)", "intervalSeconds": SAMPLE_SECONDS,
                                "cpu": "wait4 child and descendants reaped by it"},
                    "runner": "github-hosted" if os.environ.get("GITHUB_ACTIONS") == "true" else "local"})
    fingerprint = hashlib.sha256(json.dumps(machine, sort_keys=True).encode()).hexdigest()
    return {**machine, "fingerprint": fingerprint, "commit": command("git", "rev-parse", "HEAD"),
            "lockfileSha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
            "fixtureSha256": hashlib.sha256((HERE / "generator.py").read_bytes() + (HERE / "scenarios.json").read_bytes()).hexdigest(),
            "implementationSha256": source_fingerprint(),
            "browserCapabilityError": browser_error,
            "trackedChanges": bool(command("git", "status", "--short"))}


def source_fingerprint():
    digest = hashlib.sha256()
    paths = [ROOT / "Cargo.lock", ROOT / "Cargo.toml", ROOT / "tests/crawl_benchmark.rs", HERE / "generator.py", HERE / "runner.py", HERE / "scenarios.json"]
    paths.extend((ROOT / "src").rglob("*.rs"))
    paths.extend(path for path in (ROOT / "assets" / "audit").rglob("*") if path.is_file())
    for path in sorted(paths):
        digest.update(str(path.relative_to(ROOT)).encode() + b"\0" + path.read_bytes() + b"\0")
    return digest.hexdigest()


def fetch(url):
    with OPENER.open(url, timeout=8) as response:
        return response.read()


def fixture_stats(origin):
    return json.loads(fetch(origin + "/__stats"))


def disk_bytes(directory):
    total = 0
    for path in directory.rglob("*"):
        try:
            if path.is_file():
                total += path.stat().st_size
        except FileNotFoundError:
            continue  # SQLite WAL and atomic temporary files can disappear while sampled.
    return total


def group_rss(*groups):
    counts = Counter()
    listing = subprocess.run(["ps", "-axo", "pgid=,rss="], text=True, stdout=subprocess.PIPE,
                             check=True, timeout=4).stdout
    for line in listing.splitlines():
        group, rss = map(int, line.split())
        if group in groups:
            counts[group] += rss * 1024
    return counts


def reap(process):
    pid, status, usage = os.wait4(process.pid, os.WNOHANG)
    if not pid:
        return None
    process.returncode = os.waitstatus_to_exitcode(status)
    return usage


def stop_group(process):
    # Reap the process leader and then clear any remaining members of its group.
    usage = None
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(process.pid, sig)
        except ProcessLookupError:
            break
        if process.returncode is None:
            try:
                usage = wait_child(process, 2)
            except TimeoutError:
                continue
    return wait_child(process, 2) if process.returncode is None else usage


def wait_child(process, seconds):
    deadline = time.monotonic() + seconds
    while not (usage := reap(process)):
        if time.monotonic() >= deadline:
            raise TimeoutError("child did not exit")
        time.sleep(0.02)
    return usage


@contextmanager
def fixture(site, log_dir):
    ready = log_dir / "fixture.ready"
    state = {"peakRssBytes": 0}
    with ready.open("w") as out, (log_dir / "fixture.log").open("w") as err:
        process = subprocess.Popen([sys.executable, "-B", str(HERE / "generator.py"), "serve", site.name, str(site.size)],
                                   stdout=out, stderr=err, start_new_session=True)
        started = time.monotonic()
        try:
            while time.monotonic() - started < 10:
                origin = ready.read_text().strip()
                if re.fullmatch(r"http://127\.0\.0\.1:\d+", origin) and fetch(origin + "/__ready") == b"ready":
                    yield origin, process.pid, state
                    break
                require(process.poll() is None, "fixture exited before readiness")
                time.sleep(0.025)
            else:
                raise TimeoutError("fixture readiness timed out")
        finally:
            usage = stop_group(process)
            if usage:
                state.update(cpuUserSeconds=usage.ru_utime, cpuSystemSeconds=usage.ru_stime,
                             lifetimeSeconds=time.monotonic() - started)


def process_high_water(pid):
    """Linux high-water mark for this executable alone, excluding reaped children."""
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmHWM:"):
                return int(line.split()[1]) * 1024
    except OSError:
        pass
    return 0


def observed_process(args, work, budget, logfile, fixture_group=0, fixture_resources=None, env=None):
    peak_rss = peak_disk = process_hwm = 0
    reason = None
    usage = None
    started = time.monotonic()
    next_sample = started
    with logfile.open("w") as log:
        process = subprocess.Popen(args, cwd=work, env=env, stdout=log, stderr=log, start_new_session=True)
        try:
            while True:
                now = time.monotonic()
                if now >= next_sample:
                    process_hwm = max(process_hwm, process_high_water(process.pid))
                    rss = group_rss(process.pid, fixture_group)
                    peak_rss = max(peak_rss, rss[process.pid])
                    peak_disk = max(peak_disk, disk_bytes(work))
                    if fixture_resources is not None:
                        fixture_resources["peakRssBytes"] = max(fixture_resources["peakRssBytes"], rss[fixture_group])
                    next_sample = now + SAMPLE_SECONDS
                final_disk = disk_bytes(work) if (usage := reap(process)) else None
                if final_disk is not None:
                    peak_disk = max(peak_disk, final_disk)
                    break
                if now - started > budget["seconds"]:
                    reason = "wall-clock budget exceeded"
                elif peak_rss > budget["rssMiB"] * MIB:
                    reason = "process-tree RSS budget exceeded"
                elif peak_disk > budget["diskMiB"] * MIB:
                    reason = "isolated workspace disk budget exceeded"
                if reason:
                    break
                time.sleep(0.02)
        finally:
            stopped = stop_group(process)
            usage = usage or stopped
    wall = time.monotonic() - started
    if wall > budget["seconds"]:
        reason = reason or "wall-clock budget exceeded"
    sampled_rss = peak_rss
    leader_rss = (usage.ru_maxrss if sys.platform == "darwin" else usage.ru_maxrss * 1024) if usage else 0
    peak_rss = max(sampled_rss, leader_rss)
    if peak_rss > budget["rssMiB"] * MIB:
        reason = reason or "process-tree RSS budget exceeded"
    if peak_disk > budget["diskMiB"] * MIB:
        reason = reason or "isolated workspace disk budget exceeded"
    cpu = (usage.ru_utime + usage.ru_stime) if usage else None
    return {"wallSeconds": wall, "peakRssBytes": peak_rss, "sampledTreePeakRssBytes": sampled_rss,
            "sampledProcessHwmBytes": process_hwm or None,
            "leaderHighWaterRssBytes": leader_rss, "peakDiskBytes": peak_disk,
            "finalDiskBytes": disk_bytes(work), "cpuUserSeconds": usage.ru_utime if usage else None,
            "cpuSystemSeconds": usage.ru_stime if usage else None,
            "cpuCoresPercent": cpu / wall * 100 if cpu is not None else None,
            "exitCode": process.returncode, "limitReason": reason}


def validate_inventory(expected, actual, rendered=False):
    records = actual["records"]
    index = {row["path"]: row for row in expected["records"]}
    missing, extra = set(index) - set(records), set(records) - set(index)
    require(not (missing or extra), f"terminal inventory mismatch; missing={sorted(missing)[:6]}, extra={sorted(extra)[:6]}")
    require(not actual["frontier"] and not actual["crawlReport"]["stoppedByDeadline"], "crawl did not finish discovery")
    require(actual["attempted"] == len(index), "attempted inventory differs")
    require(actual["failures"] == sum(row["status"] == 0 for row in index.values()), "unexpected collection failures")
    docs = actual["documents"]
    require(set(docs) == {p for p, row in index.items() if row["status"] != 0}, "collected document set differs")
    broken_sources = {target: [] for target in expected["brokenSources"]}
    for source, doc in docs.items():
        for target in doc["links"]:
            if target in broken_sources:
                broken_sources[target].append(source)
    broken_sources = {target: sorted(sources) for target, sources in broken_sources.items()}
    require(broken_sources == expected["brokenSources"], "broken-link source inventory differs")
    for path, row in index.items():
        record = records[path]
        require(record["status"] == row["status"], f"terminal status mismatch for {path}: {record['status']}")
        require(row["source"] in record["sources"], f"missing discovery source for {path}")
        if path in docs:
            doc = docs[path]
            require(doc["status"] == row["status"], f"document status mismatch for {path}")
            require(doc["canonical"] == row["canonical"], f"canonical target mismatch for {path}")
            require(bool(doc["redirect"]) == bool(row["redirect"]), f"redirect chain mismatch for {path}")
            if row["redirect"]:
                require(urlsplit(doc["redirect"][-1]["url"]).path == row["redirect"], f"redirect destination mismatch for {path}")
            if rendered:
                require(doc["rendered"] and not doc["renderError"], f"Chromium did not render {path}: {doc['renderError']}")
    require(not set(expected["excluded"]) & set(records), "excluded URL collected")
    if expected["sitemapOnly"]:
        require(expected["sitemapOnly"] in actual["sitemap"], "sitemap-only URL missing from sitemap inventory")
    return {"terminalRecords": len(records), "eligiblePages": sum(row["eligible"] for row in index.values()),
            "missing": len(missing), "unexpected": len(extra), "discoveryCoverage": 1.0,
            "terminalStatuses": dict(Counter(str(row["status"]) for row in records.values())),
            "renderedPages": sum(doc["rendered"] for doc in docs.values()),
            "brokenLinkSources": broken_sources}


def title_finding(report, expected):
    def walk(value):
        if isinstance(value, dict):
            if value.get("ruleId") == "core-title-present":
                yield value
            else:
                for item in value.values():
                    yield from walk(item)
        elif isinstance(value, list):
            for item in value:
                yield from walk(item)
    needle = expected["titleMissing"]
    if needle:
        matches = [row for row in walk(report) if row.get("status") in ("fail", "warn")]
        require(any(needle in json.dumps(row) for row in matches), "missing seeded title failure with page evidence")
    return True


def validate_audit(expected, audit):
    scope = sorted(row["path"] for row in expected["records"])
    coverage = audit.get("pages") or [urlsplit(url).path for url in audit["coverage"]["pages"]]
    require(sorted(coverage) == scope, "audit coverage differs from fixture records")
    require(audit["crawledPages"] == len(scope), "audit record count differs")
    has_error = any(row["status"] == 0 for row in expected["records"])
    require(audit["completionState"] == ("completed-with-gaps" if has_error else "completed"), "audit completion state differs")
    require(audit["measuredPages"] == sum(row["status"] != 0 for row in expected["records"]), "audit measured scope differs")
    return title_finding(audit, expected)


def classified_requests(stats):
    counts = Counter()
    for key, count in stats["counts"].items():
        method, path = key.split(" ", 1)
        if path.startswith("/assets/"):
            purpose = "asset"
        elif "sitemap" in path or path == "/malformed.xml":
            purpose = "sitemap"
        elif path == "/robots.txt":
            purpose = "robots"
        elif path == "<other>" or path == "/llms.txt":
            purpose = "other-probes"
        else:
            purpose = "page"
        counts[f"{method} {purpose}"] += count
    return {**{k: v for k, v in stats.items() if k != "counts"}, "byMethodAndPurpose": dict(counts),
            "repeatedPathRequests": sum(max(0, count - 1) for count in stats["counts"].values())}


def check_requests(expected, stats, collection_only):
    for row in expected["records"]:
        path = row["path"]
        count = stats["counts"].get("GET " + path, 0)
        require(count >= 1, f"missing page collection request for {path}")
        if row["transient"]:
            require(count >= 2 and stats["statuses"].get(str(row["transient"])) == 1, f"retry evidence differs for {path}")
        if collection_only and row["status"] == 200 and path != "/" and not row["redirect"] and not row["transient"]:
            allowed = 2 if any(other["redirect"] == path for other in expected["records"][-6:]) else 1
            require(count == allowed, f"duplicate collection requests for {path}: {count}")
    for path in expected["excluded"]:
        require(not stats["counts"].get("GET " + path), f"excluded URL fetched: {path}")
    require(not any(key.endswith(" (query)") for key in stats["counts"]), "tracking query was requested")


def calibration(site, concurrency, log_dir):
    with fixture(site, log_dir) as (origin, group, resources):
        def request(path):
            start = time.monotonic()
            try:
                fetch(origin + path)
            except HTTPError:
                pass  # Synthetic retry and terminal status are part of this response mix.
            return time.monotonic() - start
        start = time.monotonic()
        with ThreadPoolExecutor(max_workers=concurrency) as pool:
            timings = sorted(pool.map(request, (node(i) for i in range(site.size))))
        elapsed = time.monotonic() - start
        stats = classified_requests(fixture_stats(origin))
        resources["peakRssBytes"] = group_rss(group)[group]
    return {"requestsPerSecond": stats["requests"] / elapsed, "wallSeconds": elapsed,
            "p95Seconds": timings[(len(timings) * 95 + 99) // 100 - 1], "fixture": stats, "fixtureResources": resources}


def worker_env(work):
    values = {key: value for key, value in os.environ.items() if not key.lower().endswith("_proxy")}
    for key in ("SONJOO_BENCH_WORKER_SPEC", "SONJOO_BENCH_PROFILE", "RUST_LOG"):
        values.pop(key, None)
    values.update(SONJOO_HOME=str(work / "home"), BROWSER="none", NO_PROXY="127.0.0.1,localhost")
    return values


def run_worker(case, origin, mode, work, log_dir, group, fixture_resources, args, journal_id=None):
    spec = {**case, "origin": origin, "mode": mode}
    if journal_id:
        spec["journal_id"] = journal_id
    spec = {key: spec[key] for key in ("pages", "scenario", "policy", "concurrency", "origin", "mode", "journal_id") if key in spec}
    spec_path = work / "worker.json"
    spec_path.write_text(json.dumps(spec))
    env = worker_env(work)
    env["SONJOO_BENCH_WORKER_SPEC"] = str(spec_path)
    return observed_process([args.worker, "--ignored", "--exact", "benchmark", "--nocapture"], work, case["budget"],
                            log_dir / f"{mode}.log", group, fixture_resources, env)


def read_json(path):
    return json.loads(path.read_text())


def succeeded(measurement):
    require(not measurement["limitReason"], measurement["limitReason"])
    require(measurement["exitCode"] == 0, f"worker exited with {measurement['exitCode']}; see diagnostics")
    require(measurement["peakRssBytes"] and measurement["cpuUserSeconds"] is not None, "resource measurements unavailable")


def recover(case, site, expected, work, log_dir, origin, group, resources, args, raw):
    checkpoint = run_worker(case, origin, "checkpoint", work, log_dir, group, resources, args)
    raw["processes"]["checkpoint"] = checkpoint
    succeeded(checkpoint)
    checkpoint_metrics = read_json(work / "measurement.json")
    journal_id = checkpoint_metrics["journalId"]
    journal = work / ".sonjoo" / "crawls" / f"{journal_id}.sqlite"
    with sqlite3.connect(f"{journal.as_uri()}?mode=ro", uri=True) as db:
        completed = {urlsplit(url).path for (url,) in db.execute("SELECT url FROM completed")}
        pending = {urlsplit(url).path for (url,) in db.execute("SELECT url FROM frontier")}
    require(500 <= len(completed) < case["pages"] and pending and not completed & pending,
            "checkpoint must retain completed records and a disjoint pending frontier")
    before = fixture_stats(origin)["counts"]
    resumed = run_worker(case, origin, "resume", work, log_dir, group, resources, args, journal_id)
    raw["processes"]["resume"] = resumed
    succeeded(resumed)
    resumed_metrics = read_json(work / "measurement.json")
    resumed_inventory = read_json(work / "inventory.json")
    raw["correctness"] = validate_inventory(expected, resumed_inventory)
    after = fixture_stats(origin)["counts"]
    repeated = sum(after.get("GET " + url, 0) - before.get("GET " + url, 0) for url in completed)
    require(repeated == 0, f"recovery refetched {repeated} completed pages")
    control_dir = work / "control"
    control_dir.mkdir()
    control = run_worker(case, origin, "control", control_dir, log_dir, group, resources, args)
    raw["processes"]["control"] = control
    succeeded(control)
    control_inventory = read_json(control_dir / "inventory.json")
    validate_inventory(expected, control_inventory)
    normalize = lambda inventory: ({key: {**value, "sources": sorted(value["sources"])}
                                    for key, value in inventory["records"].items()}, inventory["documents"])
    require(normalize(resumed_inventory) == normalize(control_inventory), "resumed URL/status/link inventory differs from uninterrupted control")
    raw["recovery"] = {"checkpointSeconds": checkpoint_metrics["collectionSeconds"],
                       "resumeSeconds": resumed_metrics["collectionSeconds"],
                       "controlSeconds": read_json(control_dir / "measurement.json")["collectionSeconds"],
                       "completedAtCheckpoint": len(completed), "pendingAtCheckpoint": len(pending),
                       "completedPageRefetches": repeated, "incompleteAtCheckpoint": True}
    raw["measurement"] = resumed_metrics


def audit_cli(case, work, log_dir, origin, group, resources, args, expected, raw):
    concurrency = case["concurrency"]
    config_file = work / "sonjoo.toml"
    config_file.write_text(f"[crawler]\nmax_pages = {case['pages']}\nconcurrency = {concurrency}\nper_host_concurrency = {min(concurrency, 5)}\n"
                           "delay_ms = 0\nper_host_delay_ms = 0\n[external_links]\nenabled = false\n")
    process = observed_process([args.binary, "audit", origin + "/", "--crawl",
                                "--save", "--format", "json", "--output", "audit.json", "--config", str(config_file),
                                "--fail-under", "0"], work, case["budget"], log_dir / "audit.log", group, resources, worker_env(work))
    raw["processes"]["audit"] = process
    succeeded(process)
    verification = run_worker(case, origin, "verify-audit", work, log_dir, group, resources, args)
    succeeded(verification)
    exported = read_json(work / "audit-checks.json")
    validate_audit(expected, exported)
    database = work / "home" / "audits.db"
    eligible = sum(row["eligible"] for row in expected["records"])
    raw["correctness"] = {"eligiblePages": eligible, "terminalRecords": exported["crawledPages"],
                          "auditCoverageAndTitleFinding": True, "savedAndExported": True}
    raw["measurement"] = {"endToEndSeconds": process["wallSeconds"], "reportBytes": (work / "audit.json").stat().st_size,
                          "databaseBytes": database.stat().st_size, "auditRuleCoverage": exported.get("ruleCoverage"),
                          "configuration": {"concurrency": concurrency, "perHostConcurrency": min(concurrency, 5),
                                            "delayMs": 0, "perHostDelayMs": 0, "robots": True, "externalLinks": False}}


def sample(case, site, expected, log_dir, args):
    raw = {"status": "failed", "processes": {}, "diagnostics": str(log_dir.relative_to(args.output))}
    resources = {}
    import resource
    started = resource.getrusage(resource.RUSAGE_SELF)
    try:
        with tempfile.TemporaryDirectory(prefix="worker-", dir=args.output) as tmp:
            work = Path(tmp)
            with fixture(site, log_dir) as (origin, group, resources):
                try:
                    mode = case["mode"]
                    if mode == "audit":
                        audit_cli(case, work, log_dir, origin, group, resources, args, expected, raw)
                    elif mode == "recovery":
                        recover(case, site, expected, work, log_dir, origin, group, resources, args, raw)
                    else:
                        process = run_worker(case, origin, mode, work, log_dir, group, resources, args)
                        raw["processes"][mode] = process
                        succeeded(process)
                        raw["measurement"] = read_json(work / "measurement.json")
                        raw["correctness"] = validate_inventory(expected, read_json(work / "inventory.json"), mode == "rendered")
                        if mode in ("phases", "rendered"):
                            raw["correctness"]["auditCoverageAndTitleFinding"] = validate_audit(expected, read_json(work / "audit-checks.json"))
                    stats = fixture_stats(origin)
                    if mode != "recovery":
                        collected_stats = read_json(work / "collection-stats.json") if mode in ("phases", "rendered") else stats
                        check_requests(expected, collected_stats, mode in ("collection", "phases"))
                        raw["collectionFixture"] = classified_requests(collected_stats)
                    if mode == "rendered":
                        require(any(stats["counts"].get("GET /assets/" + name, 0) for name in ("site.js", "site.css", "logo.svg")), "missing local Chromium asset requests")
                    raw["status"] = "passed"
                finally:
                    raw["fixture"] = classified_requests(fixture_stats(origin))
                    if (work / "inventory.json").exists() and raw["status"] != "passed":
                        inventory = read_json(work / "inventory.json")
                        raw["partial"] = {"terminalRecords": len(inventory["records"]), "documents": len(inventory["documents"])}
                    if raw["status"] != "passed" and "partial" not in raw:
                        raw["partial"] = (read_json(work / "progress.json") if (work / "progress.json").exists()
                                          else {"completedDocumentsAtLeast": None})
                    if (work / "measurement.json").exists() and "measurement" not in raw:
                        raw["measurement"] = read_json(work / "measurement.json")
    except (ValueError, OSError, HTTPException, sqlite3.Error, TimeoutError, KeyError, TypeError) as error:
        raw["reason"] = str(error)
    raw["fixtureResources"] = resources
    usage = resource.getrusage(resource.RUSAGE_SELF)
    raw["driverResources"] = {"cpuUserSeconds": usage.ru_utime - started.ru_utime,
                              "cpuSystemSeconds": usage.ru_stime - started.ru_stime,
                              "lifetimeHighWaterRssBytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)}
    measured = raw.get("measurement", {})
    eligible = raw.get("correctness", {}).get("eligiblePages", 0)
    # A resumed worker only fetches its pending scope. Keep it separate from collection throughput.
    if eligible and case["mode"] != "recovery" and measured.get("collectionSeconds"):
        raw["uniquePagesPerSecond"] = eligible / measured["collectionSeconds"]
    if eligible and measured.get("endToEndSeconds"):
        raw["auditPagesPerSecond"] = eligible / measured["endToEndSeconds"]
    wall = sum(p["wallSeconds"] for p in raw["processes"].values())
    if wall and "fixture" in raw:
        raw["requestsPerSecond"] = raw["fixture"]["requests"] / wall
    if measured.get("collectionSeconds") and "collectionRequests" in measured:
        raw["collectionRequestsPerSecond"] = measured["collectionRequests"] / measured["collectionSeconds"]
    if measured.get("analysisSeconds") and "analysisRequests" in measured:
        raw["analysisRequestsPerSecond"] = measured["analysisRequests"] / measured["analysisSeconds"]
    return raw


def metrics(raw):
    processes = list(raw.get("processes", {}).values())
    numbers = {key: value for key, value in raw.get("measurement", {}).items() if type(value) in (int, float)}
    for key in ("uniquePagesPerSecond", "auditPagesPerSecond", "requestsPerSecond",
                "collectionRequestsPerSecond", "analysisRequestsPerSecond"):
        if key in raw:
            numbers[key] = raw[key]
    numbers.update({key: max(p[key] for p in processes) for key in ("peakRssBytes", "peakDiskBytes") if processes})
    if processes and all(p["cpuUserSeconds"] is not None for p in processes):
        numbers["cpuSeconds"] = sum(p["cpuUserSeconds"] + p["cpuSystemSeconds"] for p in processes)
    numbers.update({key: value for key, value in raw.get("recovery", {}).items() if type(value) in (int, float)})
    return numbers


def summarize(runs):
    samples = [metrics(run) for run in runs]
    if not samples:
        return {}
    common = set.intersection(*(set(sample) for sample in samples))
    return {key: {"min": min(values), "median": statistics.median(values), "max": max(values)}
            for key in sorted(common) if (values := [sample[key] for sample in samples])}


def case_definition(values, pages=None):
    tier, scenario, mode, policy, concurrency = values
    size = check_count(tier if pages is None else pages)
    return {"id": f"{size}-{scenario}-{mode}-{policy}-{concurrency}", "pages": size, "scenario": scenario,
            "mode": mode, "policy": policy, "concurrency": concurrency, "budget": DATA["tiers"][str(tier)],
            "effectivePerHostConcurrency": min(concurrency, 5) if policy == "local-throughput" else 2,
            "rules": "all-default" if mode in ("phases", "audit", "rendered") else "none"}


def preflight(case, args, context):
    check_count(case["pages"])
    if not hasattr(os, "wait4") or "ramBytes" not in context:
        return "process resource sampling requires Linux or macOS"
    if context["ramBytes"] < (case["budget"]["rssMiB"] + 512) * MIB:
        return "available machine/cgroup memory capacity is below the selected tier preflight"
    if shutil.disk_usage(args.output).free < (case["budget"]["diskMiB"] + 128) * MIB:
        return "available disk is below the selected tier preflight"
    if case["mode"] == "rendered" and not context["chromium"]:
        return context.get("browserCapabilityError") or "set SONJOO_CHROMIUM to an installed Chromium executable"
    return None


def publish(args, results):
    rows = [f"# Sonjoo crawl benchmark — {results['profile']}", "",
            f"Fixture v{results['fixtureVersion']} · seed {results['seed']} · {results['environment'].get('cpu', 'unknown CPU')} · {results['environment']['os']}",
            "", "| Workload | Status | Records | Eligible HTML | Median collection pages/s | Median audit seconds | Peak RSS median (MiB) |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: |"]
    for case in results["cases"]:
        summary = case.get("statistics", {})
        verification = next((r["correctness"] for r in case.get("samples", []) if "correctness" in r), {})
        def cell(key, scale=1):
            return f"{summary[key]['median'] / scale:.2f}" if key in summary else "—"
        rows.append(f"| {case['id']} | {case['status']} | {verification.get('terminalRecords', '—')} | "
                    f"{verification.get('eligiblePages', '—')} | {cell('uniquePagesPerSecond')} | "
                    f"{cell('endToEndSeconds')} | {cell('peakRssBytes', MIB)} |")
    rows.extend(["", "These results apply to the recorded local fixture, build and machine only.", ""])
    for name, content in (("summary.md", "\n".join(rows)), ("results.json", json.dumps(results, indent=2) + "\n")):
        temporary = args.output / f".{name}.tmp"
        temporary.write_text(content)
        temporary.replace(args.output / name)


def smoke_guards(args):
    large = Site("healthy", 5_000_000)
    for index in (10_001, 100_000, large.size - 1):
        require(large.index(node(index)) == index, "large fixture URL did not round-trip")
    require(large.index(node(large.size)) is None, "out-of-range fixture URL accepted")
    for size in (0, -1):
        rejected = subprocess.run([sys.executable, "-B", str(HERE / "generator.py"), "serve", "healthy", str(size)],
                                  capture_output=True, timeout=5)
        require(rejected.returncode and not rejected.stdout and b"page-record budget" in rejected.stderr,
                "invalid fixture began execution")
    pilot = Site("healthy", 3)
    require([row["path"] for row in pilot.oracle()["records"]] == ["/", "/category/00001", "/listing/00002"], "hand-authored oracle pilot differs")
    require(set(pilot.links(0)) == {"/", "/category/00001", "/listing/00002"} and "/" in pilot.links(1), "hand-authored tree edges differ")
    try:
        validate_inventory(pilot.oracle(), {"records": {}})
    except ValueError as error:
        require("terminal inventory mismatch" in str(error), "bad oracle raised the wrong failure")
    else:
        raise ValueError("wrong expected inventory was accepted")
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        stopped = observed_process([sys.executable, "-c", "import time; time.sleep(5)"], work,
                                   {"seconds": .05, "rssMiB": 256, "diskMiB": 16}, work / "timeout.log")
        require(stopped["limitReason"] == "wall-clock budget exceeded" and stopped["exitCode"] != 0,
                "timed-out worker was not terminated")


def execute(args):
    is_smoke = args.profile == "smoke"
    matrix = ([[100, scenario, "collection", "local-throughput", 3] for scenario in ("healthy", "mixed")]
              if is_smoke else DATA["profiles"][args.profile])
    pages = None
    if args.profile == "scale" and "SONJOO_BENCH_SCALE_PAGES" in os.environ:
        pages = check_count(int(os.environ["SONJOO_BENCH_SCALE_PAGES"]))
        require(pages >= 8, "mixed scenarios require at least eight records")
    cases = [case_definition(values, pages) for values in matrix]
    context = environment(args.build, args.profile)
    results = {"schemaVersion": 1, "fixtureVersion": DATA["version"], "seed": DATA["seed"], "profile": args.profile,
               "environment": context, "cases": []}
    publish(args, results)
    if is_smoke:
        smoke_guards(args)
    for case in cases:
        reason = preflight(case, args, context)
        record = {**case, "status": "blocked" if reason else "failed", "samples": []}
        results["cases"].append(record)
        if reason:
            record["reason"] = reason
        else:
            directory = args.output / "diagnostics" / case["id"]
            site = Site(case["scenario"], case["pages"])
            expected = site.oracle()
            if not is_smoke:
                calibration_dir = directory / "calibration"
                calibration_dir.mkdir(parents=True)
                try:
                    record["fixtureCalibration"] = calibration(site, case["effectivePerHostConcurrency"], calibration_dir)
                except (OSError, ValueError, TimeoutError, HTTPException) as error:
                    record["status"] = "inconclusive"
                    record["reason"] = f"fixture calibration failed: {error}"
                    publish(args, results)
                    continue
            for attempt in range(1 if is_smoke else 4):
                label = "warmup" if attempt == 0 and not is_smoke else f"sample-{attempt or 1}"
                log_dir = directory / label
                log_dir.mkdir(parents=True)
                print(f"{case['id']} {label}", flush=True)
                raw = sample(case, site, expected, log_dir, args)
                if label == "warmup":
                    record["warmup"] = raw
                else:
                    record["samples"].append(raw)
                print(f"  {raw['status']} {raw.get('reason', '')}", flush=True)
                record["statistics"] = summarize(record["samples"])
                publish(args, results)
            if all(run["status"] == "passed" for run in ([record["warmup"]] if not is_smoke else []) + record["samples"]):
                record["status"] = "passed"
                calibration_result = record.get("fixtureCalibration", {})
                calibrated = calibration_result.get("requestsPerSecond")
                calibration_cpu = calibration_result.get("fixtureResources", {})
                # An injected timeout lowers request rate without saturating the fixture.
                busy = sum(calibration_cpu.get(k, 0) for k in ("cpuUserSeconds", "cpuSystemSeconds"))
                cpu_bound = busy >= .85 * calibration_result.get("wallSeconds", 1)
                sampled_stats = record.get("statistics", {})
                sampled = sampled_stats.get("collectionRequestsPerSecond", sampled_stats.get("requestsPerSecond", {})).get("median")
                if calibrated and sampled and sampled >= calibrated * .90 and cpu_bound:
                    record["status"] = "inconclusive"
                    record["reason"] = "workload approached the request rate of a CPU-saturated fixture calibration"
        publish(args, results)
    print(args.output / "results.json", flush=True)
    return 0 if all(case["status"] == "passed" for case in results["cases"]) else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=("smoke", *PROFILES))
    parser.add_argument("worker", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("build", choices=("debug", "release"))
    args = parser.parse_args()
    requested = os.environ.get("SONJOO_BENCH_OUTPUT")
    require(args.profile == "smoke" or args.build == "release", "benchmark profiles require a release worker")
    if requested:
        args.output = Path(requested).resolve()
        args.output.mkdir(parents=True, exist_ok=True)
        require(not any(args.output.iterdir()), "benchmark output must be empty")
        return execute(args)
    if args.profile == "smoke":
        with tempfile.TemporaryDirectory(prefix="sonjoo-benchmark-smoke-") as out:
            args.output = Path(out).resolve()
            return execute(args)
    parent = ROOT / "target" / "crawl-benchmark"
    parent.mkdir(parents=True, exist_ok=True)
    args.output = Path(tempfile.mkdtemp(prefix=f"{args.profile}-", dir=parent)).resolve()
    return execute(args)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    sys.exit(main())
