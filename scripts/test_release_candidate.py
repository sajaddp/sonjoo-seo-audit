import unittest
from unittest.mock import patch

from release_candidate import candidate


class ReleaseCandidateTests(unittest.TestCase):
    def setUp(self):
        self.run = dict(id=45, event="push", head_branch="main", head_sha="abc", head_repository={"full_name": "a/b"},
                        path=".github/workflows/checks.yml", status="completed", conclusion="success")
        self.bundle = dict(id=123, name="sonjoo-release-candidate", expired=False)

    def test_wait_for_exact_main_commit(self):
        with patch("release_candidate.api", side_effect=[
            {"workflow_runs": [dict(self.run, status="queued")]}, self.run, {"artifacts": [self.bundle]},
        ]) as api, patch("release_candidate.time.sleep") as sleep:
            self.assertEqual(candidate("a/b", "abc"), (45, 123))
            sleep.assert_called_once()
            self.assertIn("/runs/45/artifacts?", api.call_args.args[0])

    def test_ineligible_runs(self):
        for change in (dict(event="pull_request"), dict(head_branch="dev"), dict(head_sha="def"),
                       dict(head_repository={"full_name": "fork/b"}), dict(conclusion="failure"),
                       dict(path=".github/workflows/release.yml"), None):
            runs = [] if change is None else [dict(self.run, **change)]
            with self.subTest(change=change), patch("release_candidate.api", return_value={"workflow_runs": runs}):
                self.assertIsNone(candidate("a/b", "abc"))

    def test_missing_partial_expired_or_ambiguous_bundle(self):
        for items in ([], [dict(self.bundle, expired=True)], [dict(self.bundle, name="sonjoo-release-bundle")],
                      [self.bundle, self.bundle]):
            with self.subTest(items=items), patch("release_candidate.api", side_effect=[
                {"workflow_runs": [self.run]}, {"artifacts": items},
            ]):
                self.assertIsNone(candidate("a/b", "abc"))


if __name__ == "__main__":
    unittest.main()
