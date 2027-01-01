---
title: Sonjoo CLI command reference
description: Find Sonjoo CLI commands for audits, crawls, reports, and configuration with their main arguments, defaults, and examples.
---

Run `sonjoo --help` to list commands and `sonjoo <command> --help` to check the flags supported by your installed version. [Install Sonjoo](../../start/install/) to get the CLI.

## Audit

`sonjoo audit [options] <url>` fetches the starting page and evaluates audit rules on that page. The terminal shows audit health, coverage and up to five priority repairs. Run `sonjoo report <audit-id>` for saved details or repeat your command with `--verbose` if you used `--no-save`. Use an absolute `http://` or `https://` URL without embedded credentials.

~~~sh
sonjoo audit https://example.com/ --categories core --no-save --format json
sonjoo audit https://example.com/ --crawl --max-pages 500
~~~

| Option | Behavior |
| --- | --- |
| `--crawl`, `--max-pages N` | Follow internal links. The default of 50 pages is configurable, not a license limit. A positive `--max-pages` overrides `crawler.max_pages`. If the page limit stops the crawl, raise the budget and run again. |
| `--max-depth N` | Limit link following during a linked crawl. Accepts 0–10,000. The entry starts at depth 0. Omit the flag to use `crawler.max_depth`. |
| `--sitemap` | Read the audit URL as an XML sitemap or sitemap index. Use `--max-pages` to cap listed pages. |
| `--discover-sitemaps`, `--no-discover-sitemaps` | Enable or disable discovery of additional XML sitemap URLs in the crawl origin. Enabled by default for `--crawl`. |
| `--concurrency N`, `--timeout MS` | Set crawler concurrency (default 3, range 1–20) and request timeout (default 30,000 ms, flag range 1,000–120,000 ms). Without `--timeout`, the TOML setting `crawler.timeout_ms` can be as high as 300,000 ms. |
| `--max-duration SECONDS` | Set a crawl collection budget of 1–86,400 seconds. The default CLI configuration has no duration limit. |
| `--categories ID,ID` | Select categories by comma-separated ID. If omitted, select all categories, subject to the effective rule configuration. |
| `--render`, `--cwv`, `--no-render` | Chromium rendering and lab measurements are requested by default. Linked crawls also discover additional anchors after JavaScript runs. Use `--no-render` for HTTP-only collection. |
| `--mobile`, `--simulate-interaction` | Enable rendering. Interaction simulation requires a single page. |
| `--mobile-budget N` or `--mobile-budget all` | With `--mobile`, limit attempts per crawl (default 25) or render all eligible pages. Failed attempts count. |
| `--question TEXT` | Look for an answer passage on the entry page with local text matching. The CLI trims leading and trailing whitespace and requires 1–500 characters. |
| `--format FORMAT`, `--json`, `--output FILE` | Select and write an [export](../exports/). |
| `--summary` | Print a compact JSON summary and write the full report to a new `--output` file. Supports JSON or gzip JSON and cannot be combined with `--verbose`. |
| `--no-save`, `--save` | Override the effective `[output].save` setting. The default saves completed audits, including reports that fail a gate. `--no-save` takes precedence if you pass both flags. |
| `--config FILE` | Load a specific [TOML configuration](../configuration/). |
| `--fail-under N`, `--min-coverage N` | Set [CI thresholds](../../guides/ci-gates/) between 0 and 100. The score minimum is off by default. Use `--fail-under 0` to override a configured minimum. The coverage flag requires `--crawl` or `--sitemap`. |
| `--verbose` | Show progress and full console details, including finding groups. |

`--refresh` bypasses the outgoing link cache where supported. Use `--staging` on an authorized staging site to skip robots restrictions and crawl delays in link discovery and treat deliberately restricted pages as outside public eligibility. Sonjoo still checks and reports the observed directives. `--ignore-crawl-delay` skips the delay directive while retaining the configured access and pacing settings.

## Crawl and analyze

- `sonjoo crawl <url> [--max-pages N] [--max-depth N] [--output DIRECTORY]` fetches and stores snapshots up to the requested page budget. If you omit `--max-pages`, Sonjoo uses `crawler.max_pages` (default 50). Use `--mobile` with an optional `--mobile-budget` for mobile parity. Use `--no-discover-sitemaps` or `--no-render` to opt out of those defaults. `--output` selects a directory, and the command prints a crawl ID.
- `sonjoo crawl --resume <crawl-id> [--max-pages N] [--output DIRECTORY]` continues fetching with the saved settings. The optional page limit can stay the same or increase.
- `sonjoo analyze <crawl-id>` or `sonjoo analyze --latest` evaluates saved snapshots from the working directory. Use `--json` for machine output, `--save` or `--no-save` to override history, `--categories` and `--config` to select checks, and `--fail-under` to set the score gate. Use `--staging` to treat pages blocked by recorded robots or `noindex` directives as outside public search eligibility. See [snapshot limitations](../../guides/audit-and-crawl/#rerun-rules-on-the-latest-snapshot).

Follow [Resume a crawl](../../guides/audit-and-crawl/#resume-a-crawl) for a complete example with a custom output directory.

## Local access logs

Use `sonjoo logs import <project> <files>...` for a new or interrupted import. Read aggregate JSON with `sonjoo logs status <project>`. Inspect [frequency, HTTP outcomes and performance](../../features/log-activity/#frequency-and-coverage) with `sonjoo logs crawlers <project>`. Add `--verify` to allow provider IP list downloads. Use `sonjoo logs dataset`, `sonjoo logs coverage` and `sonjoo logs remove-dataset` to [compare URL evidence](../../features/log-activity/#url-datasets-and-coverage). Delete a project with `sonjoo logs delete <project> --confirm`. See [field mappings, budgets and recovery](../../features/log-import/).

## Init and config

- `sonjoo init --yes` creates `sonjoo.toml` with defaults. Use `--name` for a project name or `--preset` to choose `default`, `blog`, `ecommerce`, or `ci`.
- `sonjoo config show --json` prints the effective configuration.
- `sonjoo config validate --config ./sonjoo.toml` checks a configuration file.
- `sonjoo config --list` lists effective settings. `sonjoo config path` shows candidate files. Use `sonjoo config <key>` to read one dotted setting, or add a value and use `--local` (the default) or `--global` to set an override.

See [Configure Sonjoo](../configuration/) for precedence and a validated configuration example.

## Report and compare

Use `sonjoo sitemap <audit-id> --output <new.zip> [--images] [--exclude PATTERN]` to [generate local sitemaps](../../features/crawling/#generate-local-sitemaps) from a saved crawl. Repeat `--exclude` for additional path patterns.

- `sonjoo report --list --format json` returns up to 100 saved audit summaries, newest first. Use `--project` or `--since` (a date such as `2026-01-01` or an RFC 3339 timestamp) to filter the list.
- `sonjoo report <audit-id> --format json` returns a saved report envelope with the audit under `result`. The default `table` format displays a table for the list and a console report for a single audit.
- `sonjoo compare <domain> --json` compares the latest completed saved audit with its predecessor. Use `--against <audit-id>` to name the baseline or `--trend` to inspect the last 20 saved audits and their check counts.
- `sonjoo compare <domain> --fail-on-regression` exits 1 on a comparable score drop or rule regression. Inspect result comparability before attributing a change to the site.

See [report formats and JSON shapes](../exports/) and [how to read a comparison](../../guides/reports-and-coverage/#compare-saved-reports).

## Explain rules

~~~sh
sonjoo explain core-title-present
sonjoo explain core-title-present --json
sonjoo explain --list core
~~~

The rule detail includes its stable ID, category, weight, description and fix guidance. Use `--list` by itself to list the catalog, or add a category ID to narrow it.

## Agent skill

```sh
sonjoo skill install --agent codex --scope project
sonjoo skill update --agent codex --scope project
```

Select `codex`, `claude-code` or `antigravity` and either `project` or `user`. Both commands work offline and print the destination. Run [install before update](../../ai/agent-skills/#install-offline-with-sonjoo). A current copy needs no changes.

## Serve, MCP, and diagnostics

| Command | Purpose |
| --- | --- |
| `sonjoo serve --no-open --port 7360` | Start the local dashboard and API on loopback. The default port is 7360. Use `--port 0` to select a free port. |
| `sonjoo serve --audit URL` | Start the server with an audit. Use `--crawl` for a website crawl, `--no-discover-sitemaps` to skip sitemap-driven discovery in a crawl, or `--no-render` for HTTP-only collection. The initial audit also accepts `--max-pages`, `--categories`, `--cwv`, `--mobile`, `--mobile-budget` and `--simulate-interaction`. |
| `sonjoo desktop`, `sonjoo desktop status`, `sonjoo desktop stop` | Open the dashboard in the default browser, show the desktop server's URL, or stop the server started by the desktop launcher. |
| `sonjoo mcp` | Run the [MCP server](../../ai/mcp/) as a subprocess started by a local agent client over standard input and output. |
| `sonjoo self doctor` | Check the engine, history, dashboard, Chromium, rules and installed agent skills offline. Add `--verbose` for existing history counts. |
| `sonjoo self update --check` | Check GitHub for the latest stable version. Add `--json` for a single machine-readable result. |
| `sonjoo self update` | Install the latest stable CLI in a supported portable directory or show how to update your installation. |
| `sonjoo db stats --verbose` | Inspect local data location, database size, and available history counts. |
| `sonjoo donate` | List [donation networks](../../contribute/support/), assets, recipient wallets and fee currencies offline. |

Run `sonjoo self doctor` from your project. It reports each discovered skill's path and scope, and its revision and supported CLI versions when available. [Compatibility results](../../ai/agent-skills/#check-compatibility) include compatible, incompatible, missing and unknown. This read-only check never installs or updates a skill. Skill warnings alone leave the exit code at 0. A history database error can return a nonzero code.

## Check for CLI updates

Run `sonjoo self doctor` to see the installed version, the last known stable version and the time of the last successful check. It reads the local cache without contacting GitHub. Missing or expired data never confirms that you are current and does not fail local diagnostics.

Run `sonjoo self update --check` to refresh the cache explicitly. It can report a current, older, newer or withdrawn build. Follow the suggested steps for your installation. The command never replaces files in your installation. [Check exit codes](../exit-codes/).

In an interactive terminal, `audit`, `crawl` and `analyze` can check for updates in the background. Sonjoo limits automatic requests and notices to once each per 24 hours across terminals sharing the same Sonjoo home. A check that is still running never delays the command. A notice appears on standard error only when there is an update or a withdrawal. CI, piped commands, file exports, structured output, the dashboard and MCP skip these checks.

To disable automatic checks, run `sonjoo config updates.enabled false --global`. Use `true` to re-enable them. Project files cannot enable notifications. Setting any of `SONJOO_NO_UPDATE_CHECK`, `NO_UPDATE_NOTIFIER` or `DO_NOT_TRACK` also disables automatic checks and notices. You can still request a manual check.

Sonjoo requests `GET https://api.github.com/repos/sajaddp/sonjoo-seo-audit/releases/latest`. GitHub sees your IP address and a fixed user agent. The request contains no audit URLs, report data, project identifiers or installed version. Sonjoo checks the HTTPS response, repository, stable tag, publication time and presence of the uploaded checksum file. This version check is advisory. It does not authenticate a downloaded archive.

## Update a portable CLI

These steps apply to portable Mac and Linux packages from 1.9.1 onward. On Windows or when upgrading from 1.9.0 or earlier, stop the dashboard and [download the portable package](../../#download-sonjoo) manually.

Keep the Linux AppImage or Apple silicon app in a private directory you own. Install a current [GitHub CLI](https://cli.github.com/) with attestation support and run `gh auth login`. Stop the dashboard, then run the AppImage or the Mac app’s `Contents/Helpers/sonjoo` with `self update`. Do not use sudo.

Sonjoo verifies GitHub’s attestation for the release checksums, checks the platform download and runs the new CLI with `--version` before replacing the package. Failed checks leave the original in place. Restart running sessions after updating. Skills are never overwritten.

Sonjoo never downgrades a newer build, even if withdrawn. On Windows extract the new ZIP into a fresh folder. For copied helpers, source builds and other installations, follow the [installation guide](../../start/install/).

Add `--json` to either command for a single result with the version, action, status and next step. [Exit codes](../exit-codes/) distinguish an available manual update from a failed check or installation.
