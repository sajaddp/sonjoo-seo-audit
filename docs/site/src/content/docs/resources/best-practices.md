---
title: Best practices for Sonjoo audits
description: Scope a technical SEO audit, choose crawl and rendering budgets, and interpret rule coverage, AEO answers, and GEO crawler access.
---

Start with one representative page and use its findings to choose a bounded crawl. Record the crawl settings and measurement limits alongside the results so someone else can reproduce or compare the audit.

## Scope the crawl and rendering

- Use a single-page audit for a template or a known URL. Use an internal-link crawl to find site-wide patterns. Use a URL list for a fixed inventory or a deployment's affected pages.
- Set a page limit and duration appropriate for the site. Keep robots rules and crawl rate limits in effect when auditing a site you are allowed to crawl.
- Enable Chromium rendering when the content or check requires JavaScript. Record whether the audit measured raw HTML, rendered HTML, or lab performance before comparing results.

See [Audit a page or crawl a site](/sonjoo-seo-audit/guides/audit-and-crawl/) for command examples.

## Verify coverage before interpreting a score

Compare measured and attempted pages, completion state, and rule coverage. Inspect a sample of failing evidence at the listed URL before generalizing a change to the whole site. Compare runs with the same scope, rule settings, and rendering mode.

In CI, keep the JSON artifact even if a threshold fails. Set a coverage requirement for crawl runs with enough attempted pages for that gate to be meaningful. See [CI gates](/sonjoo-seo-audit/guides/ci-gates/) and [Report findings and coverage](/sonjoo-seo-audit/guides/reports-and-coverage/).

## Interpret AEO and GEO results

| Observation | What it tells you |
| --- | --- |
| A matched passage in `extras.aeo` | Sonjoo found visible text that covers question terms on the starting page. Read the passage in context and revise incomplete answers. |
| `geo-ai-bot-access` | The recorded robots directives for a URL, grouped by crawler and purpose. Inspect the evidence for each provider and distinguish search from training access. |
| `geo-llms-txt` | An advisory check of discovery and format for `llms.txt` at origin level or through a page reference. |
| Rendered lab performance | Evidence from Sonjoo's Chromium run under the configured conditions. Use field data separately when making Core Web Vitals claims about real visitors. |

Check indexing and rankings with search engine data. Check actual AI mentions or citations in the relevant service. [Google guidance for AI in Search](https://developers.google.com/search/docs/appearance/ai-features) · [OpenAI crawler purposes](https://developers.openai.com/api/docs/bots)
