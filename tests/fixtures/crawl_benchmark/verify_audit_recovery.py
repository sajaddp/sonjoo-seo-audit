"""Force a process restart during a saved audit and check its actual exports."""
import argparse
from collections import Counter
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
import time

from generator import Fixture, Handler, Site, node
from runner import worker_env
from verify_phase_zero import findings, report_digest, values


def checkpoint(command, work, env, threshold):
    with subprocess.Popen(command, cwd=work, env=env) as child:
        try:
            deadline = time.monotonic() + 120
            while child.poll() is None and time.monotonic() < deadline:
                for path in (work / "home/audits.db.audit-work").glob("*/*.sqlite"):
                    with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                        if not db.execute("SELECT 1 FROM sqlite_master WHERE name='completed'").fetchone():
                            continue
                        if db.execute("SELECT count(*) FROM completed WHERE page IS NOT NULL").fetchone()[0] >= threshold:
                            child.kill()
                            child.wait(timeout=5)
                            return path
                time.sleep(0.01)
            raise AssertionError(f"Missing partial checkpoint (exit {child.poll()})")
        finally:
            if child.poll() is None:
                child.kill()


def verify(binary, work, fixture, render):
    # Rules also make independent GETs to the same URL (for example
    # Accept: text/markdown). Count document requests by their HTTP headers.
    documents = Counter()

    class Observer(Handler):
        def response(self, path, index, fault):
            # A fresh browser can request the icon again after interruption.
            # Serve it successfully in both runs without masking any findings.
            if render and path == "/favicon.ico":
                return 200, b'<svg xmlns="http://www.w3.org/2000/svg"/>', "image/svg+xml", {}
            return super().response(path, index, fault)

        def do_GET(self):
            if self.command == "GET" and "text/html" in self.headers.get("Accept", ""):
                with self.server.lock:
                    documents[self.server.origin + self.path] += 1
            super().do_GET()

    fixture.RequestHandlerClass = Observer
    count = fixture.site.size
    expected = {fixture.origin + node(i) for i in range(count)}
    env = worker_env(work)
    config = work / "sonjoo.toml"
    config.write_text("[crawler]\nconcurrency=1\nper_host_concurrency=1\ndelay_ms=10\n"
                      "per_host_delay_ms=10\nmemory_budget_bytes=536870912\n[external_links]\nenabled=false\n")
    output = work / "direct.json.gz"
    command = [binary, "audit", fixture.origin + "/", "--crawl", "--save", "--config", config,
               "--max-pages", str(count), "--no-discover-sitemaps", "--fail-under", "0",
               "--format", "json.gz", "--output", output]
    command.extend(["--render", "--categories", "js"] if render else ["--no-render"])
    journal = checkpoint(command, work, env, max(1, count // 3))
    with closing(sqlite3.connect(journal)) as db:
        completed = {row[0] for row in db.execute("SELECT url FROM completed WHERE page IS NOT NULL")}
        pending = {row[0] for row in db.execute("SELECT url FROM frontier")}
        token, = db.execute("SELECT token FROM audit_start").fetchone()
    assert 0 < len(completed) < count and completed <= expected
    assert pending and completed.isdisjoint(pending)
    # Model an append whose transaction never reached SQLite.
    with journal.with_suffix(".frames").open("ab") as stream:
        stream.write(b"uncommitted")
    with fixture.lock:
        before = documents.copy()
        assert completed <= before.keys()
    subprocess.run(command, cwd=work, env=env, check=True, timeout=600)
    with fixture.lock:
        extra = documents - before
        assert expected <= documents.keys()
    repeated = completed.intersection(extra)
    assert not repeated, repeated
    assert not journal.exists() and not journal.with_suffix(".frames").exists()
    with closing(sqlite3.connect(work / "home/audits.db")) as db:
        assert db.execute("PRAGMA quick_check").fetchone() == ("ok",)
        audit_id, = db.execute("SELECT audit_id FROM audit_checkpoints WHERE token=?", (token,)).fetchone()
        assert db.execute("SELECT audit_id, pages_audited, status FROM audits").fetchall() == [
            (audit_id, count, "completed")]
        rows, = db.execute("SELECT count(*) FROM audit_results").fetchone()
    saved = work / "saved.json.gz"
    with saved.open("wb") as stream:
        subprocess.run([binary, "report", audit_id, "--format", "json.gz"],
                       cwd=work, env=env, stdout=stream, check=True, timeout=120)
    assert report_digest(output) == report_digest(saved, wrapped=True)
    pages = values(output, "coverage.pages.item")
    assert len(pages) == count and set(pages) == expected
    assert values(output, "completionState") == ["completed"]
    result = findings(output)
    assert result["rows"] == rows == count * result["rules"] > 0
    if render:
        assert values(output, "coverage.discovery.javascript.pagesRendered") == [count]
        # Independent live observations can differ in timestamps and timings.
        # Compare every JS finding, its evidence, coverage and scoring instead.
        control = work / "control.json.gz"
        clean = [control if arg == output else arg for arg in command]
        subprocess.run(clean, cwd=work, env=env, check=True, timeout=600)
        for key in ("coverage", "categoryResults", "overallScoreExact", "scoreReliability",
                    "ruleCoverage", "extras.linkScores", "extras.linkScoreSummary"):
            resumed = values(output, key)
            assert resumed and resumed == values(control, key), key
    else:
        assert result["seededTitleFinding"]
    print(f"Verified {count} pages, {len(completed)} committed before restart, "
          f"zero repeated committed document GETs, {rows} findings and both exports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--render", action="store_true")
    parser.add_argument("--pages", type=int, default=128)
    args = parser.parse_args()
    if args.pages < 3:
        parser.error("Use at least three pages for interruption")
    with TemporaryDirectory() as root, Fixture(Site("rendered" if args.render else "healthy", args.pages)) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            verify(args.binary.resolve(strict=True), Path(root), server, args.render)
        finally:
            server.shutdown()
            thread.join()
