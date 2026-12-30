#!/usr/bin/env python3
"""Select CI jobs from the complete change range of a GitHub event."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess


JOBS = ("markdown", "lean", "rust", "browser", "rules", "docs", "examples", "mcp")
ALL = frozenset(JOBS)
RUNTIME = frozenset({"rust", "browser", "rules", "examples", "mcp"})
MARKDOWN_ONLY = {
    "README.md", "SECURITY.md",
    "docs/sentence-embeddings.md", "docs/RELEASING.md", "docs/todo.md",
    "docs/SCORING_RULE_EVIDENCE.md", "docs/crawl-benchmark.csv", "docs/inventory-benchmark.csv",
}
SYNCED_DOCS = {"SUPPORT.md", "docs/DEVELOPMENT.md", "docs/RULE_VALIDATION.md", "docs/CRAWL_BENCHMARK.md",
               "docs/INVENTORY_BENCHMARK.md", "docs/METHODOLOGY.md", "docs/SCORING.md"}
# These are read by the CLI, API, and AI documentation verifiers.
EXAMPLE_DOCS = {
    "ai/mcp.md", "ai/review-reports.md", "api/quickstart.md", "api/reference.md",
    "cli/configuration.md", "cli/exit-codes.md", "cli/exports.md", "guides/audit-and-crawl.md",
    "guides/ci-gates.md", "rust/embedding.md", "start/first-audit.md", "start/install.md",
}
PACKAGE_SOURCES = {
    "scripts/Sonjoo.command",
    "scripts/macos_launcher.m", "scripts/package_linux.py", "scripts/package_macos.py",
    "scripts/package_release.py", "scripts/package_windows.py", "scripts/smoke_release.py",
    "scripts/package_mcpb.py", "scripts/smoke_mcpb.py", "scripts/test_package_mcpb.py",
    "tests/desktop_launcher.rs",
}
PACKAGE_NOTICES = {
    "assets/browser/AXE_LICENSE", "assets/browser/NOTICE.md", "assets/browser/WEB_VITALS_LICENSE",
    "assets/browser/axe.source.js",
}
BUILD_INPUTS = {"Cargo.toml", "Cargo.lock", "build.rs", "rust-toolchain", "rust-toolchain.toml"}
CI_FILES = {"scripts/ci_changes.py", "scripts/test_ci_changes.py", "scripts/ci_markdown.py", "scripts/test_ci_markdown.py"}
WORKFLOW_CI_FILES = {"scripts/ci_rust_tests.py", "scripts/test_ci_workflow_selection.py"}
WORKFLOW_MARKDOWN = {"docs/CI.md", ".github/FUNDING.yml"}
RULE_DOCS_INPUTS = {"assets/audit/areas.tsv", "assets/audit/checks.tsv", "assets/audit/options.json"}
RULE_DOCS_CONTRACT = re.compile(r"tests/fixtures/rule_validation/[^/]+\.json\Z")
DRAFT_JOBS = frozenset({"markdown", "lean", "rust", "docs"})
RULE_CHECKS = {"scripts/verify_rule_validation.py", "scripts/test_verify_rule_validation.py", "tests/rule_validation.rs"}
CHROMIUM_INPUTS = {"tests/browser/package.json", "tests/browser/package-lock.json", "tests/fixtures/browser_sites.py"}
BROWSER_CHECKS = {
    "scripts/verify_crawl_profiles.py", "scripts/verify_entry_responses.py", "scripts/verify_signal_cleanup.py",
    "scripts/verify_log_analysis.py", "scripts/verify_log_counts.py", "scripts/verify_log_formats.py",
    "scripts/verify_log_identity.py", "scripts/verify_log_inventories.py", "scripts/verify_log_reports.py",
    "scripts/verify_log_transfer.py", "tests/browser_live.rs", "tests/fixtures/entry-responses.json",
    "tests/fixtures/model11_site.py", "tests/tools.mjs", "tests/report-planning.mjs", "tests/search-insights.mjs",
}
BENCHMARK_CHECKS = {
    "scripts/compare_crawl_benchmarks.py", "scripts/test_compare_crawl_benchmarks.py",
    "tests/crawl_benchmark.rs",
}
SHA = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})\Z", re.ASCII)


def jobs_for_path(path):
    if path.startswith("proofs/"):
        return {"lean"}
    if path == "src/resource.rs" or path.startswith("src/resource/"):
        return RUNTIME | {"lean"}
    if (path in MARKDOWN_ONLY or path.startswith(("docs/examples/", "docs/images/"))
            or re.fullmatch(r"docs/releases/[^/]+\.md", path)):
        return {"markdown"}
    if path == "docs/CUSTOM_EXTRACTION.md":
        return {"markdown", "rust"}  # Included by tests/config_custom.rs.
    if path in SYNCED_DOCS:
        return {"markdown", "docs"}
    if path == "scripts/donation_assets.rs" or path.startswith("docs/site/public/donations/"):
        return {"docs", "rust", "browser"}
    if path.startswith("docs/site/"):
        if path == "docs/site/src/content/docs/resources/troubleshooting.md":
            return {"markdown", "docs", "rust"}  # Included by src/server.rs.
        if path.startswith("docs/site/examples/mcp/"):
            return {"mcp"}
        if path.startswith("docs/site/examples/"):
            return {"examples"}
        if path.removeprefix("docs/site/src/content/docs/") in EXAMPLE_DOCS:
            return {"markdown", "docs", "examples"}
        return {"docs", "markdown"} if path.endswith(".md") else {"docs"}
    if path in BUILD_INPUTS or path.startswith(".cargo/"):
        return RUNTIME
    if path.startswith("assets/report/"):
        return {"rust", "browser"}
    if path == "ui/images/sonjoo-mark.png" or path.startswith("ui/fonts/"):
        return {"rust", "browser", "docs"}
    if path in PACKAGE_SOURCES or path.startswith("scripts/packaging/"):
        return {"rust"}
    if path in PACKAGE_NOTICES:
        return {"markdown", "rust"}
    if path == "src/mcp.rs" or path.startswith(("src/mcp/", "assets/mcp/")):
        return {"rust", "examples", "mcp"}
    if path.startswith(("src/", "assets/")):
        # Audit outcomes also feed downstream CLI, API, and MCP examples.
        return RUNTIME
    if path.startswith("ui/"):
        return {"rust", "browser"}
    if path == "tests/fixtures/sites.py":
        return RUNTIME
    if path in RULE_CHECKS or path.startswith(("tests/rule_validation/", "tests/fixtures/rule_validation/", "tests/network_support/")):
        return {"rust", "rules"}
    if path in CHROMIUM_INPUTS:
        return {"rust", "browser", "rules"}
    if path == "scripts/verify_workflows.py":
        return {"markdown", "rust", "browser"}
    if path in BROWSER_CHECKS or path.startswith("tests/browser/"):
        return {"rust", "browser"}
    if path in BENCHMARK_CHECKS or path.startswith("tests/fixtures/crawl_benchmark/"):
        return {"rust", "browser"}
    if re.fullmatch(r"tests/[^/]+\.rs", path):
        # Standalone Cargo integration tests, after the special targets above.
        return {"rust"}
    if path.startswith("tests/"):
        return RUNTIME
    if path.startswith((".agents/", ".claude/", ".claude-plugin/", "plugins/sonjoo/")):
        return {"markdown", "rust"}
    if path == "LICENSE" or path == "THIRD_PARTY_NOTICES.md" or path.startswith("LICENSES/"):
        return RUNTIME | {"markdown"}
    return None


def workflow_jobs_for_path(path):
    if path in WORKFLOW_MARKDOWN:
        return {"markdown"}
    jobs = jobs_for_path(path)
    if jobs is None and path.endswith(".md"):
        # Keep the existing comprehensive checks for unclassified documentation.
        return ALL - {"lean"}
    if jobs is None:
        return None
    if path in RULE_DOCS_INPUTS or RULE_DOCS_CONTRACT.fullmatch(path):
        return jobs | {"docs"}
    if path == "docs/site/src/content/docs/api/runs-and-findings.md":
        return jobs | {"examples"}
    return jobs


def classify(paths, *, workflow_selection=False):
    if not paths:
        return ALL, "empty-diff"
    ci_files = CI_FILES | WORKFLOW_CI_FILES if workflow_selection else CI_FILES
    if ci_files.intersection(paths) or any(path.startswith(".github/workflows/") for path in paths):
        return ALL, "workflow-change"
    route = workflow_jobs_for_path if workflow_selection else jobs_for_path
    changed = set()
    for path in paths:
        jobs = route(path)
        if jobs is None:
            return ALL, "unmapped-path"
        changed.update(jobs)
    return frozenset(changed), "changed-files"


def git(repo, *args):
    return subprocess.run(
        ["git", *args], cwd=repo, check=True, capture_output=True, timeout=30,
    ).stdout


def sha(value):
    if not isinstance(value, str) or SHA.fullmatch(value) is None or not value.strip("0"):
        raise ValueError("missing commit SHA")
    return value


def file_changes(repo, start, end):
    # Disabling rename detection treats a move as a deletion and an addition.
    names = git(repo, "diff", "--no-ext-diff", "--no-renames", "--name-only", "-z", start, end, "--")
    if not names:
        return set()
    if not names.endswith(b"\0"):
        raise ValueError("unexpected git diff output")
    return {os.fsdecode(name) for name in names[:-1].split(b"\0")}


def changed_paths(repo, event_name, event):
    checkout = sha(git(repo, "rev-parse", "HEAD").decode("ascii").strip())
    if git(repo, "rev-parse", "--is-shallow-repository").strip() != b"false":
        raise ValueError("shallow checkout")
    if event_name == "pull_request":
        request = event["pull_request"]
        base = sha(request["base"]["sha"])
        head = sha(request["head"]["sha"])
        bases = git(repo, "merge-base", "--all", base, head).decode("ascii").split()
        if len(bases) != 1:
            raise ValueError("ambiguous merge base")
        parents = git(repo, "show", "-s", "--format=%P", checkout).decode("ascii").split()
        if parents != [base, head]:
            raise ValueError("checkout is not the expected GitHub merge commit")
        # Keep the complete PR diff, including changes that now also exist on
        # the base branch, and detect edits introduced by the tested merge.
        return file_changes(repo, sha(bases[0]), head) | file_changes(repo, base, checkout)
    if event_name == "push":
        base = sha(event["before"])
        head = sha(event["after"])
    else:
        group = event["merge_group"]
        base = sha(group["base_sha"])
        head = sha(group["head_sha"])
        git(repo, "merge-base", "--is-ancestor", base, head)
    if head != checkout:
        raise ValueError("checkout does not match the event")
    return file_changes(repo, base, head)


def select_jobs(repo, event_name, event_path, *, workflow_selection=False):
    if event_name == "release_tag":
        return ALL, "release-tag"
    if event_name not in {"pull_request", "push", "merge_group"}:
        return ALL, "unhandled-event"
    try:
        event = json.loads(event_path.read_text(encoding="utf-8"))
        paths = changed_paths(repo, event_name, event)
    except (KeyError, TypeError, ValueError, OSError, subprocess.SubprocessError):
        return ALL, "unavailable-diff"
    if workflow_selection and event_name == "push" and "Cargo.toml" in paths:
        return ALL, "manifest-change"
    return classify(paths, workflow_selection=workflow_selection)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--event", required=True)
    parser.add_argument("--event-path", type=Path, required=True)
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    parser.add_argument("--workflow-selection", action="store_true", help="include additional workflow input paths")
    parser.add_argument("--draft", action="store_true", help="select fast checks for a draft pull request")
    args = parser.parse_args()
    if args.draft and (not args.workflow_selection or args.event != "pull_request"):
        parser.error("--draft requires --workflow-selection and a pull_request event")
    selected, reason = select_jobs(args.repo, args.event, args.event_path, workflow_selection=args.workflow_selection)
    if args.draft:
        selected = selected & DRAFT_JOBS or {"markdown"}
    for job in JOBS:
        print(f"{job}={'true' if job in selected else 'false'}")
    print(f"reason={reason}")


if __name__ == "__main__":
    main()
