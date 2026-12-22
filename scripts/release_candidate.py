"""Find a fully validated main build for the exact tagged commit."""

import json
import os
import subprocess
import time


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], timeout=30))


def candidate(repo, sha):
    root = f"repos/{repo}/actions"
    runs = api(f"{root}/workflows/checks.yml/runs?event=push&branch=main&head_sha={sha}&per_page=1")
    if not runs["workflow_runs"]:
        return None
    run = runs["workflow_runs"][0]
    run_id = run["id"]
    for _ in range(120):
        if (run["id"] != run_id or run["head_sha"] != sha or run["event"] != "push"
                or run["head_branch"] != "main" or run["head_repository"]["full_name"] != repo
                or run["path"] != ".github/workflows/checks.yml"):
            return None
        if run["status"] == "completed":
            if run["conclusion"] != "success":
                return None
            # Only the comprehensive main workflow produces this artifact.
            items = api(f"{root}/runs/{run_id}/artifacts?name=sonjoo-release-candidate")["artifacts"]
            if len(items) == 1 and items[0]["name"] == "sonjoo-release-candidate" and not items[0]["expired"]:
                return run_id, items[0]["id"]
            return None
        print(f"Waiting for main validation run {run_id}", flush=True)
        time.sleep(30)
        run = api(f"{root}/runs/{run_id}")
    raise SystemExit("Main validation is still running. Retry after it completes.")


if __name__ == "__main__":
    result = candidate(os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SHA"])
    if result:
        run_id, bundle_id = result
        print(f"Reusing validated artifact {bundle_id} from main run {run_id}")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"run-id={run_id}", f"bundle-id={bundle_id}", sep="\n", file=output)
    else:
        print("No eligible main build. Running comprehensive validation on the tag.")
