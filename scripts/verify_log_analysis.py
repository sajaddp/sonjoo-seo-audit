"""Verify offline log reports against an independent, isolated fixture."""
import argparse
import gzip
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


def verify(binary, root):
    def run(action, *args):
        output = subprocess.check_output(
            [binary, "logs", action, "sample", *args],
            env=dict(os.environ, SONJOO_HOME=str(root)), timeout=60, text=True,
        )
        return json.loads(output)

    first = root / "first.gz"
    next_file = root / "next"
    repeated = '66.249.64.1 - - [10/Oct/2000:23:30:00 -0700] "GET /a?id=SECRET HTTP/1.1" 200 0 "-" "Googlebot/2.1"\n'
    spoof = '8.8.8.8 - - [11/Oct/2000:08:00:00 +0000] "GET /b HTTP/1.1" 503 - "-" "Googlebot/2.1"\n'
    first.write_bytes(gzip.compress((repeated + spoof + "broken\n").encode()))
    next_file.write_text(repeated + '192.0.2.1 - - [12/Oct/2000:02:00:00 +0000] "GET /c HTTP/1.1" 404 128\n')
    imported = run("import", "--host", "site.test", first, next_file)
    assert (imported["events"], imported["malformed"], imported["possibleOverlaps"]) == (4, 1, 1)
    custom = root / "custom"
    custom.write_text("2000-10-12T00:00:00Z /d GPTBot 308 /new?token=SECRET 0 64\n"
                      "2000-10-12T01:00:00Z /d GPTBot 302 /other 1.6 32\n")
    run("import", "--host", "site.test", "--fields", "time,target,agent,status,location,seconds,bytes", custom)
    # A synthetic cached range makes positive and negative checks deterministic offline.
    (root / "logs/common-crawlers.json").write_text(json.dumps({
        "source": "https://developers.google.com/static/crawling/ipranges/common-crawlers.json",
        "published": "2000-01-01", "fetched": int(time.time()), "ranges": ["66.249.64.0/27"],
    }))
    report = run("crawlers", "--group", "day")
    a, b = report["rows"]
    assert a["key"] == "2000-10-11" and a["identities"] == {"verified": 2, "contradicted": 1}
    assert [r["events"] for r in (a, b)] == [3, 3]
    assert [r["distinctUrls"] for r in (a, b)] == [2, 2]
    totals = report["overview"]
    assert totals["botEvents"] == 5 and totals["repeatedRequests"] == 2
    assert totals["bytes"]["samples"] == 5 and totals["bytes"]["average"] == (128 + 64 + 32) / 5
    assert totals["durationUs"]["samples"] == 2 and totals["durationUs"]["average"] == 800000
    assert (b["permanentRedirects"], b["temporaryRedirects"], b["clientErrors"]) == (1, 1, 1)
    assert report["verification"]["historicalIdentity"] == "unknown"
    events = run("crawlers", "--group", "event", "--outcome", "permanent")
    assert events["rows"][0]["destination"].startswith("location-")
    urls = root / "urls.csv"
    urls.write_text("url,links\nhttps://site.test/a?id=SECRET,2\nhttps://site.test/gap,0\n")
    run("dataset", "inventory", "--file", urls, "--date", "2000-10-01", "--csv")
    coverage = run("coverage", "inventory")
    assert coverage["counts"] == {"observed": 1, "log-only": 3, "unobserved": 1}
    for result in [report, coverage, events]:
        assert len(result["provenance"]["projectSources"]) == 3
        assert not any(raw in json.dumps(result) for raw in ["site.test", "SECRET", "8.8.8.8", "/new"])
    traffic = root / "traffic.csv"
    traffic.write_text("time,target,agent,http_referer\n" + "".join(
        f"2000-10-13T00:00:0{i}Z,/page,{bot},{ref}\n"
        for i, (bot, ref) in enumerate([
            ("GPTBot", "-"), ("OAI-SearchBot", "https://chatgpt.com"),
            ("Browser", "https://user:SECRET@www.ChatGPT.com./private?secret#fragment"),
            ("Browser", "https://notchatgpt.com"), ("Browser", "https://chatgpt.com.fake.test"),
            ("Browser", "broken"), ("PerplexityBot", "-"),
            ("Browser", "https://gemini.google.com/"), ("", "https://chatgpt.com/"),
        ])))
    run("import", traffic)
    ai = run("crawlers", "--group", "ai", "--from", "2000-10-13T00:00:00Z")
    stats = ai["aiTraffic"]
    assert stats["providers"]["ChatGPT"] == {"crawlers": 2, "referrals": 1, "requestsPerReferral": 2}
    assert stats["providers"]["Perplexity"]["requestsPerReferral"] is None
    assert stats["providers"]["Gemini"]["referrals"] == 1
    assert stats["missing"] == 2 and stats["notCollected"] == 0
    assert stats["botReferrals"] == stats["ambiguous"] == stats["unknownAgent"] == 1
    assert any("chatgpt.com · 2000-10-13 · url-" in row["key"] for row in ai["rows"])
    assert "private" not in json.dumps(ai) and "SECRET" not in json.dumps(ai)
    mixed = run("crawlers", "--group", "ai")["aiTraffic"]
    assert mixed["notCollected"] == 3 and mixed["providers"]["ChatGPT"]["requestsPerReferral"] is None
    filtered = root / "limited.csv"
    filtered.write_text("time,target,agent,referer\n2000-10-14T00:00:00Z,/page,GPTBot,-\n")
    run("import", "--bot", "GPTBot", filtered)
    limited = run("crawlers", "--group", "ai", "--from", "2000-10-13T00:00:00Z")["aiTraffic"]
    assert limited["filteredImport"] and limited["providers"]["ChatGPT"]["requestsPerReferral"] is None
    run("delete", "--confirm")
    assert not (root / "logs/project-sample.db").exists() and first.exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/sonjoo"))
    with tempfile.TemporaryDirectory() as home:
        verify(parser.parse_args().binary, Path(home))
    print("Offline URL coverage, request evidence, aggregates and deletion verified.")
