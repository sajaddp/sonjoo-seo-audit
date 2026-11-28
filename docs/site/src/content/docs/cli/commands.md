---
title: Sonjoo CLI command reference
description: Find Sonjoo audit, crawl, report, and configuration commands with their main arguments, defaults, and examples.
---

Run `sonjoo --help` to list commands and `sonjoo <command> --help` to check the flags supported by your installed version. [Install Sonjoo](../../start/install/) to get the CLI.

## Audit

`sonjoo audit [options] <url>` fetches the starting page and evaluates audit rules. Use a URL starting with `http://` or `https://`.

~~~sh
sonjoo audit https://example.com/ --categories core --no-save --format json
~~~

| Option | Behavior |
| --- | --- |
| `--crawl`, `--max-pages N` | Follow internal links. The flag accepts 1–1,000 pages. With the flag omitted, `crawler.max_pages` can set up to 10,000 pages and defaults to 10. |
| `--concurrency N`, `--timeout MS` | Set crawler concurrency (default 3, range 1–20) and request timeout (default 30,000 ms, range 1,000–120,000 ms). |
| `--max-duration SECONDS` | Set a crawl collection budget of 1–86,400 seconds. The default CLI configuration has no duration limit. |
| `--categories ID,ID` | Select categories by comma-separated ID. If omitted, select all categories, subject to the effective rule configuration. |
| `--render`, `--cwv` | Use Chromium for rendering and lab measurements. |
| `--mobile`, `--simulate-interaction` | Enable rendering. The mobile profile and interaction simulation apply to single-page audits. |
| `--question TEXT` | Look for an answer passage on the entry page with local text matching. |
| `--format FORMAT`, `--json`, `--output FILE` | Select and write an [export](../exports/). |
| `--no-save`, `--save` | Control whether a result is added to local history. The default configuration saves completed audits. |
| `--config FILE` | Load a specific [TOML configuration](../configuration/). |
| `--fail-under N`, `--min-coverage N` | Set [CI thresholds](../../guides/ci-gates/) between 0 and 100. The coverage flag requires `--crawl`. |
| `--verbose` | Show additional progress and diagnostics. |

`--refresh` requests fresh data instead of reusing cached data where supported. For an authorized staging crawl, `--staging` changes how the crawler handles robots rules and crawl delays. `--ignore-crawl-delay` skips crawl-delay directives. Keep the default site directives for ordinary crawls.

## Crawl and analyze

- `sonjoo crawl <url> [--max-pages N] [--output DIRECTORY]` fetches and stores snapshots for up to 10,000 pages. `--output` selects a directory, and the command prints a crawl ID.
- `sonjoo crawl --resume <crawl-id> [--max-pages N] [--output DIRECTORY]` continues fetching with the saved settings. The optional page limit can stay the same or increase.
- `sonjoo analyze <crawl-id>` or `sonjoo analyze --latest` evaluates saved snapshots from the working directory. Use `--json` for machine output, `--no-save` for a one-off analysis, or `--categories` and `--config` to select checks.

Follow [Resume a crawl](../../guides/audit-and-crawl/#resume-a-crawl) for a complete example with a custom output directory.

## Init and config

- `sonjoo init --yes` creates `sonjoo.toml` with defaults. Use `--name` for a project name or `--preset` to choose `default`, `blog`, `ecommerce`, or `ci`.
- `sonjoo config show --json` prints the effective configuration.
- `sonjoo config validate --config ./sonjoo.toml` checks a configuration file.
- `sonjoo config --list` lists effective settings. To set an override use `sonjoo config <key> <value> --local` or `--global`.

See [Configure Sonjoo](../configuration/) for precedence and a validated configuration example.

## Report and compare

- `sonjoo report --list --format json` returns saved audit summaries. Use `--project` or `--since` to filter the list.
- `sonjoo report <audit-id> --format json` returns a saved report envelope with the audit under `result`. The default display format is `table`.
- `sonjoo compare <domain> --json` compares the latest completed saved audit with its predecessor. Use `--against <audit-id>` to select a comparison audit or `--trend` to view score history.
- `sonjoo compare <domain> --fail-on-regression` exits 1 on a comparable score drop or rule regression. Inspect result comparability before attributing a change to the site.

See [report formats and JSON shapes](../exports/) and [how to read a comparison](../../guides/reports-and-coverage/#compare-saved-reports).

## Explain rules

~~~sh
sonjoo explain core-title-present
sonjoo explain core-title-present --json
sonjoo explain --list core
~~~

The rule detail includes its stable ID, category, weight, description and fix guidance. Use `--list` by itself to list the catalog, or add a category ID to narrow it.

## Serve, MCP, and diagnostics

| Command | Purpose |
| --- | --- |
| `sonjoo serve --no-open --port 7360` | Start the local dashboard and API on loopback. The default port is 7360. |
| `sonjoo mcp` | Run the [MCP server](../../ai/mcp/) as a subprocess started by a local agent client over standard input and output. |
| `sonjoo self doctor` | Check the engine, local history database, and Chromium availability. |
| `sonjoo db stats --verbose` | Inspect local data location, database size, and available history counts. |
| `sonjoo donate` | View optional project support instructions. |
