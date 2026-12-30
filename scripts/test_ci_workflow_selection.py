#!/usr/bin/env python3
"""Verify workflow-specific CI routing and the Cargo target handoff."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

import ci_changes
from ci_changes import ALL, DRAFT_JOBS, RUNTIME, classify, select_jobs
from ci_rust_tests import deferred_targets


class WorkflowRoutingTests(unittest.TestCase):
    def test_documentation_selects_only_its_consumers(self):
        for path, expected in (
            ("docs/releases/v1.9.0.md", {"markdown"}),
            ("docs/SCORING_RULE_EVIDENCE.md", {"markdown"}),
            ("docs/crawl-benchmark.csv", {"markdown"}),
            ("docs/inventory-benchmark.csv", {"markdown"}),
            ("docs/METHODOLOGY.md", {"markdown", "docs"}),
            ("docs/CUSTOM_EXTRACTION.md", {"markdown", "rust"}),
            ("docs/site/src/content/docs/resources/troubleshooting.md", {"markdown", "docs", "rust"}),
            ("docs/releases/generator.py", ALL),
        ):
            with self.subTest(path=path):
                self.assertEqual(classify({path}, workflow_selection=True)[0], expected)

    def test_standalone_tests_keep_special_targets_and_shared_inputs(self):
        for path, expected in (
            ("tests/transport_crawler.rs", {"rust"}),
            ("tests/rule_validation.rs", {"rust", "rules"}),
            ("tests/browser_live.rs", {"rust", "browser"}),
            ("tests/crawl_benchmark.rs", {"rust", "browser"}),
            ("tests/tools.mjs", {"rust", "browser"}),
            ("tests/fixtures/model11_site.py", {"rust", "browser"}),
            ("scripts/verify_log_reports.py", {"rust", "browser"}),
            ("scripts/verify_crawl_profiles.py", {"rust", "browser"}),
            ("tests/fixtures/sites.py", RUNTIME),
        ):
            with self.subTest(path=path):
                self.assertEqual(classify({path}, workflow_selection=True)[0], expected)
                self.assertEqual(classify({path, "src/server.rs"}, workflow_selection=True)[0], RUNTIME)

    def test_generated_rule_document_inputs_select_docs_in_workflows(self):
        for path in ("assets/audit/areas.tsv", "assets/audit/checks.tsv", "assets/audit/options.json"):
            with self.subTest(path=path):
                self.assertEqual(classify({path})[0], RUNTIME)
                self.assertEqual(classify({path}, workflow_selection=True)[0], RUNTIME | {"docs"})
        contract = "tests/fixtures/rule_validation/core.json"
        fixture = "tests/fixtures/rule_validation/sites/browser.json"
        self.assertEqual(classify({contract})[0], {"rust", "rules"})
        self.assertEqual(classify({contract}, workflow_selection=True)[0], {"rust", "rules", "docs"})
        self.assertEqual(classify({fixture}, workflow_selection=True)[0], {"rust", "rules"})

    def test_api_verifier_document_and_safe_metadata(self):
        article = "docs/site/src/content/docs/api/runs-and-findings.md"
        self.assertEqual(classify({article}, workflow_selection=True)[0], {"markdown", "docs", "examples"})
        self.assertEqual(classify({"docs/site/src/lib/crawlcheck.md"}, workflow_selection=True)[0],
                         {"markdown", "docs"})
        self.assertEqual(classify({"docs/sentence-embeddings.md"}, workflow_selection=True)[0], {"markdown"})
        for path in ("docs/CI.md", ".github/FUNDING.yml"):
            with self.subTest(path=path):
                self.assertEqual(classify({path}), (ALL, "unmapped-path"))
                self.assertEqual(classify({path}, workflow_selection=True)[0], {"markdown"})
        self.assertEqual(classify({"docs/unknown/tool.py"}, workflow_selection=True),
                         (ALL, "unmapped-path"))

    def test_lean_follows_proof_and_memory_core_changes(self):
        ordinary = {"ui/workbench/run.js", "src/rules/group2/schema.rs", "src/reports/mod.rs",
                    "docs/SCORING_RULE_EVIDENCE.md", "README.md"}
        self.assertNotIn("lean", classify(ordinary, workflow_selection=True)[0])
        for path in ("proofs/AdaptiveMemory.lean", "proofs/verify.sh", "proofs/lean-toolchain",
                     "src/resource.rs", "src/resource/arithmetic.rs"):
            with self.subTest(path=path):
                selected, _ = classify(ordinary | {path}, workflow_selection=True)
                self.assertIn("lean", selected & DRAFT_JOBS)

    def test_roadmap_only_checks_markdown_without_masking_package_changes(self):
        roadmap = "docs/todo.md"
        self.assertEqual(classify({roadmap}, workflow_selection=True), ({"markdown"}, "changed-files"))
        self.assertEqual(classify({roadmap, "scripts/packaging/windows/Sonjoo.wxs"}, workflow_selection=True),
                         ({"markdown", "rust"}, "changed-files"))

    def test_workflow_helpers_and_unknown_paths_select_all(self):
        for path, reason in (
            ("scripts/ci_rust_tests.py", "workflow-change"),
            ("scripts/test_ci_workflow_selection.py", "workflow-change"),
            ("new-component/config.json", "unmapped-path"),
        ):
            with self.subTest(path=path):
                self.assertEqual(classify({path, "docs/CI.md"}, workflow_selection=True), (ALL, reason))
        with patch.object(Path, "read_text", return_value="{}"), patch(
            "ci_changes.changed_paths", side_effect=ValueError("ambiguous revision"),
        ):
            path = Path(__file__)
            self.assertEqual(select_jobs(path.parent, "pull_request", path, workflow_selection=True),
                             (ALL, "unavailable-diff"))

    def test_development_events_never_request_release_packages(self):
        for event in ("pull_request", "merge_group", "push"):
            for path, expected in (
                ("src/server.rs", RUNTIME),
                ("Cargo.toml", ALL if event == "push" else RUNTIME),
                ("Cargo.lock", RUNTIME),
                ("ui/fonts/font.woff", {"rust", "browser", "docs"}),
                ("assets/mcp/tools.json", {"rust", "examples", "mcp"}),
                ("scripts/packaging/windows/Sonjoo.wxs", {"rust"}),
                ("scripts/smoke_release.py", {"rust"}),
                (".github/workflows/checks.yml", ALL),
                ("unknown/file", ALL),
            ):
                with self.subTest(event=event, path=path), patch.object(Path, "read_text", return_value="{}"), patch(
                    "ci_changes.changed_paths", return_value={path},
                ):
                    selected, _ = select_jobs(Path.cwd(), event, Path("event"), workflow_selection=True)
                    self.assertEqual(selected, expected)
                    self.assertNotIn("package", selected)

    def test_only_release_workflow_calls_packaging(self):
        workflows = Path(__file__).resolve().parents[1] / ".github" / "workflows"
        callers = {path.name for path in workflows.glob("*.y*ml")
                   if "./.github/workflows/release-packages.yml" in path.read_text(encoding="utf-8")}
        self.assertEqual(callers, {"release.yml"})

    def test_release_tag_always_selects_all_development_checks(self):
        selected, reason = select_jobs(Path.cwd(), "release_tag", Path("unused"), workflow_selection=True)
        self.assertEqual(selected, {"markdown", "lean", "rust", "browser", "rules", "docs", "examples", "mcp"})
        self.assertEqual(reason, "release-tag")

    def test_draft_cli_only_reports_fast_checks_and_never_selects_nothing(self):
        argv = ["ci_changes.py", "--event", "pull_request", "--event-path", "event.json",
                "--workflow-selection", "--draft"]
        for full, expected in ((ALL, DRAFT_JOBS), ({"mcp"}, {"markdown"})):
            with self.subTest(full=full), patch.object(sys, "argv", argv), redirect_stdout(StringIO()) as stdout:
                with patch("ci_changes.select_jobs", return_value=(full, "changed-files")):
                    ci_changes.main()
                lines = dict(line.split("=", 1) for line in stdout.getvalue().splitlines())
                self.assertEqual(set(lines), ALL | {"reason"})
                self.assertEqual({name for name, value in lines.items() if value == "true"}, expected)


class RustTargetTests(unittest.TestCase):
    def metadata(self):
        return {
            "packages": [{
                "id": "local-sonjoo",
                "name": "sonjoo",
                "targets": [
                    {"name": name, "kind": ["test"], "test": True}
                    for name in ("future_test", "rule_validation", "browser_live")
                ] + [{"name": "sonjoo", "kind": ["lib"], "test": True}],
            }],
            "workspace_members": ["local-sonjoo"],
            "workspace_default_members": ["local-sonjoo"],
        }

    def test_only_rule_target_is_handed_off(self):
        self.assertEqual(deferred_targets(self.metadata()), [
            "--lib", "--bins", "--benches", "--examples", "--test", "browser_live", "--test", "future_test",
        ])

    def test_unexpected_packages_and_targets_fall_back_to_all_targets(self):
        cases = []
        metadata = self.metadata()
        metadata["workspace_members"].append("another-crate")
        cases.append(metadata)
        metadata = self.metadata()
        metadata["packages"][0]["targets"].pop(1)
        cases.append(metadata)
        metadata = self.metadata()
        metadata["packages"][0]["targets"].append({"name": "rule_validation", "kind": ["test"], "test": True})
        cases.append(metadata)
        metadata = self.metadata()
        metadata["packages"][0]["targets"][0]["test"] = False
        cases.append(metadata)
        for metadata in cases:
            with self.subTest(metadata=metadata):
                self.assertIsNone(deferred_targets(metadata))


if __name__ == "__main__":
    unittest.main()
