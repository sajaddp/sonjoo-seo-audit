#!/usr/bin/env python3
"""Stop the real CLI mid-crawl and verify durable recovery at its page limit."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
import time

from generator import Fixture, MAX_PAGES, Site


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


def verify(binary, work, fixture):
    expected = {fixture.origin + row["path"] for row in fixture.site.oracle()["records"]}
    (work / "sonjoo.toml").write_text(
        "[crawler]\nconcurrency = 10\nper_host_concurrency = 5\ndelay_ms = 0\nper_host_delay_ms = 0\n"
    )
    env = dict(os.environ, SONJOO_HOME=str(work / "home"))
    journal = stop_after_checkpoint([binary, "crawl", fixture.origin + "/", "--max-pages", str(MAX_PAGES)], work, env)
    with open_journal(journal) as db:
        completed = {url for (url,) in db.execute("SELECT url FROM completed")}
        pending = {url for (url,) in db.execute("SELECT url FROM frontier")}
    assert 500 <= len(completed) < MAX_PAGES and completed <= expected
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
    assert len(records) == len(pages) == MAX_PAGES
    assert {row["url"] for row in records if row["statusCode"] == 200} == expected
    assert {page["url"] for page in pages if page["status"] == 200} == expected
    with open_journal(journal) as db:
        assert {url for (url,) in db.execute("SELECT url FROM completed")} == expected

    print(f"Verified {len(pages):,} pages after forced stop, with {len(completed):,} committed, "
          f"{len(pending):,} queued at restart, and {refetched} completed-page GETs repeated.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to a built Sonjoo CLI")
    binary = parser.parse_args().binary.resolve(strict=True)
    with TemporaryDirectory(prefix="sonjoo-cli-recovery-") as directory, Fixture(Site("healthy", MAX_PAGES)) as fixture:
        server = Thread(target=fixture.serve_forever)
        server.start()
        try:
            verify(binary, Path(directory), fixture)
        finally:
            fixture.shutdown()
            server.join()


if __name__ == "__main__":
    main()
