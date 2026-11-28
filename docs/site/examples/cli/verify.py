"""Run the documented Sonjoo CLI examples against the repository's HTTP fixture."""

import argparse
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import threading


SITE = Path(__file__).resolve().parents[2]
ROOT = SITE.parents[1]
DOCS = SITE / "src/content/docs"
SNIPPET = re.compile(r"<!-- docs-test:(\S+) -->\n~~~sh\n(.*?)\n~~~", re.DOTALL)
CASES = {
    "installation": ("start/install.md", 0),
    "title-finding": ("start/first-audit.md", 0),
    "resume-crawl": ("guides/audit-and-crawl.md", 0),
    "coverage-gate": ("guides/ci-gates.md", 0),
    "ci-gates": ("guides/ci-gates.md", 1),
    "configuration": ("cli/configuration.md", 0),
    "invalid-audit": ("cli/exit-codes.md", 2),
    "report-exports": ("cli/exports.md", 0),
}


def run_example(name, parent, env):
    page, expected_status = CASES[name]
    snippets = dict(SNIPPET.findall((DOCS / page).read_text(encoding="utf-8")))
    working_dir = parent / name
    working_dir.mkdir()
    result = subprocess.run(
        ["sh", "-eu"],
        cwd=working_dir,
        input=snippets[name],
        env={**env, "TMPDIR": str(working_dir)},
        text=True,
        capture_output=True,
        timeout=90,
    )
    assert result.returncode == expected_status, (
        f"{page} [{name}] exited {result.returncode}, expected {expected_status}"
        f"\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    return working_dir, result


def read_json(directory, filename):
    return json.loads((directory / filename).read_text(encoding="utf-8"))


def verify_examples(workspace, env, target):
    _, installation = run_example("installation", workspace, env)
    assert re.search(r"^sonjoo \d+\.\d+\.\d+", installation.stdout, re.MULTILINE)
    assert "Usage: sonjoo <COMMAND>" in installation.stdout
    assert "Sonjoo Doctor" in installation.stdout

    directory, title_result = run_example("title-finding", workspace, env)
    assert not title_result.stdout.strip() and "Report saved to:" in title_result.stderr
    report = read_json(directory, "audit.json")
    finding, = report["categoryResults"][0]["results"]
    missing_title = f"{target}/healthy?remove-title=1"
    assert finding["ruleId"] == "core-title-present"
    assert finding["status"] == "fail"
    assert finding["details"] == {"found": False, "pageUrl": missing_title}
    fix, = report["reportSummary"]["fixQueue"]
    assert fix["ruleId"] == "core-title-present" and fix["affectedUrls"] == 1

    directory, crawl_result = run_example("resume-crawl", workspace, env)
    ids = re.findall(r"^  Crawl ID: (\S+)$", crawl_result.stdout, re.MULTILINE)
    assert len(ids) == 4 and len(set(ids)) == 1, crawl_result.stdout
    assert "Pages crawled: 1" in crawl_result.stdout
    assert "Pages crawled: 3" in crawl_result.stdout
    report = read_json(directory, "crawl-report.json")
    assert report["crawledPages"] == 3
    assert set(report["coverage"]["pages"]) == {
        f"{target}/crawl-branch/",
        f"{target}/crawl-branch/first",
        f"{target}/crawl-branch/second",
    }

    directory, _ = run_example("coverage-gate", workspace, env)
    coverage = read_json(directory, "coverage-audit.json")["gate"]["coverage"]
    assert coverage == {
        "minCoverage": 100,
        "measured": 3,
        "attempted": 3,
        "percent": 100,
        "passed": True,
    }

    directory, gate_result = run_example("ci-gates", workspace, env)
    assert "Audit exit code: 1" in gate_result.stdout
    assert read_json(directory, "passing-audit.json")["gate"]["exitCode"] == 0
    gate = read_json(directory, "failing-audit.json")["gate"]
    assert gate["exitCode"] == 1
    required, = gate["failedCiRules"]
    assert required == {"ruleId": "core-title-present", "pages": [missing_title]}

    _, config_result = run_example("configuration", workspace, env)
    decoder = json.JSONDecoder()
    validation, end = decoder.raw_decode(config_result.stdout)
    assert validation["valid"] is True, validation
    config = json.loads(config_result.stdout[end:])
    assert config["project"]["name"] == "Documentation checks"
    assert config["crawler"]["respect_robots"] is True
    assert config["ci"] == {"fail_under": 75, "min_coverage": 90}

    directory, error_result = run_example("invalid-audit", workspace, env)
    assert json.loads(error_result.stdout)["error"] is True
    assert not (directory / "unexpected.json").exists()

    directory, _ = run_example("report-exports", workspace, env)
    live = read_json(directory, "live.json")
    saved = read_json(directory, "saved.json")
    assert live["url"] == f"{target}/healthy"
    assert saved["audit"]["auditId"]
    assert saved["result"]["ruleCoverage"] == live["ruleCoverage"]
    assert saved["result"]["reportSummary"] == live["reportSummary"]
    html = (directory / "audit.html").read_text(encoding="utf-8")
    assert "<!doctype html>" in html.lower() and "Sonjoo" in html


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, nargs="?", default=ROOT / "target/debug/sonjoo")
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error(f"build Sonjoo with cargo build --locked or specify its binary: {binary}")

    fixture = runpy.run_path(str(ROOT / "tests/fixtures/sites.py"))["FixtureServer"]
    with tempfile.TemporaryDirectory(prefix="sonjoo-docs-cli-") as tmp:
        workspace = Path(tmp).resolve()
        bin_dir = workspace / "bin"
        bin_dir.mkdir()
        (bin_dir / "sonjoo").symlink_to(binary)
        with fixture(("127.0.0.1", 0)) as server:
            url = f"http://127.0.0.1:{server.server_port}"
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                verify_examples(workspace, {
                    **os.environ,
                    "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}",
                    "SONJOO_HOME": str(workspace / "history"),
                    "SONJOO_DOCS_TARGET": url,
                }, url)
            finally:
                server.shutdown()
                worker.join()

    print(f"Passed {len(CASES)} documented CLI examples against the local fixture.")


if __name__ == "__main__":
    main()
