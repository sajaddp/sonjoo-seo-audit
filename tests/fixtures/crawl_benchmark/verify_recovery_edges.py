"""Compare saved-audit recovery with a clean run on the same loopback origin."""
import argparse
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from generator import Fixture, Handler, Site, node
from runner import worker_env
from verify_audit_recovery import checkpoint
from verify_phase_zero import values


class Edge(Handler):
    def response(self, path, index, fault):
        if self.server.case == "host":
            if index == 0:
                links = "".join(f'<a href="{node(n)}">{n}</a>' for n in range(1, self.server.site.size))
                return 200, f"<!doctype html><html><body>{links}</body></html>".encode(), "text/html", {}
            if index is not None:
                return 500, b"<!doctype html><html><body>Oops</body></html>", "text/html", {}
        elif self.server.case == "sitemap" and path == "/sitemap.xml":
            xml = (b'<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><!--'
                   + b"a" * (22 * 1024 * 1024)
                   + f"--><url><loc>{self.server.origin}/</loc></url></urlset>".encode())
            return 200, xml, "text/xml", {}
        elif self.server.case == "entry" and index == 0 and self.server.unhealthy:
            return 500, b"<!doctype html><html>500</html>", "text/html", {}
        return super().response(path, index, fault)


def audit(binary, server, work, interrupt):
    env = worker_env(work)
    config = work / "sonjoo.toml"
    config.write_text("[crawler]\nconcurrency=1\nper_host_concurrency=1\ndelay_ms=60\n"
                      "per_host_delay_ms=60\nmemory_budget_bytes=536870912\n[external_links]\nenabled=false\n")
    output = work / "direct.json.gz"
    command = [binary, "audit", server.origin + "/", "--crawl", "--save", "--config", config,
               "--max-pages", str(server.site.size), "--fail-under", "0", "--format", "json.gz",
               "--output", output, "--no-render", "--categories", "js",
               "--discover-sitemaps" if server.case == "sitemap" else "--no-discover-sitemaps"]

    def run(*extra):
        return subprocess.run(command + list(extra), cwd=work, env=env, timeout=120).returncode

    if server.case == "entry":
        codes = []
        for unhealthy, refresh in [(True, False), (False, False), (False, True), (False, False)]:
            server.unhealthy = unhealthy
            codes.append(run("--refresh") if refresh else run())
            print(f"exit {codes[-1]}, cumulative entry GETs {server.counts['GET /']}")
        assert codes == [2, 0, 0, 0], codes
        return

    if interrupt:
        journal = checkpoint(command, work, env, interrupt)
        with closing(sqlite3.connect(journal)) as db:
            committed, = db.execute("SELECT count(*) FROM completed").fetchone()
        print(f"Interrupted after {committed} commits")
        assert interrupt <= committed < server.site.size
    code = run()
    if code and interrupt and journal.exists():
        with closing(sqlite3.connect(journal)) as db:
            print("Committed after failed resume", db.execute("SELECT count(*) FROM completed").fetchone()[0])
        print("Retry exit", run())
    assert code == 0, code
    result = {key: values(output, key)[0] for key in (
        "completionState", "coverage.measured", "coverage.notFetched",
        "extras.crawl.abandonedHosts", "scoreReliability.crawlScopeLimited")}
    print(result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("case", choices=["host", "sitemap", "entry"])
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    pages, threshold = {"host": (16, 7), "sitemap": (12, 4), "entry": (2, 0)}[args.case]
    with Fixture(Site("healthy", pages)) as fixture, TemporaryDirectory() as root:
        fixture.RequestHandlerClass = Edge
        fixture.case = args.case
        thread = Thread(target=fixture.serve_forever)
        thread.start()
        try:
            control = audit(binary, fixture, Path(root), 0)
            if threshold:
                assert control["coverage.measured"] == (11 if args.case == "host" else pages)
                with TemporaryDirectory() as fresh:
                    resumed = audit(binary, fixture, Path(fresh), threshold)
                assert resumed == control, (resumed, control)
        finally:
            fixture.shutdown()
            thread.join()
