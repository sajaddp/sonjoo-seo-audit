---
title: Sonjoo CLI exit codes
description: Interpret Sonjoo exit codes 0, 1, 2, and 130 and distinguish a valid report that failed a CI gate from an execution error.
---

Check the exit code and the report together. An audit can finish, write a valid report, and exit 1 because a gate failed.

| Exit code | Meaning |
| --- | --- |
| `0` | Command succeeded. For an audit, the configured gates passed. Findings can still appear in the report. |
| `1` | Audit or analysis produced a report and failed a gate. A comparable regression can also return 1 with `compare --fail-on-regression`. For `serve`, 1 means a server failure. |
| `2` | Command usage, configuration, or execution error. Audit examples in JSON mode can return an error object. Parser errors print diagnostics to standard error. |
| `130` | An audit, analysis, or crawl was interrupted. Use the saved crawl ID to resume a journaled crawl. |

## What does exit code 1 mean?

For `sonjoo audit`, exit 1 means a configured score, coverage, required-rule, or custom-search gate failed. Read the report before deciding what to fix. Check `gate.reason`, `gate.failedCiRules`, `gate.unevaluated`, and the optional `gate.coverage` object.

When running in a shell pipeline, capture the status of Sonjoo itself. To keep an export on failure, pass `--format json --output audit.json` and persist that file in your CI job. [Reproduce both gate outcomes](../../guides/ci-gates/#require-a-specific-rule)

## What does exit code 2 mean?

Look for the message and hint in the diagnostic. With `--format json`, runtime failures can produce a JSON error object on stdout even if you requested a report file. Start with a fresh output path so a file left by an earlier run cannot be mistaken for a new report.

This example rejects an unsupported URL scheme before making a request.

<!-- docs-test:invalid-audit -->
~~~sh
sonjoo audit 'file:///example' --no-save --format json --output unexpected.json
~~~

Expect exit 2 and a JSON object with `error: true`. The command creates no report at `unexpected.json`. If a valid HTTP(S) target fails instead, check reachability, then use `sonjoo self doctor` to check the local setup.
