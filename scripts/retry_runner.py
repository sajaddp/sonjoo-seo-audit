"""Retry a failed run only for confirmed GitHub-hosted runner acquisition failures."""

import json
import os
import subprocess

ACQUISITION_ERROR = "The job was not acquired by Runner of type hosted even after multiple attempts"
GATES = {
    "Require all release package checks": "Require successful package jobs",
    "Sonjoo CI": "Require every selected check to pass",
}


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], timeout=30))


def retryable(repo, run):
    if (run["conclusion"] != "failure" or run["run_attempt"] >= 3
            or run["head_repository"]["full_name"] != repo):
        return False
    if run["path"] == ".github/workflows/checks.yml":
        if run["event"] == "pull_request":
            if len(run["pull_requests"]) != 1:
                return False
            pr = api(f"repos/{repo}/pulls/{run['pull_requests'][0]['number']}")
            if pr["state"] != "open" or pr["draft"] or pr["head"]["sha"] != run["head_sha"]:
                return False
        elif run["event"] != "push" or run["head_branch"] != "main":
            return False
    elif run["path"] != ".github/workflows/release.yml" or run["event"] != "push" or not run["head_branch"].startswith("v"):
        return False

    root = f"repos/{repo}/actions/runs/{run['id']}"
    data = api(f"{root}/jobs?per_page=100")
    if len(data["jobs"]) != data["total_count"]:
        return False
    missing_runner = False
    for job in data["jobs"]:
        if job["conclusion"] in ("success", "skipped"):
            continue
        if job["conclusion"] == "failure":
            gate = GATES.get(job["name"].split(" / ")[-1])
            if gate and [s["name"] for s in job["steps"] if s["conclusion"] == "failure"] == [gate]:
                continue
        if job["conclusion"] != "cancelled" or job["runner_name"] or job["steps"]:
            return False
        annotations = api(f"repos/{repo}/check-runs/{job['id']}/annotations")
        if not any(item["message"] == ACQUISITION_ERROR for item in annotations):
            return False
        missing_runner = True
    if not missing_runner:
        return False
    current = api(root)
    return current["run_attempt"] == run["run_attempt"] and current["conclusion"] == "failure"


def retry_failed_jobs(repository, run):
    if retryable(repository, run):
        print(f"Retrying failed jobs in run {run['id']} after hosted runner acquisition failure")
        subprocess.run(["gh", "api", "-X", "POST", f"repos/{repository}/actions/runs/{run['id']}/rerun-failed-jobs"],
                       check=True, timeout=30)
    else:
        print("No eligible runner acquisition failure.")


if __name__ == "__main__":
    with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as event:
        retry_failed_jobs(os.environ["GITHUB_REPOSITORY"], json.load(event)["workflow_run"])
