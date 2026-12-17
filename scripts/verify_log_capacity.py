"""Generate a rotated Apache fixture and check the release CLI with independent SQLite reads."""
import argparse
import gzip
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--interrupt", action="store_true", help="Kill the second import mid-file and verify restart separately")
    parser.add_argument("--events", type=int, default=1_000_000)
    parser.add_argument("--binary", type=Path, default=Path("target/release/sonjoo"))
    args = parser.parse_args()
    if args.events < 2:
        parser.error("Use at least two events")
    with tempfile.TemporaryDirectory(prefix="sonjoo-capacity-") as work:
        root = Path(work)
        env = dict(os.environ, SONJOO_HOME=work)
        paths = [root / "access.log.1.gz", root / "access.log"]
        split = args.events // 2
        for index, (first, last) in enumerate(((0, split), (split, args.events))):
            with (gzip.open(paths[index], "wb", compresslevel=1) if index == 0 else paths[index].open("wb")) as out:
                for i in range(first, last):
                    out.write(f'192.0.2.{i % 250 + 1} - - [10/Oct/2000:13:55:{i % 60:02} -0700] '
                              f'"GET /item/{i}?token=private HTTP/1.1" 200 {i} "-" "Example Bot"\n'.encode())

        cmd = [args.binary, "logs", "import", "test", "--max-events", str(args.events), *paths]
        start = time.monotonic()
        result = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=3600)
        elapsed = time.monotonic() - start
        if result.returncode:
            raise RuntimeError(result.stdout + result.stderr[-500:])
        report = json.loads(result.stdout)
        assert report["state"] == "complete" and report["events"] == args.events, report
        assert report["malformed"] == report["possibleOverlaps"] == 0
        report["elapsedSeconds"] = round(elapsed, 3)
        if sys.platform == "linux":
            import resource
            report["peakRssKiB"] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        db = sqlite3.connect(root / "logs/project-test.db")
        try:
            assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
            assert db.execute("SELECT source, count(*) FROM events GROUP BY source").fetchall() == [
                (1, split), (2, args.events - split)]
            assert db.execute("SELECT sum(bytes), count(*) FROM events WHERE status=200 AND target NOT LIKE '%?%'").fetchone() == (
                args.events * (args.events - 1) // 2, args.events)
        finally:
            db.close()
        again = json.loads(subprocess.check_output(cmd, env=env, stderr=subprocess.PIPE, timeout=3600))
        assert again["duplicateFiles"] == 2 and again["events"] == args.events
        if args.interrupt:
            retry = [*cmd]
            retry[3] = "restart"
            with subprocess.Popen(retry, env=env, stderr=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
                for line in proc.stderr:
                    if line.startswith("File 2/2") and int(line.split(" · ")[2].split()[0]) > split:
                        proc.kill()
                        proc.wait(timeout=10)
                        break
                else:
                    raise RuntimeError("Import finished before interruption. Increase --events.")
            status = subprocess.run([args.binary, "logs", "status", "restart"], capture_output=True, env=env, timeout=30)
            partial = json.loads(status.stdout)
            assert status.returncode == 1 and partial["state"] == "incomplete" and partial["events"] == split
            recovered = json.loads(subprocess.check_output(retry, env=env, stderr=subprocess.PIPE, timeout=3600))
            assert recovered["state"] == "complete" and recovered["duplicateFiles"] == 1
            assert recovered["events"] == args.events and recovered["sources"] == 2
            report["recoveredEvents"] = recovered["events"]
        print(json.dumps(report))


if __name__ == "__main__":
    main()
