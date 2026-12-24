---
title: Troubleshoot Sonjoo
description: Diagnose Sonjoo CLI installation, dashboard startup, API authentication, missing reports, partial audits, and Chromium rendering.
---

Start with the symptom and check the suggested diagnostic before changing the audit configuration.

| Symptom | Diagnostic and next action |
| --- | --- |
| `sonjoo: command not found` | Check whether `cargo install --locked --path .` succeeded. Add Cargo's bin directory to `PATH` and start a new terminal. See [Install Sonjoo](/sonjoo-seo-audit/start/install/). |
| The dashboard did not open | Read the terminal for the local address. If its port is already in use, start `sonjoo serve --no-open --port 7361` and open `http://127.0.0.1:7361/`. |
| The API returns `401` | Read the port and token from the current process's `serve.json`. Send `X-Sonjoo-Token` and ensure the request goes to the stated port. See [API authentication](/sonjoo-seo-audit/api/authentication/). |
| The API returns `409` on start | Check for an active run and wait for it to finish, or cancel it if it is yours. See [Runs and findings](/sonjoo-seo-audit/api/runs-and-findings/). |
| CLI returned `1` | Look for the report at `--output` or on stdout. Check its `gate` to see the threshold that failed. See [CLI exit codes](/sonjoo-seo-audit/cli/exit-codes/). |
| CLI returned `2` before producing a report | Read stderr or the JSON-stream error for configuration, argument, or operational details. Confirm that the path you expected is writable. |
| A rule is unmeasured | Open **Rule coverage** and read the reason. The rule may require browser rendering, a crawl, or data from a successful fetch. |
| Browser checks lack results | Run `sonjoo self doctor` to check local prerequisites. If needed, set `SONJOO_CHROMIUM` to your Chromium executable and rerun with browser rendering enabled. |

## Reproduce a problem safely

Check the [frequently asked questions](../faq/) for setup and coverage examples. If a problem persists, run `sonjoo --version`, capture the exact command and error, and reproduce with an isolated `SONJOO_HOME` or the [local fixture](/sonjoo-seo-audit/start/first-audit/).

Use a fresh output filename for each attempt. If the command stops before writing a report, an older file can make the attempt look successful. Remove tokens, private URLs and local paths before sharing a reproduction in [GitHub Issues](https://github.com/sajaddp/sonjoo-seo-audit/issues).

## Port already in use

Check whether Sonjoo is already running. To use a different free port, run `sonjoo serve --port 7361` and open the address printed in the terminal.

## Port permission denied

Choose an allowed high port such as `sonjoo serve --port 8736`. Check local security policy if binding to loopback is restricted.

## Connection file unwritable

Check free disk space and your account's write access to the Sonjoo home directory and its connection file (`serve.json` for the CLI). Use a private writable directory for `SONJOO_HOME`. Never share the connection file.

## Browser launch failed

Keep the terminal running and paste the printed loopback address into your browser. Use `sonjoo serve --no-open` to skip automatic launch next time.
