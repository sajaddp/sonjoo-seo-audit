#!/usr/bin/env python3
"""Verify local crawler definitions, import scope and network evidence without live lookups."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


def event(agent, target="/p", day=2, ip="8.8.8.8"):
    return json.dumps({"agent": agent, "time": f"2026-03-{day:02}T00:00:00Z",
                       "ip": ip, "target": target, "host": "shop.test", "status": 200}) + "\n"


def verify(binary, home):
    def run(action, *args, project="claims", failure=False):
        result = subprocess.run([binary, "logs", action, project, *args],
                                env=dict(os.environ, SONJOO_HOME=str(home)),
                                timeout=30, text=True, capture_output=True)
        if failure:
            assert result.returncode in (1, 2) and "panicked" not in result.stderr, result
            return
        assert result.returncode == 0, result
        return json.loads(result.stdout)

    def totals(report):
        return {r["key"]: r["events"] for r in report["rows"]}

    desktop = ("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; Googlebot/2.1; "
               "+http://www.google.com/bot.html) Chrome/133.0.0.0 Safari/537.36")
    mobile = ("Mozilla/5.0 (Linux; Android 6.0.1; Nexus 5X) AppleWebKit/537.36 (KHTML, like Gecko) "
              "Chrome/133.0.0.0 Mobile Safari/537.36 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)")
    log = home / "claims.log"
    log.write_text(event("NewBot/7.9", day=1) + event("NewBot/7.9") +
                   event("NewBot Googlebot") + event("Mozilla/5.0 (+https://example.test/a;Googlebot)") +
                   event(desktop) + event("Googlebot/2.1;+https://example.test/ Mobile") +
                   event(mobile) +
                   event("GPTBot/1") + event("ChatGPT-User/2", day=1))
    assert run("import", log)["events"] == 9
    agents = run("crawlers", "--group", "agent")
    assert sorted(totals(agents).values()) == [1, 2]
    assert all(r["key"].startswith("agent-") for r in agents["rows"])
    assert "NewBot" not in json.dumps(agents) and "example.test" not in json.dumps(agents)
    reviewed = run("crawlers", "--group", "agent", "--reveal")
    assert any(r["detail"] == "NewBot" and r["events"] == 2 for r in reviewed["rows"])
    assert "7.9" not in json.dumps([r["detail"] for r in reviewed["rows"]])

    definitions = home / "logs/crawlers.json"
    custom = {"name": "NewBot", "groups": ["training", "search"]}
    definitions.write_text(json.dumps([custom]))
    assert totals(run("crawlers")) == {
        "Googlebot": 3, "NewBot": 2, "Unknown": 1, "Ambiguous": 1, "ChatGPT-User": 1, "GPTBot": 1,
    }
    assert run("crawlers", "--bots-only")["matched"] == 7
    assert totals(run("crawlers", "--group", "device")) == {"Smartphone": 1, "Desktop": 1, "Unknown": 1}
    selected = ["--bot", "newbot,@search,@training"]
    report = run("crawlers", *selected)
    assert report["matched"] == 6 and report["scope"]["definitions"]["custom"][0]["name"] == "NewBot"
    assert run("crawlers", "--bot", "@retrieval")["matched"] == 1
    assert run("crawlers", "--bot", "NewBot", "--identity", "verified")["matched"] == 0
    urls = home / "inventory"
    urls.write_text("https://shop.test/p\n")
    run("dataset", "inventory", "--file", urls, "--date", "2026-03-01")
    coverage = run("coverage", "inventory", *selected, "--from", "2026-03-02T00:00Z",
                   "--until", "2026-03-03T00:00Z", "--previous-from", "2026-03-01T00:00Z",
                   "--previous-until", "2026-03-02T00:00Z")
    row, = coverage["rows"]
    assert (row["events"], row["previous"]) == (5, 1)
    assert report["scope"]["definitions"] == coverage["scope"]["definitions"]
    for collision in ["googlebot", "newbot", "ambiguous"]:
        definitions.write_text(json.dumps([custom, {"name": collision}]))
        run("crawlers", failure=True)
    definitions.write_text(json.dumps([{**custom, "disabled": True}]))
    assert run("crawlers", "--bot", "Unknown")["matched"] == 3
    definitions.unlink()
    assert run("crawlers", "--group", "agent")["rows"] == agents["rows"]

    targets = ["/product", "/product?utm_source=SECRET", "/product?page=1",
               "/product?utm_campaign=SECRET&page=1", "/product?page=2",
               "/product?page=1&page=2", "/product?page=2&page=1", "/product?page=%31"]
    source = home / "scope.log"
    source.write_text("".join(event("Googlebot", t) for t in targets) +
                      event("Googlebot", "/product/private") + event("Googlebot", "/other") +
                      event("Browser", "/product") + "malformed\n")
    policy = ["--bot", "Googlebot", "--include-url", "/product", "--exclude-url", "/private",
              "--ignore-query-keys", "utm_campaign,utm_source"]
    run("preview", source, "--include-url", "[", project="filtered", failure=True)
    for action in ["preview", "import"]:
        result = run(action, source, *policy, project="filtered")
        item, = result["files"]
        assert (item["kept"], item["excluded"], item["rejected"]) == (8, 3, 1)
        assert "SECRET" not in json.dumps(result)
    assert b"SECRET" not in (home / "logs/project-filtered.db").read_bytes()
    assert run("import", source, *policy, project="filtered")["duplicateFiles"] == 1
    run("import", source, project="filtered", failure=True)
    variants = run("crawlers", "--group", "variant", project="filtered")
    assert sorted(totals(variants).values()) == [1, 1, 1, 1, 2, 2]
    rows = run("crawlers", "--group", "event", project="filtered")["rows"]
    assert len({r["variant"] for r in rows}) == 8
    assert len({r["groupedVariant"] for r in rows}) == 6
    for group in variants["rows"]:
        drill = run("crawlers", "--group", "variant", "--requests-for", group["key"], project="filtered")
        assert drill["matched"] == group["events"]
    urls.write_text("".join(f"https://shop.test{target}\n" for target in targets))
    run("dataset", "inventory", "--file", urls, "--date", "2026-03-01", project="filtered")
    exact = run("coverage", "inventory", project="filtered")
    assert exact["counts"] == {"observed": 8}
    assert all(r["events"] == 1 for r in exact["rows"])
    assert "SECRET" not in json.dumps(exact)
    assert run("import", source, project="default")["events"] == 11
    assert run("crawlers", "--group", "variant", project="default")["matched"] == 11
    assert run("preview", source, "--bot", "Unknown", project="default")["files"][0]["kept"] == 1

    second = home / "second.log"
    second.write_text(event("Googlebot", "/product"))
    run("import", second, "--exclude-url", "/product", project="filtered")
    combined = run("coverage", "inventory", project="filtered")
    assert combined["provenance"]["mixedPolicies"]
    assert [s["excluded"] for s in combined["provenance"]["projectSources"]] == [3, 1]
    assert combined["counts"] == exact["counts"]

    cache = home / "logs/common-crawlers.json"
    for age, ranges in [(86401, ["8.8.8.0/24"]), (0, ["0.0.0.0/0"]), (0, ["8.8.8.1/24"])]:
        cache.write_text(json.dumps({
            "source": "https://developers.google.com/static/crawling/ipranges/common-crawlers.json",
            "published": "2026-03-01", "fetched": int(time.time()) - age, "ranges": ranges,
        }))
        assert run("crawlers", "--bot", "Googlebot", "--identity", "unknown")["matched"] == 4

    definitions.write_text(json.dumps([{"name": "LocalBot"}]))
    evidence = home / "evidence.log"
    evidence.write_text(event("LocalBot") + event("LocalBot", ip="8.8.4.4") +
                        event("LocalBot", ip="2606:4700:4700::1111") + event("LocalBot", ip="127.0.0.1") +
                        event("ClaudeBot") + event("PerplexityBot") + event("YandexBot") + event("Baiduspider"))
    assert run("import", evidence, project="network")["events"] == 8
    config = home / "logs/verification.json"
    rules = [{"bot": "LocalBot", "cidrs": ["8.8.8.0/24", "2606:4700:4700::/48"]},
             {"asn": 15169, "cidrs": ["8.8.8.0/24"]},
             {"bot": "ClaudeBot", "feed": "https://example.org/crawler.json"}]
    config.write_text(json.dumps(rules))
    results = run("crawlers", project="network")
    checks = {r["key"]: r["identities"] for r in results["rows"]}
    assert checks["LocalBot"] == {"verified": 2, "contradicted": 1, "unknown": 1}, checks
    for bot in ["ClaudeBot", "PerplexityBot", "YandexBot", "Baiduspider"]:
        assert checks[bot] == {"unknown": 1}, checks
    verification = results["verification"]
    assert not verification["networkAllowed"]
    assert verification["historicalIdentity"] == "unknown"
    assert any(o["asn"] == 15169 and o["events"] == 5 for o in verification["ownership"]), verification
    assert "8.8.8.8" not in json.dumps(results) and "2606:4700:4700::1111" not in json.dumps(results)
    assert {d["source"] for d in verification["dns"]} == {"YandexBot", "Baiduspider"}
    urls.write_text("https://shop.test/p\n")
    run("dataset", "inventory", "--file", urls, "--date", "2026-03-01", project="network")
    verified = run("crawlers", "--identity", "verified", project="network")
    covered = run("coverage", "inventory", "--identity", "verified", project="network")
    assert verified["matched"] == covered["rows"][0]["events"] == 2
    for report in [verified, covered]:
        owner, = report["verification"]["ownership"]
        assert owner["asn"] == 15169 and owner["events"] == 1
    (home / "logs/perplexitybot.json").write_text(json.dumps({
        "source": "https://www.perplexity.ai/perplexitybot.json",
        "published": "2026-03-01", "fetched": int(time.time()), "ranges": ["8.8.8.0/24"],
    }))
    cached = run("crawlers", "--bot", "PerplexityBot", project="network")
    assert cached["rows"][0]["identities"] == {"verified": 1}
    assert cached["verification"]["feeds"][0]["state"] == "cached"
    for invalid in [rules[0], {"bot": "Googlebot", "cidrs": ["8.8.8.0/24"]},
                    {"bot": "googlebot", "cidrs": ["8.8.8.0/24"]},
                    {"bot": "Unlisted", "cidrs": ["8.8.8.0/24"]},
                    {"bot": "DuckDuckBot", "feed": "http://example.org/crawler.json"},
                    {"bot": "DuckDuckBot", "feed": "https://127.0.0.1/private"}]:
        config.write_text(json.dumps([*rules, invalid]))
        run("crawlers", project="network", failure=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/sonjoo"))
    with tempfile.TemporaryDirectory() as root:
        verify(parser.parse_args().binary.resolve(), Path(root))
    print("Offline crawler definitions, import scope and verification evidence checked.")
