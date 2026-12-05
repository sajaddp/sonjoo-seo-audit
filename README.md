# Sonjoo: Free, open-source SEO audit tool and website crawler

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)

**Find what is wrong. Know what to fix. Verify the repair.**

Sonjoo is a free, open-source technical SEO audit tool and website crawler. It helps website owners, SEO professionals, agencies, developers, and AI agents discover website issues, prioritize repairs, and verify changes using recorded evidence.

Built in Rust, Sonjoo runs locally with an interactive dashboard, command-line interface (CLI), HTTP API, and Model Context Protocol (MCP) server. Core audits require no Sonjoo account, subscription, third-party API key, or AI service.

**[Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest)** · [Quick start](#quick-start) · [Capabilities](#what-sonjoo-measures) · [AI agents](#use-audit-reports-with-an-ai-assistant) · [Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)

![Sonjoo dashboard showing audit history, website health, and scheduled audits.](docs/images/sonjoo-overview.webp)

## Why Sonjoo?

An audit finishes. You have a report full of findings, but the next decision is still unclear: which problem matters, where is it happening, and how will you know the repair worked?

Consider the [reproducible sample crawl](docs/examples/README.md). A page links to a destination that returns HTTP 404. Sonjoo records the broken destination, the source page, and the evidence. A developer can use that information to repair the link and run a focused validation instead of guessing why a score changed.

That is why Sonjoo connects each audit to a practical repair workflow:

- **Discover:** inspect pages, links, search visibility signals, and technical evidence.
- **Prioritize:** identify actionable findings and their affected URLs.
- **Repair:** use recommendations and developer briefs to address the underlying problem.
- **Verify:** repeat comparable checks and confirm the correction from evidence.

Keep your audit data on your machine, work with the tools you already use, and spend less time turning reports into tasks.

## Quick start

1. Download a package for your platform and follow the [installation guide](#install).
2. Open the Sonjoo desktop app or run `sonjoo desktop`.
3. Select **New audit**, enter a URL you are authorized to inspect, and choose a single page, website crawl, or URL list.
4. Open **Fix queue** to investigate problems. Review **Rule coverage** to understand what was measured, and validate your repairs.

[Run your first audit](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/)

## What Sonjoo measures

| Capability | What you can investigate |
| --- | --- |
| Technical SEO | HTTP responses, indexability, robots.txt, XML sitemaps, canonical URLs, redirects, and structured data |
| Website crawling and site architecture | Broken links, internal-link relationships, orphan candidates, observed click distance, URL filters, crawl depth, and resumable collection |
| On-page SEO and content | Titles, meta descriptions, headings, duplicate-content signals, and page structure |
| Performance and JavaScript SEO | Original and rendered HTML, browser diagnostics, JavaScript-discovered links, and local lab performance measurements |
| Mobile, accessibility, and images | Mobile layout evidence, accessibility checks, image delivery, alternative text, and image optimization |
| Security and privacy signals | Observed HTTPS behavior, security headers, forms, cookies, and other technical findings |
| AEO, GEO, and E-E-A-T | Answer-passage matching, observable attribution and trust signals, AI crawler access, and machine-readable content |
| Monitoring and custom extraction | Reusable site profiles, scheduled audits, saved-report comparisons, and CSS, XPath, and regex extraction |
| Reports and automation | Actionable findings, developer briefs, scoped repair validation, local integrations, and machine-readable exports |

The [audit rule catalog](https://sajaddehshiri.ir/sonjoo-seo-audit/features/rules/) explains the individual checks and their measurement prerequisites. Run `sonjoo explain --list` to see the rules in your installed copy.

## Measured performance

Sonjoo is designed for local website audits, including large crawls and detailed reports. Its Rust engine and SQLite storage support resource-conscious processing. Compressed JSON exports and bounded-memory reporting help keep large results manageable.

See the [published benchmarks](docs/benchmark-results/current.md) and [reproduction guide](docs/CRAWL_BENCHMARK.md) for measured audit time, CPU usage, memory, storage, and correctness checks. Results depend on the tested executable, website, network, hardware, crawl scope, and browser settings.

## Dashboard

Open the desktop app or run:

```sh
sonjoo desktop
```

The dashboard opens locally in your browser. Review sites, saved reports, schedules, and running audits without writing code.

- Use **Fix queue** to choose your next repair and **Findings** to inspect rule-level evidence.
- Use **Crawl Explorer** and Site Architecture to investigate URLs, links, and observed click distance.
- Adjust reporting priorities, share developer briefs, and validate corrections against affected pages.

When multiple pages link to the same verified broken destination, Sonjoo can present them as one repair. Orphan candidates describe observed crawl evidence, not proof that a page has no links anywhere on the website.

[Dashboard guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/) · [Crawling guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/)

## CLI, API, and CI

Run an authorized page audit and write a compressed JSON report without saving to history:

```sh
sonjoo audit https://example.com/ --no-save --fail-under 0 --format json.gz --output audit.json.gz
```

For a website crawl, add `--crawl --max-pages 10`. Use `--discover-sitemaps` to include eligible URLs from XML sitemaps and `--render` to collect browser evidence and discover JavaScript-rendered links with a supported Chromium installation.

For automation, configure score, coverage, and required-rule gates. The zero score threshold in the first-audit example lets you collect evidence without requiring a minimum score; configure appropriate thresholds for production CI.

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

Connect a compatible MCP client to the installed Sonjoo executable over local stdio. For example, in Codex:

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
| macOS, Apple silicon | DMG, TAR.GZ |
| Windows, x64 | MSI |
| Supported Ubuntu and Debian, x64 | DEB, TAR.GZ |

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

A score is only meaningful alongside its measurement scope and coverage. Missing evidence is not a pass. Diagnostic and advisory findings can still deserve attention even when they do not contribute to the score. When evidence is incomplete, the score is provisional; substantial uncertainty can replace the headline number with a coverage state and bounds.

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

**Start with one audit, fix a verified problem, and check the result.** If Sonjoo helps you, consider starring the repository, sharing your experience, or [supporting its development](SUPPORT.md).

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
