# Sonjoo — Free SEO Audit Tool, Website Crawler and Log Analyzer

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)
[![Latest Release](https://img.shields.io/github/v/release/sajaddp/sonjoo-seo-audit?label=Latest%20Release)](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/sajaddp/sonjoo-seo-audit/total?label=Total%20Downloads)](https://github.com/sajaddp/sonjoo-seo-audit/releases)
[![M8ven Score](https://m8ven.ai/badge/mcp/sajaddp/sonjoo-seo-audit)](https://m8ven.ai/mcp/sajaddp/sonjoo-seo-audit?s=readme)
[![SaferSkills 100/100](https://saferskills.ai/badge/498095dd-4349-428c-94a5-71da38dbd68a/100.svg)](https://saferskills.ai/scans/498095dd-4349-428c-94a5-71da38dbd68a)

**[Download Sonjoo](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest)** · **[Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)** · [Interactive sample report](https://sajaddehshiri.ir/sonjoo-seo-audit/#what-a-finding-looks-like)

**Find SEO problems. Know what to fix first. Verify your fixes.**

Sonjoo is an open-source technical SEO crawler for Windows, macOS on Apple silicon, and Linux. Run audits locally without coding, an account or a subscription.

![Sonjoo Audit Studio with priority fixes and local search.](docs/images/sonjoo-overview.webp)

## Quick start

1. [Install Sonjoo](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/) and open the app.
2. Select **New audit**, enter your URL, choose **Website crawl** and select **Run audit**.
3. Open **Issues**. Fix a problem, then select **Validate fix**.

## Why Sonjoo?

- **Fix broken links.** Find the source and destination.
- **Search crawled pages.** Press **Ctrl+K** (**⌘K** on Mac).
- **Check Googlebot visits.** Find sitemap URLs missing from your logs.
- **Control your crawl.** Set page limits.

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

Compare tools on your site using the same settings. [Full comparison and sources](https://sajaddehshiri.ir/sonjoo-seo-audit/compare/seo-audit-tools/)

## What can you do with Sonjoo?

Goal | How Sonjoo helps
--- | ---
Indexing | Find blocked pages and conflicting directives.
Internal links | Find potential orphan pages.
Content | Catch duplicate titles and missing descriptions.
Speed | Compare Lighthouse tests with real user data from CrUX.
Traffic | Check landing pages with Search Console and GA4.
AI search (AEO/GEO) | Review answer passages, AI crawler access and attribution.
Track fixes | Schedule audits and spot recurring issues.
Client reports | Share branded PDFs or export to Google Sheets.

## Automate audits

Use the [CLI](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/commands/) or [local HTTP API](https://sajaddehshiri.ir/sonjoo-seo-audit/api/quickstart/).

```sh
sonjoo audit https://example.com/ --crawl --no-save
```

### Use audit reports with an AI assistant

Install the [`sonjoo-audit` skill](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/agent-skills/) or connect the [MCP server](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/).

> Which broken links should I fix first?

## Open source

❤️ **Sonjoo is free for everyone.** If it saved you time or money, please [give Sonjoo a star](https://github.com/sajaddp/sonjoo-seo-audit) to help others discover it.

[Support development](SUPPORT.md) · [MIT License](LICENSE) · [Contribute](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/development/) · [Report an issue](https://github.com/sajaddp/sonjoo-seo-audit/issues)
