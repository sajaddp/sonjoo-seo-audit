#!/usr/bin/env python3
"""Exercise offline log accounting and a 100,000-row inventory in an isolated home."""
import argparse
import csv
import gzip
import json
import os
from pathlib import Path
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time


def measure(command, env, root):
    """Sample project database and journal size during ingestion, excluding the input CSV."""
    peak_disk = 0
    peak_rss = 0
    with tempfile.TemporaryFile() as progress, subprocess.Popen(
        command, env=env, stdout=subprocess.PIPE, stderr=progress,
    ) as proc:
        deadline = time.monotonic() + 180
        while proc.poll() is None:
            if time.monotonic() > deadline:
                proc.kill()
                raise TimeoutError("Inventory import timed out")
            try:
                peak_disk = max(peak_disk, sum(p.stat().st_size for p in root.glob("project-sample.db*")))
                if sys.platform == "linux":
                    for line in Path(f"/proc/{proc.pid}/status").read_text().splitlines():
                        if line.startswith("VmHWM:"):
                            peak_rss = max(peak_rss, int(line.split()[1]))
            except (FileNotFoundError, ProcessLookupError):
                pass  # The journal or child can disappear between samples.
            time.sleep(.01)
        progress.seek(0)
        assert proc.returncode == 0, progress.read()[-1000:]
        result = json.load(proc.stdout)["dataset"]
    peak_disk = max(peak_disk, (root / "project-sample.db").stat().st_size)
    print(json.dumps({"csvRows": 100000, "sampledPeakProjectBytes": peak_disk,
                      "sampledPeakRssKiB": peak_rss or None}))
    return result


def verify(binary, home):
    env = dict(os.environ, SONJOO_HOME=str(home))
    logs = home / "logs"

    def run(action, *args, failure=False):
        result = subprocess.run([binary, "logs", action, "sample", *args], env=env,
                                text=True, capture_output=True, timeout=180)
        assert (result.returncode != 0) == failure, (args, result.stderr, result.stdout[:500])
        if not failure:
            return json.loads(result.stdout)

    def event(day, page=1, status=200, size=0, client="66.249.64.5", agent="Googlebot"):
        return f"2026-{day}T08:00:00Z /p?page={page} {status} {size} {agent} 10.1.1.1 {client}\n"

    first, second = home / "first", home / "second"
    repeated = event("03-01")
    boundary = event("03-05", status=403, size="-") + event("03-05", size=13)
    first.write_text(event("02-15") + repeated * 2 + boundary)
    second.write_text(boundary + event("03-03", 2, 404, "-") + event("03-04", 3, client="8.8.8.8")
                      + event("03-05", 4, client="-") + event("03-07", 5, agent="Bytespider")
                      + event("03-08", status="-", size="-") + repeated)
    options = ["--host", "shop.test", "--fields", "time,target,status,bytes,agent,ip,forwarded",
               "--trusted-proxy", "10.0.0.0/8"]
    run("import", *options, "--max-events", "6", first, second, failure=True)
    again = home / "again.gz"
    again.write_bytes(gzip.compress(first.read_bytes()))
    result = run("import", *options, again, second)
    assert result["duplicateFiles"] == 1 and result["events"] == 13
    match, = result["counting"]["rotations"]
    assert (match["previous"], match["source"], match["boundary"], match["otherMatches"]) == (1, 2, 2, 1)
    for exclude, adjusted in [("true", 11), ("false", 13), ("true", 11), ("true", 11)]:
        counts = run("overlap", "2", "--exclude", exclude)["counting"]
        assert (counts["raw"], counts["adjusted"]) == (13, adjusted)
        assert run("crawlers")["matched"] == adjusted

    inventory = home / "inventory"
    inventory.write_text("".join(f"https://SHOP.test/p?page={n}\n" for n in range(1, 6)))
    run("dataset", "small", "--file", inventory, "--date", "2026-03-01")
    period = ["--from", "2026-03-01T00:00Z", "--until", "2026-04-01T00:00Z"]
    previous = ["--previous-from", "2026-02-01T00:00Z", "--previous-until", "2026-03-01T00:00Z"]
    offline = run("coverage", "small", "--identity", "verified")
    assert offline["counts"] == {"unobserved": 5}
    (logs / "common-crawlers.json").write_text(json.dumps({
        "source": "https://developers.google.com/static/crawling/ipranges/common-crawlers.json",
        "published": "2026-03-01", "fetched": int(time.time()), "ranges": ["66.249.64.0/27"],
    }))
    for state, current, prior in [("verified", 7, 1), ("contradicted", 1, 0), ("unknown", 1, 0), ("unverified", 1, 0)]:
        report = run("coverage", "small", "--identity", state, *period, *previous)
        rows = report["rows"]
        assert sum(r["events"] for r in rows) == current == run("crawlers", "--identity", state, *period)["matched"]
        assert sum(r["previous"] for r in rows) == prior
        if state == "verified":
            assert report["verification"]["feeds"][0]["fetchedAt"]
            assert next(r for r in rows if r["primary"]["row"] == 3)["state"] == "unobserved"

    selected = ["--bot", "Googlebot", "--identity", "verified", *period]
    variants = run("crawlers", "--group", "variant", "--sort", "most", *selected)
    mixed, other = variants["rows"]
    assert mixed["inconsistent"] and mixed["outcomes"] == {"200": 4, "403": 1, "missing": 1}
    assert (mixed["latestStatus"], mixed["latestStatusAt"]) == (200, "2026-03-05T08:00:00Z")
    assert (mixed["referenceDate"], mixed["daysSinceLastCrawl"]) == ("2026-03-31", 23)
    assert (mixed["totalBytes"], mixed["bytes"]["samples"]) == (13, 4)
    assert not other["inconsistent"] and other["latestStatus"] == 404 and other["totalBytes"] is None
    drill = run("crawlers", "--group", "variant", "--requests-for", mixed["key"], *selected)
    assert drill["matched"] == 6 and drill["overview"]["totalBytes"] == 13
    assert run("crawlers", *selected)["rows"][0]["totalBytes"] == 13

    bulk = home / "inventory.csv"
    with bulk.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["note", "url"])
        for n in range(99_996):
            writer.writerow(["one, two", f"https://SHOP.test/p?page={n}"])
        writer.writerows([["one, two", "https://shop.test/p?page=1"], ["different", "https://shop.test/p?page=2"],
                          ["missing URL", ""], ["too", "many", "columns"]])
    assert bulk.stat().st_size > 1024 * 1024
    args = ["large", "--file", bulk, "--csv", "--date", "2026-03-31"]
    for limit in ["--max-rows", "--input-mib", "--storage-mib"]:
        run("dataset", *args, limit, "1", failure=True)
        assert [d["name"] for d in run("status")["datasets"]] == ["small"]
        assert run("coverage", "small", "--identity", "verified")["counts"]["observed"] == 2
    command = [binary, "logs", "dataset", "sample", *args]
    if os.name == "posix":
        with subprocess.Popen(command, env=env, stderr=subprocess.PIPE, text=True) as proc:
            assert "rows processed" in proc.stderr.readline()
            proc.send_signal(signal.SIGINT)
            assert proc.wait(timeout=20) == 130
        assert [d["name"] for d in run("status")["datasets"]] == ["small"]
    metadata = measure(command, env, logs)
    assert metadata["observed"] == "2026-03-31"
    assert (metadata["urls"], metadata["invalid"], metadata["duplicates"], metadata["ambiguous"]) == (99996, 2, 2, 1)
    summary = run("coverage", "large", *selected)
    assert summary["counts"] == {"ambiguous": 1, "observed": 1, "unobserved": 99994}
    found, = run("coverage", "large", "--filter", "observed", *selected)["rows"]
    assert found["events"] == 6 and found["key"] == mixed["key"]
    independent = run("import", *options, "--stream", "second", first)
    assert independent["counting"]["adjusted"] == 16
    with sqlite3.connect(logs / "project-sample.db") as db:
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
        assert db.execute("SELECT COUNT(*) FROM events").fetchone() == (18,)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sonjoo", type=Path, default=Path("target/debug/sonjoo"))
    with tempfile.TemporaryDirectory(prefix="sonjoo-counts-") as directory:
        verify(parser.parse_args().sonjoo.resolve(), Path(directory))
    print("Verified log counts, identity, rotations, HTTP variants and inventory recovery.")
