import unittest
from unittest.mock import patch

from retry_runner import ACQUISITION_ERROR, retry_failed_jobs, retryable


class RunnerRetryTests(unittest.TestCase):
    def setUp(self):
        self.run = dict(id=45, run_attempt=1, event="push", head_branch="v1.7.0", head_sha="abc",
                        head_repository={"full_name": "a/b"}, path=".github/workflows/release.yml", conclusion="failure")
        self.job = dict(id=123, name="Build (aarch64-apple-darwin)", conclusion="cancelled", runner_name="", steps=[])
        self.gate = dict(name="Validate the tagged release / Sonjoo CI", conclusion="failure",
                         steps=[dict(name="Require every selected check to pass", conclusion="failure")])

    def check(self, *jobs, message=ACQUISITION_ERROR, attempt=1):
        with patch("retry_runner.api", side_effect=[
            dict(total_count=len(jobs), jobs=jobs), [{"message": message}], dict(self.run, run_attempt=attempt),
        ]):
            return retryable("a/b", self.run)

    def test_only_confirmed_acquisition_failures(self):
        self.assertTrue(self.check(self.job, self.gate))
        self.assertFalse(self.check(self.job, self.gate, message="Cancelled by user"))
        self.assertFalse(self.check(self.job, self.gate, attempt=2))
        self.assertFalse(self.check(self.job, dict(self.gate, name="Rust checks")))
        self.assertFalse(self.check(dict(self.job, runner_name="runner")))
        self.assertFalse(self.check(self.gate))

    def test_retry_uses_the_failed_jobs_endpoint_only_for_eligible_runs(self):
        with patch("retry_runner.subprocess.run") as request, patch("retry_runner.retryable", side_effect=[False, True]):
            retry_failed_jobs("a/b", self.run)
            request.assert_not_called()
            retry_failed_jobs("a/b", self.run)
            request.assert_called_once_with(
                ["gh", "api", "-X", "POST", "repos/a/b/actions/runs/45/rerun-failed-jobs"],
                check=True, timeout=30,
            )

    def test_exclude_other_workflows_forks_and_exhausted_attempts(self):
        for change in (dict(run_attempt=3), dict(head_repository={"full_name": "fork/b"}),
                       dict(path="other"), dict(event="workflow_dispatch"), dict(conclusion="cancelled")):
            with self.subTest(change=change):
                self.assertFalse(retryable("a/b", dict(self.run, **change)))

    def test_no_retry_for_superseded_pull_request(self):
        run = dict(self.run, path=".github/workflows/checks.yml", event="pull_request", pull_requests=[dict(number=9)])
        with patch("retry_runner.api", return_value=dict(state="open", draft=False, head=dict(sha="new"))):
            self.assertFalse(retryable("a/b", run))


if __name__ == "__main__":
    unittest.main()
