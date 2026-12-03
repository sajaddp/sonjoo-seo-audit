#!/usr/bin/env python3
"""Run all Rust test targets, with optional handoff to the complete rule job."""

import argparse
import json
import re
import subprocess


def deferred_targets(metadata):
    """Return equivalent Cargo target flags with only the rule target handed off."""
    try:
        package, = metadata["packages"]
        package_id = package["id"]
        if (
            package["name"] != "sonjoo"
            or metadata["workspace_members"] != [package_id]
            or metadata["workspace_default_members"] != [package_id]
        ):
            return None
        integration_tests = [target for target in package["targets"] if "test" in target["kind"]]
        if any(
            target["kind"] != ["test"] or target["test"] is not True
            or not re.fullmatch(r"[A-Za-z0-9_-]+", target["name"])
            for target in integration_tests
        ):
            return None
        names = {target["name"] for target in integration_tests}
        if len(names) != len(integration_tests) or "rule_validation" not in names:
            return None
    except (KeyError, TypeError, ValueError):
        return None

    selection = ["--lib", "--bins", "--benches", "--examples"]
    for name in sorted(names - {"rule_validation"}):
        selection.extend(["--test", name])
    return selection


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--defer-rule-validation", action="store_true",
                        help="leave the rule target to the selected complete rule validation job")
    args = parser.parse_args()
    targets = None
    if args.defer_rule_validation:
        try:
            metadata = subprocess.check_output(
                ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
                timeout=60,
            )
            targets = deferred_targets(json.loads(metadata))
        except (OSError, ValueError, subprocess.SubprocessError):
            pass
        if targets is None:
            print("Cargo target handoff could not be verified. Running all targets.", flush=True)
    return subprocess.call(["cargo", "test", "--locked", *(targets or ["--all-targets"])])


if __name__ == "__main__":
    raise SystemExit(main())
