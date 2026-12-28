#!/usr/bin/env python3
"""Verify CI routing and the Git ranges used to classify changes."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from ci_changes import ALL, RUNTIME, changed_paths, classify, select_jobs


class PathRoutingTests(unittest.TestCase):
    def test_readme_and_published_support_instructions(self):
        self.assertEqual(classify({"README.md"})[0], {"markdown"})
        self.assertEqual(classify({"SUPPORT.md"})[0], {"markdown", "docs"})
        self.assertEqual(classify({"scripts/donation_assets.rs"})[0], {"docs", "rust", "browser"})
        self.assertEqual(classify({"docs/site/public/donations/solana.svg"})[0], {"docs", "rust", "browser"})

    def test_website_and_executable_examples_are_separate(self):
        expected = {
            "docs/site/src/styles/theme.css": {"docs"},
            "docs/site/src/content/docs/api/reference.md": {"markdown", "docs", "examples"},
            "docs/site/src/content/docs/ai/mcp.md": {"markdown", "docs", "examples"},
            "docs/site/src/content/docs/start/install.md": {"markdown", "docs", "examples"},
            "docs/site/examples/cli/verify.py": {"examples"},
            "docs/site/examples/mcp/verify.mjs": {"mcp"},
            "docs/DEVELOPMENT.md": {"markdown", "docs"},
            "docs/SCORING.md": {"markdown", "docs"},
            "docs/INVENTORY_BENCHMARK.md": {"markdown", "docs"},
        }
        for path, jobs in expected.items():
            with self.subTest(path=path):
                self.assertEqual(classify({path})[0], jobs)

    def test_shared_product_inputs_route_downstream_checks(self):
        for path in ("src/engine/runtime.rs", "assets/audit/checks.tsv", "tests/fixtures/sites.py"):
            with self.subTest(path=path):
                self.assertEqual(classify({path})[0], RUNTIME)
        self.assertEqual(classify({"assets/report/theme.css"})[0], {"rust", "browser"})
        self.assertEqual(classify({"ui/fonts/vazirmatn.woff2"})[0], {"rust", "browser", "docs"})
        self.assertEqual(classify({"Cargo.lock"})[0], RUNTIME)

    def test_mcp_only_and_dashboard_only_changes(self):
        for path in ("src/mcp.rs", "src/mcp/protocol.rs"):
            with self.subTest(path=path):
                self.assertEqual(classify({path})[0], {"rust", "examples", "mcp"})
        self.assertEqual(classify({"ui/workbench/app.js"})[0], {"rust", "browser"})

    def test_specific_test_and_package_changes(self):
        expected = {
            "tests/browser/dashboard.mjs": {"rust", "browser"},
            "tests/browser/package.json": {"rust", "browser", "rules"},
            "tests/browser/package-lock.json": {"rust", "browser", "rules"},
            "tests/fixtures/rule_validation/core.json": {"rust", "rules"},
            "tests/network_support/mod.rs": {"rust", "rules"},
            "scripts/verify_workflows.py": {"markdown", "rust", "browser"},
            "scripts/packaging/windows/Sonjoo.wxs": {"rust"},
            "scripts/package_macos.py": {"rust"},
            "scripts/package_mcpb.py": {"rust"},
            "scripts/smoke_mcpb.py": {"rust"},
            "scripts/packaging/mcpb/manifest.json": {"rust"},
            "assets/mcp/tools.json": {"rust", "examples", "mcp"},
            "assets/browser/axe.source.js": {"markdown", "rust"},
            "assets/browser/WEB_VITALS_LICENSE": {"markdown", "rust"},
        }
        for path, jobs in expected.items():
            with self.subTest(path=path):
                self.assertEqual(classify({path})[0], jobs)

    def test_unknown_paths_workflows_and_empty_diffs_run_everything(self):
        expected = {
            ".github/workflows/docs.yml": "workflow-change",
            "scripts/ci_changes.py": "workflow-change",
            "scripts/ci_markdown.py": "workflow-change",
            "new-component/index.js": "unmapped-path",
        }
        for path, reason in expected.items():
            with self.subTest(path=path):
                self.assertEqual(classify({"README.md", path}), (ALL, reason))
        self.assertEqual(classify(set()), (ALL, "empty-diff"))


class GitEventTests(unittest.TestCase):
    def setUp(self):
        temporary = self.enterContext(tempfile.TemporaryDirectory())
        self.directory = Path(temporary)
        self.repo = self.directory / "repo"
        self.repo.mkdir()
        self.event_path = self.directory / "event.json"
        self.git("init", "--initial-branch=main", "--quiet")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.com")
        self.git("config", "commit.gpgsign", "false")
        self.git("config", "core.hooksPath", str(self.directory / "empty-hooks"))
        self.first = self.commit("initial", {"README.md": "old", "src/engine.rs": "old engine"})

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.repo, check=True, capture_output=True, text=True, timeout=10,
        ).stdout.strip()

    def write_files(self, files):
        for path, content in files.items():
            file = self.repo / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(content, encoding="utf-8")

    def commit(self, message, files):
        self.write_files(files)
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", message)
        return self.git("rev-parse", "HEAD")

    def merge_topic(self, files=None):
        self.git("checkout", "--quiet", "main")
        self.git("merge", "--no-ff", "--no-commit", "topic")
        return self.commit("synthetic merge", files or {})

    @staticmethod
    def pr_event(base, head):
        return {"pull_request": {"base": {"sha": base}, "head": {"sha": head}}}

    def route(self, event_type, payload):
        self.event_path.write_text(json.dumps(payload), encoding="utf-8")
        return select_jobs(self.repo, event_type, self.event_path)

    def test_pull_request_uses_all_commits_and_excludes_base_only_changes(self):
        self.git("checkout", "--quiet", "-b", "topic")
        self.commit("earlier engine change", {"src/engine.rs": "new engine"})
        head = self.commit("readme change", {"README.md": "new"})
        self.git("checkout", "--quiet", "main")
        base = self.commit("base only", {"scripts/package_macos.py": "new packaging"})
        self.merge_topic()
        self.assertEqual(changed_paths(self.repo, "pull_request", self.pr_event(base, head)), {"README.md", "src/engine.rs"})
        self.assertEqual(self.route("pull_request", self.pr_event(base, head)), (RUNTIME | {"markdown"}, "changed-files"))

    def test_pull_request_includes_authored_changes_and_merge_result(self):
        self.git("checkout", "--quiet", "-b", "topic")
        head = self.commit("feature engine", {"src/engine.rs": "same new engine"})
        self.git("checkout", "--quiet", "main")
        base = self.commit("landed engine", {"src/engine.rs": "same new engine"})
        self.merge_topic({"ui/workbench/base.css": "integration-only edit"})
        self.assertEqual(changed_paths(self.repo, "pull_request", self.pr_event(base, head)), {"src/engine.rs", "ui/workbench/base.css"})
        self.assertEqual(self.route("pull_request", self.pr_event(base, head))[0], RUNTIME)

    def test_pull_request_rejects_a_checkout_without_the_expected_merge(self):
        head = self.commit("readme change", {"README.md": "new"})
        self.assertEqual(self.route("pull_request", self.pr_event(self.first, head)), (ALL, "unavailable-diff"))

    def test_push_checks_entire_range_and_both_sides_of_renames(self):
        self.git("mv", "src/engine.rs", "engine.tmp")
        images = self.repo / "docs/images"
        images.mkdir(parents=True)
        self.git("mv", "engine.tmp", "docs/images/engine.txt")
        self.commit("rename", {})
        head = self.commit("readme change", {"README.md": "new"})
        event = {"before": self.first, "after": head}
        self.assertEqual(changed_paths(self.repo, "push", event), {"src/engine.rs", "docs/images/engine.txt", "README.md"})
        self.assertEqual(self.route("push", event)[0], RUNTIME | {"markdown"})

    def test_merge_queue_classifies_both_constituent_changes(self):
        self.commit("support change", {"SUPPORT.md": "new"})
        head = self.commit("rule fixture change", {"tests/fixtures/rule_validation/core.json": "{}"})
        group = {"merge_group": {"base_sha": self.first, "head_sha": head}}
        self.assertEqual(self.route("merge_group", group), ({"markdown", "docs", "rust", "rules"}, "changed-files"))

    def test_missing_shas_empty_diff_and_unhandled_events(self):
        for missing in ("0" * 40, "a" * 40, "HEAD", None):
            with self.subTest(missing=missing):
                self.assertEqual(self.route("push", {"before": missing, "after": self.first}), (ALL, "unavailable-diff"))
        self.assertEqual(self.route("push", {"before": self.first, "after": self.first}), (ALL, "empty-diff"))
        self.assertEqual(self.route("workflow_dispatch", {}), (ALL, "unhandled-event"))
        self.event_path.write_text("[", encoding="utf-8")
        self.assertEqual(select_jobs(self.repo, "push", self.event_path), (ALL, "unavailable-diff"))

    def test_shallow_checkout_falls_back_conservatively(self):
        head = self.commit("readme change", {"README.md": "new"})
        clone = self.directory / "clone"
        self.git("clone", "--quiet", "--depth", "1", self.repo.as_uri(), str(clone))
        self.event_path.write_text(json.dumps({"before": self.first, "after": head}), encoding="utf-8")
        self.assertEqual(select_jobs(clone, "push", self.event_path), (ALL, "unavailable-diff"))

    def test_cli_emits_all_github_outputs(self):
        head = self.commit("readme change", {"README.md": "new"})
        self.event_path.write_text(json.dumps({"before": self.first, "after": head}), encoding="utf-8")
        script = Path(__file__).resolve().with_name("ci_changes.py")
        output = subprocess.check_output(
            [sys.executable, str(script), "--event", "push", "--event-path", str(self.event_path)],
            cwd=self.repo, text=True, timeout=10,
        )
        values = dict(line.split("=", 1) for line in output.splitlines())
        self.assertEqual({key: values.pop(key) for key in ("markdown", "reason")}, {
            "markdown": "true", "reason": "changed-files",
        })
        self.assertEqual(values, dict.fromkeys(ALL - {"markdown"}, "false"))


if __name__ == "__main__":
    unittest.main()
