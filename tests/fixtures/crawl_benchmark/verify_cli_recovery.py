#!/usr/bin/env python3
"""Stop the real CLI mid-crawl and verify durable recovery at its page limit."""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
import time

from generator import DEFAULT_SCALE_PAGES, Fixture, Site


def open_journal(path):
    return closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True))


def stop_after_checkpoint(command, work, env):
    journals = work / ".sonjoo" / "crawls"
    with subprocess.Popen(command, cwd=work, env=env) as crawl:
        try:
            deadline = time.monotonic() + 60
            while crawl.poll() is None and time.monotonic() < deadline:
                journal = next(journals.glob("*.sqlite"), None)
                if journal is not None:
                    with open_journal(journal) as db:
                        table = db.execute("SELECT 1 FROM sqlite_master WHERE name = 'completed'")
                        if table.fetchone() and db.execute("SELECT count(*) FROM completed").fetchone()[0] >= 500:
                            crawl.kill()
                            crawl.wait(timeout=5)
                            return journal
                time.sleep(0.05)
            raise AssertionError(f"CLI failed to reach a partial checkpoint (exit {crawl.poll()})")
        finally:
            if crawl.poll() is None:
                crawl.kill()


def committed(db):
    return {url: hashlib.sha256(page.encode()).digest()
            for url, page in db.execute("SELECT url, page FROM completed")}


def verify(binary, work, fixture, no_render):
    expected = {fixture.origin + row["path"] for row in fixture.site.oracle()["records"]}
    (work / "sonjoo.toml").write_text(
        "[crawler]\nconcurrency = 10\nper_host_concurrency = 5\ndelay_ms = 0\nper_host_delay_ms = 0\n"
    )
    env = dict(os.environ, SONJOO_HOME=str(work / "home"))
    command = [binary, "crawl", fixture.origin + "/", "--max-pages", str(fixture.site.size)]
    if no_render:
        command.append("--no-render")
    journal = stop_after_checkpoint(command, work, env)
    with open_journal(journal) as db:
        captures = committed(db)
        completed = captures.keys()
        pending = {url for (url,) in db.execute("SELECT url FROM frontier")}
    assert 500 <= len(completed) < fixture.site.size and completed <= expected
    assert pending and completed.isdisjoint(pending)

    with fixture.lock:
        before = fixture.counts.copy()
    subprocess.run([binary, "crawl", "--resume", journal.stem], cwd=work, env=env, check=True, timeout=600)
    with fixture.lock:
        additional = fixture.counts - before
    refetched = sum(additional[f"GET {url.removeprefix(fixture.origin)}"] for url in completed)
    assert refetched == 0, f"Resume made {refetched} additional GETs for committed URLs"

    snapshot = json.loads(journal.with_suffix(".json").read_text())
    records = snapshot["pageRecords"]
    pages = snapshot["pages"]
    assert len(records) == len(pages) == fixture.site.size
    assert {row["url"] for row in records if row["statusCode"] == 200} == expected
    assert {page["url"] for page in pages if page["status"] == 200} == expected
    with open_journal(journal) as db:
        assert db.execute("PRAGMA quick_check").fetchone() == ("ok",)
        restored = committed(db)
        assert restored.keys() == expected
        assert captures.items() <= restored.items(), "Committed evidence changed after recovery"

    print(f"Verified {len(pages):,} pages after forced stop, with {len(completed):,} committed, "
          f"{len(pending):,} queued at restart, and {refetched} completed-page GETs repeated.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to a built Sonjoo CLI")
    parser.add_argument("--no-render", action="store_true", help="explicitly run the HTTP-only fixture")
    parser.add_argument("--pages", type=int, default=DEFAULT_SCALE_PAGES)
    args = parser.parse_args()
    if args.pages <= 500:
        parser.error("recovery requires more than the 500-page checkpoint")
    binary = args.binary.resolve(strict=True)
    with TemporaryDirectory(prefix="sonjoo-cli-recovery-") as directory, Fixture(Site("healthy", args.pages)) as fixture:
        server = Thread(target=fixture.serve_forever)
        server.start()
        try:
            verify(binary, Path(directory), fixture, args.no_render)
        finally:
            fixture.shutdown()
            server.join()


if __name__ == "__main__":
    main()
