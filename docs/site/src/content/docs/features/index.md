---
title: Sonjoo audit features
description: Find the Sonjoo capabilities for crawling sites, auditing technical SEO, interpreting evidence and integrating local automation.
---

Sonjoo audits a web page, a bounded set of linked pages, or a submitted URL list. It reports what it observed, which checks it could measure, where issues occurred, and how to investigate them. Use the browser dashboard for interactive review, or call the same local engine from the CLI, HTTP API, MCP server, or Rust library.

## Find a capability

If you have server logs, start with a [log import](log-import/) and [compare crawler activity with your URL inventory](log-activity/). This shows which requests reached the server during the recorded period. A fresh crawl answers a different question. It shows which pages Sonjoo can reach today by following links from your starting URL.

| Task | Capability |
| --- | --- |
| Choose URLs, limit a crawl, resume collection or analyze a saved snapshot | [Website crawling and crawl management](./crawling/) |
| Investigate crawling directives, sitemaps, canonicals, status codes and redirects | [Technical SEO and indexability](./technical-seo/) |
| Review titles, content, internal links, images and structured data | [On-page content, links and structured data](./content-links-schema/) |
| Review accessibility, render JavaScript or collect lab performance observations | [Accessibility, performance and rendering](./accessibility-performance-rendering/) |
| Inspect trust signals and answer passages, or locate and extract values | [AI search signals and custom extraction](./ai-search-extraction/) |
| Read scores, prioritize findings, and export audit evidence | [Dashboard, scoring and reports](./dashboard-reports/) |
| Track changes through audit history, compare crawls or schedule another run | [History, comparison and scheduling](./history-scheduling/) |
| Run commands, configure audits and interpret output | [CLI commands](../cli/commands/) and [configuration](../cli/configuration/) |
| Start and stop a local run or read its evidence from another process | [Local HTTP API](./http-api/) |
| Give an agent access to audits or instructions for reviewing a report | [MCP and agent skills](./mcp-agent-skills/) |
| Enforce launch checks in CI or embed Sonjoo in Rust | [Automation and Rust integration](./automation-extensibility/) |
| Understand where Sonjoo sends and stores data | [Privacy and local data](./privacy-installation/) |
| Look up the scope and evidence of a particular rule | [Audit rule catalog](./rules/) |

## Check what applies to your run

The feature pages describe implemented behavior in the documented checkout. Check `sonjoo --version` and your command help when using another release. A capability can be implemented and still need an explicit option, an installed Chromium browser, observable HTTP evidence, multiple pages, or a saved report. Use [rule and page coverage](../guides/reports-and-coverage/#what-does-coverage-mean) to see what was measured.

Simulated interaction and heuristic checks identify their measurement limits. Use the [rule catalog](rules/) to see each check's evidence and prerequisites.

## Cite the evidence

When you [work with an AI assistant](../ai/), decide whether it needs to collect new evidence or read an existing export. A report already contains the scope and results of the original run. Running another crawl can return different pages if links or limits have changed.

For the product behavior, link to the most specific feature heading or [stable rule ID](./rules/#use-a-rule-id). For the result of an actual run, cite the URL, rule ID, observed evidence, and applicable page or rule coverage. Use the page’s **View as Markdown** action or the [documentation map](../docs_map.md) to find the same material in a readable text format. See [reviewing reports with an assistant](../ai/review-reports/) for a workflow.
