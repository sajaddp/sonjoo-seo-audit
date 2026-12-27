# Sonjoo — Free SEO crawler and server log analyzer

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)
[![M8ven Score](https://m8ven.ai/badge/mcp/sajaddp/sonjoo-seo-audit)](https://m8ven.ai/mcp/sajaddp/sonjoo-seo-audit?s=readme)
[![Security: A — Skills Directory](https://www.skillsdirectory.com/api/skills/sajaddp-sonjoo-audit/badge)](https://www.skillsdirectory.com/skills/sajaddp-sonjoo-audit)

**[Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest)** · **[Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)** · [Quick start](#quick-start) · [Sample report](docs/examples/crawl-report.md)

**Find SEO problems. Know what to fix. Verify the results.**

Run a technical SEO audit on Windows, macOS or Linux. Find broken links, duplicate content and indexing problems in a dashboard available in six languages. Core audits run locally without an account, subscription or API key.

![Sonjoo’s Architecture view shows the link from /broken to /gone, where the link check returned HTTP 404.](docs/images/sonjoo-overview.webp)

## Why Sonjoo?

- **Know which page to edit.** In the [sample crawl](docs/examples/README.md), `/broken` links to `/gone`, which returns HTTP 404. You can fix the link on `/broken` or restore `/gone`, then recheck the finding.
- **See where crawlers actually went.** Compare your sitemap with server logs in the same app. Find important pages with no recorded Googlebot visits during the period you checked.
- **Control your crawl.** Set a page budget that fits your machine. There is no license limit on URLs. Reports stay local unless you choose to share them.

## Sonjoo vs Screaming Frog vs Sitebulb vs Ahrefs

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Server log analysis | **Built in, free** | Separate Log File Analyser | No (vendor FAQ) | Unconfirmed |
| Free crawling | **No license cap** | 500 URLs per crawl | 14-day Pro trial | 5,000 credits/month per verified site |
| Account required | **No for local audits** | No for free use | Yes, even for trial | Yes |
| Competitor audits | **Free on public sites** | 500 URLs free | Trial or paid | Paid project |
| JavaScript rendering | **Free with Chromium** | Paid | Trial or paid | Supported |
| Google Search Console | **CSV or read-only connection, URL Inspection** | Paid integration | Trial or paid | Via Ahrefs dashboard |
| Open source | **MIT license** | Proprietary | Proprietary | Proprietary |

“Unconfirmed” means the vendor documentation did not establish support. [See the full comparison and sources](https://sajaddehshiri.ir/sonjoo-seo-audit/compare/seo-audit-tools/).

For the most useful comparison, try each tool on your own site with the same crawl settings.

## What can you do with Sonjoo?

| Your goal | How Sonjoo helps |
| --- | --- |
| Find indexing problems | Inspect robots.txt, noindex directives, canonicals and redirects. |
| Improve internal links | Trace broken links, check crawl depth and find possible orphan pages. |
| Improve content | Find duplicate titles, missing descriptions and pages with similar text. |
| Check website speed | Run Lighthouse locally, test with PageSpeed Insights or check real user data from CrUX. |
| Investigate search traffic | Import a Search Console CSV or connect Google Search Console and GA4 to review landing pages. |
| Check answer engine optimization (AEO) | Find passages that answer a specific question. |
| Check generative engine optimization (GEO) | Review AI crawler access, source attribution and machine-readable content. |
| Track repairs | Schedule audits, compare reports and validate individual fixes. |
| Share findings | Export HTML, PDF or Excel reports, or send results to Google Sheets. |

[AI search checks](https://sajaddehshiri.ir/sonjoo-seo-audit/features/ai-search-extraction/) show what a crawler can access. They cannot tell you whether an AI service cited your site.

## Quick start

1. [Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest) and open the desktop app.
2. Select **New audit**, enter a URL you have permission to check, choose **Website crawl** and select **Run audit**.
3. Open **Issues** to see what to fix first. After making a change, select **Validate fix**.

[Installation help](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/) · [First audit guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/) · [Understand scores and coverage](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/)

## Automate audits

Run a crawl from the command line without saving it to your audit history.

```sh
sonjoo audit https://example.com/ --crawl --no-save
```

Use the [CLI](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/commands/) or [local HTTP API](https://sajaddehshiri.ir/sonjoo-seo-audit/api/quickstart/) to automate checks. Set [CI rules](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/ci-gates/) to catch regressions before release, or embed Sonjoo in a [Rust application](https://sajaddehshiri.ir/sonjoo-seo-audit/rust/embedding/).

### Use audit reports with an AI assistant

Install the [`sonjoo-audit` skill](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/agent-skills/) or connect the [MCP server](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/). Try this prompt.

> Find the broken links in my latest audit. Show me which pages to edit and how to verify each fix.

## Sample reports and benchmarks

Explore the same crawl in [Markdown](docs/examples/crawl-report.md), [HTML](docs/examples/crawl-report.html) or [JSON](docs/examples/crawl-report.json). See [v1.6.0 benchmark results](docs/benchmark-results/current.md) for measured runtime, memory and disk use.

## Open source

❤️ **Sonjoo is free for everyone.** If it saved you time or money, please [give Sonjoo a star](https://github.com/sajaddp/sonjoo-seo-audit). It takes one click and helps others discover it.

Sonjoo is released under the [MIT License](LICENSE). You can also [support its development](SUPPORT.md).

[Contribute](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/development/) · [Report an issue](https://github.com/sajaddp/sonjoo-seo-audit/issues) · [Roadmap](docs/todo.md) · [Security](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.md)

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
