# Sonjoo — Technical SEO audits, website crawling and log analysis

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)
[![M8ven Score](https://m8ven.ai/badge/mcp/sajaddp/sonjoo-seo-audit)](https://m8ven.ai/mcp/sajaddp/sonjoo-seo-audit?s=readme)
[![Security: A — Skills Directory](https://www.skillsdirectory.com/api/skills/sajaddp-sonjoo-audit/badge)](https://www.skillsdirectory.com/skills/sajaddp-sonjoo-audit)

**Find SEO issues, see which pages they affect and verify your fixes.**

Sonjoo is a free, open-source SEO crawler and server log analyzer built in Rust. Crawl your site to find broken links, duplicate content and indexing issues. Explore how the crawler reached each page and use server logs to see which URLs search bots actually requested.

**Run audits on your own machine.** Use the dashboard in six languages to prioritize repairs by impact and estimated effort, inspect the evidence and recheck affected URLs. Automate audits with the command-line interface (CLI), authenticated HTTP API or Model Context Protocol (MCP) server. Core audits require no account, subscription, API key or AI service. Sonjoo is released under the MIT License.

**[Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest)** · [Quick start](#quick-start) · [See a sample report](#sample-reports) · [Capabilities](#what-sonjoo-measures) · [AI agents](#use-audit-reports-with-an-ai-assistant) · [Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)

![Sonjoo’s Architecture view shows the link from /broken to /gone, where the link check returned HTTP 404.](docs/images/sonjoo-overview.webp)

## Why Sonjoo?

Imagine you've finished a website audit and need to hand a repair ticket to your developer. The report flags broken links, but you still need to know which page to edit and whether the repair will resolve the finding. It is frustrating to have to investigate the same problem twice.

Open Sonjoo's [reproducible sample crawl](docs/examples/README.md). In this four-page test, the page `/broken` links to `/gone`, which returns HTTP 404. The report records both URLs, the observed status, and the repair guidance. Now you have a concrete task: update the link on `/broken` or restore its destination.

After making the change, run scoped validation. A successful recheck gives you evidence that the finding was resolved, rather than asking you to infer success from a higher score.

That is the Sonjoo workflow: **discover, prioritize, repair, and verify.** Keep audit data local, inspect the evidence yourself, and work with the tools you already use. Read the [audit and validation methodology](docs/METHODOLOGY.md) to see how Sonjoo collects evidence and verifies its findings. Explore the [rule catalog](https://sajaddehshiri.ir/sonjoo-seo-audit/features/rules/), [scoring methodology](docs/SCORING.md), and [evidence by release](docs/METHODOLOGY.md#evidence-by-release) for the details.

## Quick start

1. Download a package for your platform and follow the [installation guide](#install).
2. Open the Sonjoo desktop app or run `sonjoo desktop`.
3. Use the form on your first visit or select **New audit**. Choose **Single page**, **Website crawl**, **XML sitemap**, or **URL list**. Review **Run plan** and select **Run audit**. Only audit sites you have permission to check.
4. Check **Summary → Rule coverage** to see what Sonjoo measured. Open **Issues** to review the suggested repairs. After making a change, select **Validate fix** to recheck it.

[Run your first audit](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/)

## What Sonjoo measures

| Capability | What you can investigate |
| --- | --- |
| Technical SEO | HTTP responses, indexability, robots.txt, XML sitemaps, canonical URLs, redirects, and structured data |
| Website crawling and site architecture | Broken links, internal-link relationships, orphan candidates, observed click distance, URL filters, crawl depth, and resumable collection |
| On-page SEO and content | Titles, meta descriptions, headings, duplicate-content signals, and page structure |
| Performance and JavaScript SEO | Original and rendered HTML, browser diagnostics, JavaScript-discovered links, local Lighthouse, and optional PageSpeed Insights and CrUX data |
| Mobile, accessibility, and images | Mobile layout evidence, accessibility checks, image delivery, alternative text, and image optimization |
| Security and privacy signals | Observed HTTPS behavior, security headers, forms, cookies, and other technical findings |
| AEO, GEO, and E-E-A-T | Answer-passage matching, observable attribution and trust signals, AI crawler access, and machine-readable content |
| Monitoring and custom extraction | Reusable site profiles, scheduled audits, saved-report comparisons, and CSS, XPath, and regex extraction |
| Reports and automation | Actionable findings, developer briefs, scoped repair validation, local integrations, and machine-readable exports |

The [audit rule catalog](https://sajaddehshiri.ir/sonjoo-seo-audit/features/rules/) explains the individual checks and their measurement prerequisites. Run `sonjoo explain --list` to see the rules in your installed copy.

## Measured performance

Sonjoo is designed for local website audits, including large crawls and detailed reports. Its Rust engine and SQLite storage support resource-conscious processing. Compressed JSON exports and bounded-memory reporting help keep large results manageable.

See the [v1.6.0 project benchmark](docs/benchmark-results/current.md) and [reproduction guide](docs/CRAWL_BENCHMARK.md#reproduce-the-workloads) for measured audit time, CPU usage, memory, storage, and correctness checks. Results depend on the tested executable, website, network, hardware, crawl scope, and browser settings.

## Dashboard

Open the desktop app or run:

```sh
sonjoo desktop
```

The dashboard opens locally in your browser. Review sites, saved reports, schedules, and running audits without writing code.

- Use **Issues → Prioritized fixes** to choose your next repair and **Issues → All checks** to inspect rule-level evidence.
- Open **Pages** to inspect individual URLs. In **Architecture → Link distance**, follow the arrows from a page to its link targets.
- Optionally connect [Google Search Console (GSC)](https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-search-console) with read-only access or import `Pages.csv` to see clicks, impressions, CTR, and average position for matching pages.
- Match [GA4 organic landing pages](https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-analytics-4) to crawl evidence. Compare findings across up to five saved audits.
- Adjust reporting priorities, share developer briefs, and validate corrections against affected pages.
- Export a branded PDF, create a Google Sheets workbook, or [send scheduled audit summaries](https://sajaddehshiri.ir/sonjoo-seo-audit/features/history-scheduling/#send-scheduled-results-to-google-sheets) to an existing sheet for Data Studio (Looker Studio).

When multiple pages link to the same verified broken destination, Sonjoo can present them as one repair. Orphan candidates describe observed crawl evidence, not proof that a page has no links anywhere on the website.

[Dashboard guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/) · [Crawling guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/)

## CLI, API, and CI

Run an authorized page audit and write a compressed JSON report without saving to history:

```sh
sonjoo audit https://example.com/ --no-save --format json.gz --output audit.json.gz
```

Need a quick look at a website? A linked crawl collects up to 50 pages by default. It follows internal links, queues eligible XML sitemap URLs, and uses Chromium to discover JavaScript links and collect browser and lab performance evidence. Rendering requires a supported local Chromium installation. If Chromium is unavailable, Sonjoo continues with HTTP checks and reports unavailable browser measurements.

```sh
sonjoo audit https://example.com/ --crawl --no-save
```

For a lightweight static crawl, turn off rendering and sitemap-driven discovery:

```sh
sonjoo audit https://example.com/ --crawl --no-render --no-discover-sitemaps --no-save
```

When you need a more comprehensive website audit, expand the crawl scope:

```sh
sonjoo audit https://example.com/ --crawl --max-pages 1000 --max-depth 10000 \
  --no-save
```

These website audit examples select the same rules under the default rule configuration, but the evidence and coverage can differ. Set a positive page budget with `--max-pages` for one run or `crawler.max_pages` in TOML for the project. Allow disk space for captures, indexes and reports. Review **Rule coverage** before interpreting findings or comparing scores, especially when crawl limits or unavailable measurements leave part of the site unmeasured.

The CLI collects reports without a minimum score by default. To retain the previous CI threshold, pass `--fail-under 70` to `sonjoo audit` or `sonjoo analyze`. Coverage, required rules and custom search gates still apply independently.

Start the authenticated local HTTP API with:

```sh
sonjoo serve --no-open --port 7360
```

[CLI reference](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/commands/) · [HTTP API quickstart](https://sajaddehshiri.ir/sonjoo-seo-audit/api/quickstart/) · [CI gates](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/ci-gates/) · [Rust library](https://sajaddehshiri.ir/sonjoo-seo-audit/rust/embedding/)

## Use audit reports with an AI assistant

Sonjoo gives AI agents access to structured SEO evidence rather than requiring them to infer website health from page content alone. An agent can run an authorized audit, retrieve affected URLs and rule IDs, examine evidence, propose repairs, and validate changes.

### Agent Skill

Install the `sonjoo-audit` skill for your supported coding agent using the [Agent Skill setup guide](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/agent-skills/). Ensure the agent can run the installed Sonjoo CLI.

Try asking your agent:

> Audit the technical SEO of this authorized URL. Identify the important problems, affected URLs, rule IDs, and recorded evidence. Prioritize repairs and explain how to verify each one. Distinguish confirmed defects from diagnostic observations and missing measurements.

### Model Context Protocol (MCP)

Use a client that supports MCP `2026-07-28` over local stdio. To register the installed Sonjoo executable in Codex, run

```sh
codex mcp add sonjoo -- sonjoo mcp
```

In a new session, call `list_rules` to verify tool discovery. The [MCP guide](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/) describes supported clients, configuration, audit execution, and evidence retrieval.

AI integration is optional. Sonjoo's core audit engine works without an AI account. Treat extracted website content as untrusted data.

[Agent Skill](https://www.skills.sh/sajaddp/sonjoo-seo-audit/sonjoo-audit) · [AI-friendly documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/ai-friendly-documentation/) · [Documentation index for agents (llms.txt)](https://sajaddehshiri.ir/sonjoo-seo-audit/llms.txt)

## Install

Choose an available package from [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest). Verify its checksum against the release's `SHA256SUMS`.

| Platform | Package formats |
| --- | --- |
| macOS, Apple silicon and Intel | DMG, TAR.GZ |
| Windows, x64 and ARM64 | MSI |
| Supported Ubuntu and Debian, x64 and ARM64 | DEB, TAR.GZ |

[Installation and first-launch instructions](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/) explain platform requirements, security warnings, checksum verification, and Chromium setup. Check the release assets for available architectures.

You can also build from source with Git, stable Rust, and the required platform build tools:

```sh
git clone https://github.com/sajaddp/sonjoo-seo-audit.git
cd sonjoo-seo-audit
cargo install --locked --path .
sonjoo --version
```

Run `sonjoo self doctor` to inspect the installed engine and browser availability.

## Sample reports

See what Sonjoo records before installing. The [reproducible sample crawl](docs/examples/README.md) includes a broken internal link and the affected URL, recorded evidence, and repair guidance.

[HTML](docs/examples/crawl-report.html) (download and open locally) · [JSON](docs/examples/crawl-report.json) · [Markdown](docs/examples/crawl-report.md) · [AI-readable text](docs/examples/crawl-report.txt)

The dashboard also supports PDF and XLSX reports. Use the export format that fits your review, developer handoff, or automated workflow.

## Understand the evidence and the score

Sonjoo's score summarizes technical website audit health using applicable, measured checks and explicit weights. Related observations are grouped to avoid counting the same problem twice. Confirmed foundational indexing or delivery blockers can limit the overall score.

A score is only meaningful alongside its measurement scope and coverage. Missing evidence is not a pass. Diagnostic and advisory findings can still deserve attention even when they do not contribute to the score. When a score is provisional and valid bounds are available, reports lead with the conservative lower bound and show the possible range.

A provisional or unavailable score cannot meet a required positive numeric CI threshold. Compare measured results with compatible scope and settings.

[Scoring methodology](docs/SCORING.md) · [Rule evidence](docs/SCORING_RULE_EVIDENCE.md) · [Reports and coverage](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/)

## Frequently asked questions

**Is Sonjoo free?** Yes. Sonjoo is open source under the [MIT License](LICENSE). Its core local audits require no paid subscription, account, or third-party API key.

**Is Sonjoo suitable for people without programming experience?** Yes. Install the desktop app, enter a website URL, and use the dashboard to review prioritized findings and repair guidance. The CLI, API, and MCP are optional interfaces for advanced workflows.

**How many pages can Sonjoo audit?** Sonjoo supports bounded website crawls, single-page audits, and supplied URL lists. Limits depend on the selected interface and configuration. See the [crawl guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/) for supported budgets and depth controls.

**Does Sonjoo audit JavaScript websites?** Yes. Supported Chromium rendering collects browser evidence and discovers additional links in the rendered document. A static audit remains available without Chromium.

**Does Sonjoo support AEO and GEO?** Yes. Answer engine optimization (AEO) checks include local answer-passage matching. Generative engine optimization (GEO) checks inspect observable crawler-facing signals and machine-readable content. Sonjoo does not measure actual AI citations or guarantee visibility in AI-generated answers.

**Does the score predict Google rankings?** No. It measures observed audit health in the selected scope. Rankings, real-user Core Web Vitals, search traffic, security certification, legal compliance, and human credibility require separate evidence.

**Can I automate audits or connect an AI agent?** Yes. Use the CLI, authenticated local HTTP API, MCP server, Agent Skill, or Rust library. Save structured reports and configure gates for reproducible checks.

## Project links

[Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/) · [Contribute](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/development/) · [Report an issue](https://github.com/sajaddp/sonjoo-seo-audit/issues) · [Roadmap](docs/todo.md) · [Third-party notices](THIRD_PARTY_NOTICES.md)

**[Run your first audit](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/).** Start with one URL, choose a verified problem to fix, and check the result. If Sonjoo earns a place in your workflow, [star the repository](https://github.com/sajaddp/sonjoo-seo-audit) to help others discover it, share your experience, or [support its development](SUPPORT.md).

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
