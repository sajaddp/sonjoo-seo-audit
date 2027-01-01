---
title: Export Sonjoo audit reports
description: Choose HTML, Markdown, JSON, or AI-readable exports and find the evidence for a rule in live and saved Sonjoo JSON reports.
---

Use `--format` for the output format and `--output` for a report file. Without an output file, an explicit `--format json` writes the live audit JSON to standard output. Audit history is controlled separately by `--save`, `--no-save`, and your configuration.

## Report formats

| Format | Use |
| --- | --- |
| `console` | Inspect the report in a terminal or plain text file. |
| `json` | Process findings, page coverage, and the gate result in scripts. |
| `json.gz` | Export the same JSON as a standard gzip file. |
| `html` | Open or share a report offline. |
| `markdown` | Paste findings into an issue or project document. |
| `llm` | Give a human or AI assistant focused findings and evidence in a text format. |

CSV is available for Crawl Explorer data in the dashboard and local API. For a full CLI audit use one of the formats in the table above.

## Write an HTML report

~~~sh
sonjoo audit https://example.com/ --no-save --format html --output reports/audit.html
~~~

Specify the output file whenever you set an explicit format and want a file. `--output` overrides the configured path. `--format` or `--json` without `--output` writes to stdout instead of using the configured path. When both format flags appear, `--format` takes precedence over `--json`. With neither format flag, `[output]` in `sonjoo.toml` can supply both the format and the path. Its `text` alias selects `console` and is available only in configuration.

## Export gzip JSON

Set `audit_id` to an ID shown by `sonjoo report --list` before running the saved-report command.

~~~sh
sonjoo audit https://example.com/ --format json.gz --output audit.json.gz
sonjoo report "$audit_id" --format json.gz > saved.json.gz
~~~

Full JSON exports use compact spacing for live, retained and saved reports. The gzip version carries the same fields and values, including `reportSummary`. For an indented view, run `jq . audit.json`. An audit written with `--output` is published after the compressed file is complete. Saved and retained JSON downloads also accept `format=json.gz` in the local API and return `application/gzip`. Use `gzip -dc` to read the JSON with existing tools.

## Read live and saved JSON

- `sonjoo audit <url> --format json` returns the live report directly. Read `categoryResults`, `ruleCoverage`, `reportSummary`, and `gate` at the top level. Crawl reports also contain page `coverage`.
- `sonjoo analyze <crawl-id> --json` returns an analysis of stored pages and includes `scoringVersion` at the top level. Use the detailed saved report if you need the persisted audit metadata and run profile.
- `sonjoo report <audit-id> --format json` returns saved-audit metadata and an inner `result` object. Look for findings under `result.categoryResults`.
- `sonjoo report --list --format json` returns audit summaries. Use their `auditId` to load a detailed report.
- `sonjoo report <audit-id> --format summary-v3-json` returns the compact action-first summary with scoring version, score state, evidence bounds, and outcome counts. It emits the [same summary fields as MCP](../../ai/mcp/#start-the-audit-and-poll-its-state) at the top level. Use `sonjoo report --input audit.json --format summary-v3-json` for a file. For a new audit, `sonjoo audit <url> --summary --output audit.json` prints the same v3 summary and saves the full report.

When processing JSON, check for an error object before reading findings. Keep `ruleId`, `status`, `message`, and the URL from `details.pageUrl` when available. For aggregated crawl findings, inspect the [coverage and drill-down evidence](../../guides/reports-and-coverage/).

For numeric integrations, read [`scoreHeadline.value`](../../api/runs-and-findings/) when available. A null value means there is no headline score. Check `run.scoringVersion` and `scoreReliability` before comparing live or saved scores. The `analyze` JSON output places the scoring identity and `scoringRulesSelected` at the top level. `scoringRulesSelected` indicates whether the selected scope contained a scoring construct. Use each row’s `scoringRole` and evidence to interpret diagnostic and advisory findings. Earlier scores and evidence remain tied to the model that produced them. [Scoring methodology](../../guides/scoring-methodology/)

To see both shapes locally, start the [fixture](../../start/first-audit/#read-the-title-finding). Run these commands from an empty directory. They save one audit in an isolated history, read it back, and produce a separate HTML report.

<!-- docs-test:report-exports -->
~~~sh
target="${SONJOO_DOCS_TARGET:-http://127.0.0.1:18765}"
(
  export SONJOO_HOME="$PWD/.sonjoo-docs-history"
  sonjoo audit "$target/healthy" --categories core --save --fail-under 0 \
    --format json --output live.json
  audit_id=$(sonjoo report --list --format json |
    python3 -c 'import json, sys; print(json.load(sys.stdin)[0]["auditId"])')
  sonjoo report "$audit_id" --format json > saved.json
  sonjoo audit "$target/healthy" --categories core --no-save --fail-under 0 \
    --format html --output audit.html
)
~~~

When you finish, remove `.sonjoo-docs-history` if you no longer need the example audit.

## Export an AI-readable report

~~~sh
sonjoo audit https://example.com/ --no-save --format llm --output audit.txt
~~~

Before sharing, review the export for sensitive URLs and page details. Ask the assistant to cite the rule ID and affected URL for each recommendation, and to identify partial or unmeasured coverage. See [how to reproduce the title finding](../../start/first-audit/#read-the-title-finding) for an example of evidence you can cite.
