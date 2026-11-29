---
title: Sonjoo documentation
description: Sonjoo is a free, open-source technical SEO audit tool and website crawler. Start a local audit or automate it with the CLI, API, and MCP.
head:
  - tag: meta
    attrs:
      property: og:image
      content: https://sajaddehshiri.ir/sonjoo-seo-audit/sonjoo-social-preview.jpg
  - tag: meta
    attrs:
      property: og:image:alt
      content: Sonjoo SEO audit with an illustration of a magnifier inspecting a website.
  - tag: meta
    attrs:
      name: twitter:card
      content: summary_large_image
tableOfContents: false
---

Run a technical SEO audit or a bounded crawl on your machine. See which URLs are affected, the evidence, and what to fix first.

[Run your first audit](start/first-audit/)
[Install Sonjoo](start/install/)

Sonjoo is free under the [MIT License](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/LICENSE) and requires no Sonjoo account or third-party API key.

## What a finding looks like

> **Missing page title**
>
> `core-title-present` · Fail
>
> The local test page returned no `<title>` element. The finding includes the affected URL and the evidence used to check it.

[Reproduce this finding](start/first-audit/#read-the-title-finding) · [Browse sample crawl reports](guides/reports-and-coverage/#inspect-a-sample-crawl-report)

## Choose what to do

- **[Audit with the dashboard](start/first-audit/#audit-a-page-in-the-dashboard)**
  Use the local browser interface to audit a page, follow internal links, or check a URL list.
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
| Check which capabilities and rule IDs Sonjoo implements | [Features](features/) · [Audit rule catalog](features/rules/) |
| Find a fix for a command, export or connection problem | [Troubleshooting](resources/troubleshooting/) |

## What Sonjoo measures

Sonjoo checks crawlability, indexability, on-page content, links, accessibility, and observable AI search signals. Chromium rendering adds browser-based checks when enabled. [Rule coverage](guides/reports-and-coverage/) shows which checks ran, and the [glossary](resources/glossary/) explains the terms used in reports.
