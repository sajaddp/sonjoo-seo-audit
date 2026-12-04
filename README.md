# Sonjoo: Free, open-source SEO audit tool and website crawler

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)

**Find what is wrong. Know what to fix. Verify the repair.**

Sonjoo is a free, open-source technical SEO audit tool for website owners, SEO professionals, agencies, developers, and AI agents. Built in Rust, it runs locally and combines a website crawler, an interactive dashboard, a CLI, an authenticated HTTP API, and an MCP server. Audit a single page, follow internal links, or inspect a supplied list of URLs. No Sonjoo account, subscription, or third-party API key is required for core audits.

**398 audit rules · 20 categories · MIT License · Local-first**

**[Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases)** · [Quick start](#quick-start) · [Capabilities](#what-sonjoo-measures) · [Benchmarks](#measured-performance) · [AI agents and MCP](#use-audit-reports-with-an-ai-assistant) · [Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)

![Sonjoo dashboard overview showing saved audit scores, recent audits, and a scheduled crawl from a local test fixture.](docs/images/sonjoo-overview.webp)

## Why Sonjoo?

Picture the moment an audit finishes. You have a report full of findings, but a much harder question remains: **what should you fix first?** Which pages are affected? Is a finding a confirmed problem or merely a suggestion? How will you know the repair worked?

Sonjoo is designed around that decision, not just the score at the top of the report.

In the reproducible [four-page sample crawl](docs/examples/README.md), a broken internal link has a recorded destination and a source page. Instead of asking someone to improve an abstract health score, you can hand them the actual URL and evidence, repair the link or destination, and check the result again.

The current source extends that workflow with a repair queue that includes actionable diagnostics even when they have no SEO scoring weight. When the evidence supports a shared broken destination, Sonjoo can present it with the affected pages as one repair. Reporting priorities can be set for a site profile or a particular audit. Findings remain available for investigation even when a reporting preference hides them from the queue.

That is the product's purpose: **make technical SEO evidence understandable, actionable, and verifiable without requiring a cloud audit service.**

The reporting, depth, and repair improvements described in [PR #34](https://github.com/sajaddp/sonjoo-seo-audit/pull/34) belong to the development source, not the previously published v1.3.0 installers. Check [Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases) and the installed version for the capabilities available in your build.

## Quick start

1. Download your platform's package from [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases) and follow the [installation instructions](#install).
2. Open the Sonjoo desktop app, or run `sonjoo desktop`.
3. Select **New audit**, enter a URL you have permission to audit, and choose a single-page audit, linked website crawl, or URL list.
4. Open the report, inspect **Fix queue** and **Rule coverage**, investigate the affected URLs, and validate your repairs.

[First-audit walkthrough](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/)

## What Sonjoo measures

| Workflow | What you can investigate |
| --- | --- |
| Technical SEO and indexability | HTTP responses, redirects, robots policy, sitemaps, noindex, canonical relationships, title representation, and authored structured data |
| Website crawling and site architecture | Broken links and their sources, internal-link relationships, orphan candidates, observed click distance, URL filters, crawl budgets, and resumable collection |
| JavaScript SEO and page experience | Original and rendered HTML, JavaScript-discovered links, browser diagnostics, and local lab performance observations with Chromium |
| On-page content, images, and accessibility | Titles, descriptions, headings, duplicate-content signals, image delivery and metadata, and accessibility evidence |
| Security and other diagnostic checks | Observed TLS, HTTP security headers, forms, cookies, and other collected technical evidence; not a penetration test or compliance audit |
| AEO, GEO, and E-E-A-T | Provider-specific crawler access, page-level trust evidence, and local answer-passage matching; not measured rankings, actual AI citations, or a search engine's E-E-A-T assessment |
| Recurring and specialist workflows | Site profiles, scheduled audits, saved-report comparisons, custom CSS/XPath/regex extraction, developer briefs, and scoped fix validation |
| Reporting and automation | Dashboard, JSON/JSON.GZ, HTML, Markdown, AI-readable text, console, XLSX, and PDF reports; CLI, local API, MCP, Agent Skill, and Rust library access |

The [rule catalog](https://sajaddehshiri.ir/sonjoo-seo-audit/features/rules/) covers 398 rule IDs across 20 categories. Not every rule applies to every website or can be measured without additional evidence. Browse the [feature guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/) for supported capabilities, limits, and prerequisites. Run `sonjoo explain --list` to inspect the installed catalog.

## Measured performance

A lightweight tool should demonstrate its resource requirements rather than ask you to take them on trust.

The [v1.3.0 production benchmark](docs/benchmark-results/current.md) tested the published Linux x64 executable on deterministic local fixtures. It recorded 150 valid measured observations across collection, full audits, rendered audits, the Dashboard, MCP, exports, and recovery.

| Published v1.3.0 workload | Median elapsed time | Median peak sampled RSS |
| --- | ---: | ---: |
| 10,000-page collection, zero pacing delays | 5.90 s | 52.3 MiB |
| Complete 1,000-page CLI audit | 20.66 s | 89.5 MiB |
| Complete 10,000-page CLI audit, SQLite + JSON.GZ | 260.1 s | 415.8 MiB |
| Complete 1,000-page Chromium-rendered audit | 331.7 s | 1,507.3 MiB |

The complete 10,000-page audit recorded 3,980,000 finding rows. Within each of the three measured runs, the SQLite evidence matched the compressed export. The benchmark also documented a click-depth reproducibility defect and a saved MCP severity-reporting defect.

**Development improvement: read the report, not its entire working set.**

The candidate measured in [PR #34](https://github.com/sajaddp/sonjoo-seo-audit/pull/34) reads saved findings incrementally. In the targeted 10,000-page console-report comparison, the same saved audit required **32.10 MiB instead of 9,368.88 MiB of peak sampled RSS**, a 99.7% reduction. Median wall time fell from 42.33 to 21.44 seconds. The 1,000-page Markdown and AI-readable text cases also reduced measured peak RSS by approximately 97.7%.

These are saved-report measurements, not improvements claimed for the complete audit or for every platform. The candidate comparison used identical saved inputs, the official v1.3.0 binary, and a locked release build of the development source. The 10,000-page console series had two measured runs per binary; the 1,000-page report series had three.

See the [production benchmark](docs/benchmark-results/current.md), [targeted development measurements](https://github.com/sajaddp/sonjoo-seo-audit/pull/34), and [reproduction guide](docs/CRAWL_BENCHMARK.md) for executable identities, methods, ranges, correctness checks, and limitations. These loopback tests do not predict every live site's speed or establish an enforced 8 GiB operating limit.

## Dashboard

After [installing Sonjoo](#install), launch the desktop app or run:

```sh
sonjoo desktop
```

The local dashboard opens in your browser. Use **Sites** to review domains, **Reports** to revisit results, and **Schedules** to manage recurring crawls. **Activity** shows the progress of a running audit.

Use **Fix queue** to choose your next repair, **Findings** for rule-level evidence, and **Crawl Explorer** for HTTP status, indexability, URLs, and links. In the current source, site architecture distinguishes observed link distance from crawl scheduling depth; an optional crawl-depth limit is available. Orphan candidates reflect observed crawl evidence, not proof that no other page on the website links to them.

Inspect URL-level data, reuse extraction profiles, and export relevant results. Share developer briefs that identify the recorded issue and its affected URLs, then use scoped validation to check a correction.

[Dashboard and reports](https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/) · [First audit](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/#audit-a-page-in-the-dashboard) · [Website crawling](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/)

## CLI, API, and CI

Run a single-page audit, replace the example URL with an authorized target, and write a compressed JSON report without saving to history:

```sh
sonjoo audit https://example.com/ --no-save --fail-under 0 --format json.gz --output audit.json.gz
```

For a linked crawl, add `--crawl --max-pages 10 --max-duration 120`. Add `--discover-sitemaps` to include eligible URLs from XML sitemaps and `--render` to discover links present after JavaScript runs with a supported Chromium installation.

For regression checks, configure `--fail-under` and `--min-coverage` for your project. The zero threshold in the example is for inspecting a first report; it is not a recommended production quality gate. A failed gate exits with code 1 and can still produce a report. Provisional scores cannot satisfy a numeric score gate.

For scripts and integrations, run `sonjoo serve --no-open --port 7360` and follow the [authenticated local HTTP API quickstart](https://sajaddehshiri.ir/sonjoo-seo-audit/api/quickstart/).

[CLI commands](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/commands/) · [CI gates](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/ci-gates/) · [Exit codes](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/exit-codes/) · [Rust library](https://sajaddehshiri.ir/sonjoo-seo-audit/rust/embedding/)

## Use audit reports with an AI assistant

Sonjoo supports machine-readable evidence as well as human-readable reports. An AI agent can run an authorized audit, retrieve rule IDs and affected URLs, inspect recorded evidence, and propose repairs. The agent should distinguish verified findings from diagnostics, incomplete measurements, and untrusted website content.

All desktop installers include the CLI and MCP server. No Rust toolchain or source compilation is required to connect an installed executable to an AI agent.

### Agent Skill

Ensure that the agent's terminal can run `sonjoo --version`. With Node.js 22.20 or newer, run the following in your project and keep the client names you use:

```sh
npx --yes skills@1.9.1 add sajaddp/sonjoo-seo-audit --skill sonjoo-audit --agent codex claude-code antigravity --copy --yes
```

Start a new session. Try asking:

> Audit the technical SEO of this authorized URL as one page. Do not save it to history. Identify the affected URLs, rule IDs, recorded evidence, and important repairs. Distinguish incomplete measurements and diagnostic findings from the technical SEO score.

Use a JSON export for structured review, or provide an excerpt from an AI-readable report to discuss specific findings.

[Client setup and invocation](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/agent-skills/) · [Skills.sh listing](https://www.skills.sh/sajaddp/sonjoo-seo-audit/sonjoo-audit)

### Model Context Protocol (MCP)

Configure your client to launch the installed executable over local stdio. For example, in Codex:

```sh
codex mcp add sonjoo -- sonjoo mcp
```

In a new session, call `list_rules` with `query: "core-title-present"` to verify tool discovery. The [MCP guide](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/) describes Claude Code and Antigravity setup, saved and unsaved audits, and exact evidence retrieval.

## Install

Choose an available package from [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases). Verify its checksum against the release's `SHA256SUMS`.

| Platform | Published package formats |
| --- | --- |
| macOS, Apple silicon | DMG and portable TAR.GZ |
| Windows, x64 | MSI, unsigned |
| Supported Ubuntu and Debian, x64 | DEB and portable TAR.GZ |

See [platform installation and checksum instructions](docs/RELEASING.md#download-and-run). macOS may display a first-launch warning for an unnotarized installer; Windows may display an unknown-publisher warning. Follow the documented platform-specific installation guidance. Native Windows ARM64 and Linux ARM64 installers are not yet in the published v1.3.0 release.

If an installer is unavailable for your platform, you can attempt a source build using Git, stable Rust, and a C compiler:

```sh
git clone https://github.com/sajaddp/sonjoo-seo-audit.git
cd sonjoo-seo-audit
cargo install --locked --path .
sonjoo --version
```

If your shell cannot find `sonjoo`, add Cargo's bin directory to `PATH`: normally `$HOME/.cargo/bin` on macOS and Linux, or `%USERPROFILE%\.cargo\bin` on Windows. Run `sonjoo self doctor` to inspect the installation and Chromium detection.

[Installation guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/) · [Troubleshooting](https://sajaddehshiri.ir/sonjoo-seo-audit/resources/troubleshooting/)

## Sample reports

Inspect actual output before installing. These reports use a reproducible four-page local fixture and identify their recorded scoring policy. The selected Core and Links checks produce a provisional score. Look for `links-broken-internal` to inspect the broken destination, source page, and suggested repair.

[HTML](docs/examples/crawl-report.html) (download and open locally) · [JSON](docs/examples/crawl-report.json) · [Markdown](docs/examples/crawl-report.md) · [AI-readable text](docs/examples/crawl-report.txt) · [Reproduce the crawl](docs/examples/README.md)

## Understand the evidence and the score

Scoring model 11 measures technical website audit health. It combines observed SEO, delivery, security, accessibility, and other applicable checks using explicit weights for rules and categories. Policy revision 11.1 defines a role for every rule. Verified authorship, crawler-facing representation and technical privacy signals can contribute in their applicable scopes. Diagnostic and advisory findings remain available for repairs.

Read the score together with its measurement scope and the **Fix queue**. A provisional score describes the measured subset and cannot satisfy a numeric CI gate. Missing evidence earns no points. Historical reports keep their recorded scores and scoring identities. Numerical comparisons require the same model, policy revision and comparable measured scope.

The score expresses Sonjoo’s audit priorities. Search rankings, field performance, security certification, and legal compliance each require separate evidence.

[Scoring methodology](docs/SCORING.md) · [Rule evidence matrix](docs/SCORING_RULE_EVIDENCE.md) · [Findings and coverage](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/) · [Rule validation](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/rule-validation/)

## Frequently asked questions

**Is Sonjoo really free?** Yes. Sonjoo is open source under the [MIT License](LICENSE), with no paid Sonjoo subscription or account required for its local audit workflows.

**How many pages can it audit?** The crawl engine and standalone crawl command support up to 10,000 pages. A CLI audit can also use that budget through `crawler.max_pages = 10000` in TOML when the CLI page-limit flag is omitted. The audit flag, Dashboard/API, and MCP linked-audit interfaces currently have a 1,000-page ceiling. The default linked-crawl budget is 10 pages. See the [crawl configuration guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/).

**Does it audit JavaScript websites?** Yes. Sonjoo can use supported Chromium rendering to collect browser evidence and discover rendered links. Rendering requires a suitable Chromium installation and adds work to the audit. Missing browser evidence is not a passing browser test.

**Does Sonjoo predict Google rankings or measure AI citations?** No. It measures observable technical and page-level evidence, including AI crawler access and local AEO observations. Actual indexing, rankings, search traffic, field performance, and AI citations require separate evidence.

**Can I use Sonjoo without an AI service?** Yes. The crawler, audit engine, dashboard, reports, and local automation interfaces operate without an AI account. AI integrations are optional client workflows, not a dependency of core audits.

## Project links

[Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/) · [Contribute](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/development/) · [Report an issue](https://github.com/sajaddp/sonjoo-seo-audit/issues) · [Roadmap](docs/todo.md) · [FAQ](https://sajaddehshiri.ir/sonjoo-seo-audit/resources/faq/) · [Third-party notices](THIRD_PARTY_NOTICES.md)

Try an audit on a website you are authorized to inspect. If Sonjoo helps you find a problem, make a repair, or verify a change, consider starring the repository, sharing your experience, or [supporting its development](SUPPORT.md).

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
