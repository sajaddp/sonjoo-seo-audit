"""Measure saved Client and Branded exports on Linux. Requires psutil and Poppler."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time
import urllib.request

import psutil

from generator import Fixture, Site


def seed(binary, work):
    work.mkdir(mode=0o700)
    config = work / "fixture.toml"
    config.write_text("""[crawler]
max_pages = 1000
concurrency = 10
per_host_concurrency = 5
delay_ms = 0
per_host_delay_ms = 0
[external_links]
enabled = false
""")
    with Fixture(Site("healthy", 1000)) as fixture:
        thread = threading.Thread(target=fixture.serve_forever)
        thread.start()
        try:
            subprocess.run([binary, "audit", fixture.origin + "/", "--crawl", "--save",
                            "--config", config, "--fail-under", "0", "--format", "json.gz",
                            "--output", work / "audit.json.gz"], cwd=work, timeout=900,
                           env=dict(os.environ, SONJOO_HOME=str(work / "home")),
                           stdout=subprocess.DEVNULL, check=True)
        finally:
            fixture.shutdown()
            thread.join()


def high_water(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    raise RuntimeError("Linux VmHWM unavailable")


def measure(process, url, token, output, branded):
    payload = json.dumps({"agency": "Fixture Agency", "client": "Fixture Client"}).encode()
    request = urllib.request.Request(url, data=payload if branded else None, headers={
        "X-Sonjoo-Token": token, "Content-Type": "application/json"})
    root = psutil.Process(process.pid)
    browser = Path(os.environ["SONJOO_CHROMIUM"]).resolve()
    seen = set()
    helpers = set()

    at_launch = None

    def resident(proc):
        nonlocal at_launch
        total = proc.memory_info().rss
        for child in proc.children():
            try:
                if Path(child.exe()) == browser:
                    if at_launch is None:
                        at_launch = high_water(root.pid)
                    seen.add(child)
                else:
                    helpers.add(child)
                    total += resident(child)
            except psutil.NoSuchProcess:
                continue
        return total

    def download():
        with urllib.request.urlopen(request, timeout=180) as response, output.open("wb") as file:
            shutil.copyfileobj(response, file)

    initial = high_water(root.pid)
    peak = samples = 0
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=1) as pool:
        future = pool.submit(download)
        while not future.done():
            peak = max(peak, resident(root))
            samples += 1
            time.sleep(.005)
        future.result()
    elapsed = time.monotonic() - start
    hwm = high_water(root.pid)
    if not seen or root.children() or any(p.is_running() for p in seen | helpers):
        raise RuntimeError("Browser not observed or child process left running")
    pages = subprocess.check_output(["pdftotext", output, "-"], text=True).rstrip().split("\f")
    if len(pages) < 2 or not all(p.strip() for p in pages):
        raise RuntimeError("Empty or unpaginated PDF")
    for marker in ("Fixture Agency", "Fixture Client"):
        if (marker in pages[0]) != branded:
            raise RuntimeError("Incorrect PDF branding")
    return dict(kind="branded" if branded else "client", seconds=round(elapsed, 3),
                initialHwmKiB=initial, browserStartHwmKiB=at_launch,
                serverHwmKiB=hwm, sampledTreeKiB=peak // 1024,
                samples=samples, helpers=len(helpers), browserRootsExcluded=len(seen),
                bytes=output.stat().st_size, pdfPages=len(pages))


def trial(binary, work, branded):
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        home = base / "home"
        home.mkdir()
        shutil.copyfile(work / "home/audits.db", home / "audits.db")
        with sqlite3.connect(home / "audits.db") as db:
            (audit, count), = db.execute("SELECT audit_id,pages_audited FROM audits WHERE status='completed'")
            if count != 1000:
                raise RuntimeError(f"Expected 1000 pages, got {count}")
        db.close()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with subprocess.Popen([binary, "serve", "--no-open", "--port", str(port)], cwd=tmp,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              env=dict(os.environ, SONJOO_HOME=str(home))) as proc:
            try:
                for _ in range(500):
                    if (home / "serve.json").exists():
                        break
                    if proc.poll() is not None:
                        raise RuntimeError("Dashboard failed to start")
                    time.sleep(.02)
                token = json.loads((home / "serve.json").read_text())["token"]
                url = f"http://127.0.0.1:{port}/api/audits/{audit}/export?format=pdf"
                return measure(proc, url, token, base / "report.pdf", branded)
            finally:
                proc.terminate()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("work", type=Path)
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    directory = args.work.resolve()
    if not directory.exists():
        seed(executable, directory)
    with (directory / "home/audits.db").open("rb") as f:
        database = hashlib.file_digest(f, "sha256").hexdigest()
    with executable.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    for _ in range(3):
        for custom in (False, True):
            print(json.dumps(dict(binary=digest, database=database, **trial(executable, directory, custom))), flush=True)
