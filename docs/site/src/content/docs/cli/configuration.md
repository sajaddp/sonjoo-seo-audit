---
title: Configure Sonjoo CLI audits
description: Create and validate sonjoo.toml, resolve configuration precedence, and control crawl scope, rule gates, and report output.
---

Use `sonjoo.toml` for settings you want to share and review with the project. Run `sonjoo config show` from the same working directory as your audit to see the effective configuration.

## How does Sonjoo choose a configuration?

For CLI commands that load configuration, later sources override earlier ones.

1. Built-in defaults.
2. User settings at `$SONJOO_HOME/settings.json`, or `~/.sonjoo/settings.json` by default.
3. The nearest `sonjoo.toml` found from the working directory upward, or the file explicitly supplied with `--config`.
4. Working-directory overrides at `.sonjoo/settings.json`.
5. Supported command-line flags for the current invocation.

Use `SONJOO_HOME` to isolate user settings, saved audit history, cache, and dashboard runtime state. An explicitly named TOML file changes step 3. Working-directory overrides and supported flags still take precedence.

## Create and validate a project configuration

Run `sonjoo init --yes` in a new project or write a configuration in an empty directory. This example limits newly discovered crawl URLs to paths under `/docs/` and requires the title rule in CI. Start the crawl at `/docs/` to include only that section from the first page.

<!-- docs-test:configuration -->
~~~sh
cat > sonjoo.toml <<'TOML'
[project]
name = "Documentation checks"

[crawler]
max_pages = 25
concurrency = 2
timeout_ms = 10000
include = ["/docs/**"]
respect_robots = true

[rules.override]
core-title-present = { fail_ci = true }

[output]
format = "json"
path = "reports/audit.json"
save = false

[ci]
fail_under = 75
min_coverage = 90
TOML

sonjoo config validate --json --config ./sonjoo.toml
sonjoo config show --json --config ./sonjoo.toml
~~~

Change the include pattern to match the URL paths you want to inspect. `timeout_ms` is in milliseconds and `max_duration_s` is in seconds. The `ci` initialization preset disables robots compliance, so review the generated crawler settings before targeting a live site. The example above explicitly keeps robots compliance enabled.

## Set user or project overrides

Use `--local` for the working directory or `--global` for settings in the Sonjoo home directory.

~~~sh
sonjoo config crawler.concurrency 2 --local
sonjoo config show --json
~~~

To diagnose an unexpected setting, check your working directory, the selected TOML file, the local JSON overrides, and the command flags. See [CI gates](../../guides/ci-gates/) to choose thresholds and [exports](../exports/) for format and path precedence.
