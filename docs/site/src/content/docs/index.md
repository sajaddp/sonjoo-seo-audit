---
title: Sonjoo documentation
description: Run your first Sonjoo SEO audit, automate audits from the CLI or local HTTP API, and work with reports using MCP and agent skills.
tableOfContents: false
---

Run a technical SEO audit on your machine. Sonjoo shows which URLs are affected, the evidence behind each finding, and what to fix first.

[Run your first audit](start/first-audit/)
[Install Sonjoo](start/install/)

## What a finding looks like

> **Missing page title**
>
> `core-title-present` · Fail
>
> The local test page returned no `<title>` element. The finding includes the affected URL and the evidence used to check it.

[See the finding in a real audit](start/first-audit/#read-the-title-finding)

## Choose what to do

- **[Automate with the CLI](guides/ci-gates/)**
  Run audits in CI and keep reports when a gate fails.
- **[Use the local HTTP API](api/quickstart/)**
  Start an audit from a script and read its findings.
- **[Build with AI](ai/)**
  Install the agent skill, connect over MCP, or review an existing report.

## Find the right reference

| If you need to… | Go to |
| --- | --- |
| Crawl a site and continue an interrupted run | [Audit and crawl](guides/audit-and-crawl/) |
| Understand scores, coverage and findings | [Reports and coverage](guides/reports-and-coverage/) |
| Look up a command or endpoint | [CLI commands](cli/commands/) · [Local HTTP API reference](api/reference/) |
| Find a fix for a command, export or connection problem | [Troubleshooting](resources/troubleshooting/) |

## What Sonjoo measures

Sonjoo checks crawlability, indexability, on-page content, links, accessibility, and observable AI search signals. Chromium rendering adds browser-based checks when enabled. [Rule coverage](guides/reports-and-coverage/) shows which checks ran, and the [glossary](resources/glossary/) explains the terms used in reports.
