---
title: Free & open-source SEO audit tool
description: Crawl websites and find indexing problems with Sonjoo, a free, open-source SEO audit tool for macOS, Windows, and Linux.
template: splash
tableOfContents: false
head:
  - tag: meta
    attrs:
      property: og:type
      content: website
  - tag: meta
    attrs:
      property: og:title
      content: Sonjoo | Free & open-source SEO audit tool
---

## Find the right reference

New to Sonjoo? [Install Sonjoo](start/install/) and [run your first audit](start/first-audit/). The audit and crawl guide covers single pages, URL lists, and site crawls.

| If you need to… | Go to |
| --- | --- |
| Crawl a site and continue an interrupted run | [Audit and crawl](guides/audit-and-crawl/) |
| Understand scores, coverage, and findings | [Reports and coverage](guides/reports-and-coverage/) |
| Find the behavior and evidence for a rule ID | [Audit rule catalog](features/rules/) |
| Check how a release was validated | [Evidence by release](guides/methodology/#evidence-by-release) |
| Fix an installation, export, or connection issue | [Troubleshooting](resources/troubleshooting/) |

## Choose what to do

- **[Audit with the dashboard](start/first-audit/#audit-a-page-in-the-dashboard)**

  Inspect findings and track audits from the local browser interface.
- **[Automate with the CLI](cli/commands/)**

  Audit from the terminal or [enforce a CI gate](guides/ci-gates/).
- **[Use the local HTTP API](api/quickstart/)**

  Start an audit from a script and read its findings.
- **[Build with AI](ai/)**

  Connect over [MCP](ai/mcp/) or install the [agent skill](ai/agent-skills/).
- **[Embed Sonjoo in Rust](rust/embedding/)**

  Call the audit engine from a Rust application.
