---
title: E-E-A-T, AI search signals, and custom extraction
description: Inspect observable trust and AI crawler signals, test an answer passage locally, and configure custom searches and page extraction.
---

Sonjoo can inspect visible trust evidence and crawler-facing signals, match a visitor question against a page, and run project-specific searches or extraction. Each capability reports the evidence it observed during the audit.

## E-E-A-T and trust evidence

The [E-E-A-T category](../rules/eeat/) looks for evidence related to experience, expertise, authoritativeness, and trustworthiness. Examples include author bylines and credentials, citations, dates, editorial policies, disclosures, About and Contact links, physical addresses, and business contact consistency. Some checks look for signals on sensitive topics or use crawl context to compare a business's visible name, address, and phone.

Select `--categories eeat` in a CLI audit to isolate these findings, or use the dashboard's category findings after a normal audit. Review the excerpts and links before drawing editorial conclusions. A byline, citation, or structured address is an observable signal. It does not verify credentials, fact-check content, or report a search engine's assessment. See [author expertise](../rules/eeat/#eeat-author-expertise), [citations](../rules/eeat/#eeat-citations), and [name, address, and phone consistency](../rules/eeat/#eeat-nap-consistency).

## Observable AI search signals

The [AI Search Readiness category](../rules/geo/) inspects public website signals that can affect how some automated systems discover or read content. Run `sonjoo audit 'https://example.com/' --categories geo --no-save --format json`, or inspect the category in a dashboard report.

| Capability | Evidence Sonjoo checks | Rule examples |
| --- | --- | --- |
| Crawler directives | Evaluates the fetched `robots.txt` for the audited URL and distinguishes known search, training, and user-request purposes. Also checks selected content-use directives and meta or response signals. | [AI bot access](../rules/geo/#geo-ai-bot-access), [Content-Signal](../rules/geo/#geo-content-signals), [no-AI signals](../rules/geo/#geo-noai-signals) |
| Content structure and consistency | Looks for semantic HTML and text structure and compares supported structured-data claims with visible content. | [Semantic HTML](../rules/geo/#geo-semantic-html), [structured data drift](../rules/geo/#geo-schema-drift) |
| Machine-readable discovery | Checks for `llms.txt` as an advisory signal, `AGENTS.md`, selected well-known agent manifests, and Markdown content negotiation or a neighboring Markdown file. | [llms.txt](../rules/geo/#geo-llms-txt), [AGENTS.md](../rules/geo/#geo-agents-md), [agent manifests](../rules/geo/#geo-well-known), [Markdown page](../rules/geo/#geo-markdown-page) |
| Rights and payment signals | Looks for an advertised RSL license or payment terms on an observed HTTP 402 pay-for-crawl response. | [RSL license](../rules/geo/#geo-rsl-license), [pay-per-crawl signals](../rules/geo/#geo-pay-per-crawl) |

These checks read directives and probe for files or responses. They do not impersonate the listed crawlers, verify policy enforcement, transact payments, or measure actual inclusion or citations. The HTTP 402 check depends on response evidence available to rule evaluation. A failed entry URL can end the audit before that rule runs. Discovery file formats vary across services. Google does not require special AI files or markup for its AI Search features. See [Google's AI Search guidance](https://developers.google.com/search/docs/appearance/ai-features) and [OpenAI crawler purposes](https://developers.openai.com/api/docs/bots).

## Local answer passage check

Enter a question under **Local answer check** in the dashboard, pass `--question` in the CLI, or send `question` to [the local HTTP API](../../api/reference/#start-request-options). The question must be 1–500 characters. To reproduce the example below, start the [local fixture](../../start/first-audit/#read-the-title-finding).

~~~sh
sonjoo audit 'http://127.0.0.1:18765/answers' \
  --question 'What is the return window?' --fail-under 0 --no-save --format json
~~~

Sonjoo looks for a matching passage on the entry page, using rendered HTML if available. It uses local text matching and skips selected hidden and navigation elements. It considers up to 800 characters of each candidate passage and includes up to eight links from the selected block. In the report or `extras.aeo`, review the passage, matching state, missing terms, and source links. A result may be `answer-found`, `inconclusive`, or `unavailable`. The feature needs no model account or API key. Verify the passage yourself when a question is ambiguous or split across several pages. The result does not show what an external AI service would answer.

## Custom search and extraction

### Save extraction rules in the dashboard

Open **Sites**, choose a website under **Crawl profiles**, and create or edit a profile. Open **Custom extraction** and select **Add extraction rule**. Name the value you want to collect, choose a match method, and enter an expression.

| Match method | Example | What it returns |
| --- | --- | --- |
| CSS selector | `main h1` | Text, a named attribute, or an HTML fragment from each matching element. |
| XPath | `//main//time/@datetime` | The selected XPath value. Choose text, a named attribute, or an HTML fragment for element matches. |
| Regular expression | `SKU: ([A-Z0-9-]+)` | A match in the source HTML. Set capture group to `1` for the SKU or `0` for the entire match. |

Use **Advanced options** to choose original or rendered HTML, change the output, or keep multiple matches. Rendered rules need a successful Chromium capture. Open **Test rule**, paste a sample of the chosen HTML source, and select **Run test**. Sonjoo evaluates the sample locally and shows the values as text. It makes no website request and does not save the sample.

Save the profile and select it for an audit. Site defaults and schedules use the same profile settings. Saved reports keep the rules and results from their original audit. In a crawl report, enable **Custom extraction** under **Crawl** → **Columns**, or open a URL’s extraction details. CSV and Excel inventory downloads include recorded values for the current selection. The JSON report includes extraction results. A missing value means the rule ran without a match. Unavailable source data, invalid rules, execution failures, and output limits are reported separately.

A profile supports up to 16 extraction rules. The sample and each HTML source are limited to 2 MiB for advanced extraction. The inventory, URL details and their exports retain up to 20 matches per rule and URL. Each value is limited to 2 KiB, each rule and URL to 4 KiB, and the audit to 16 MiB of extraction values in those views. XPath uses [XPath 1.0](https://www.w3.org/TR/1999/REC-xpath-19991116/). Regular expressions use ECMAScript syntax.

### Configure extraction and search in the CLI

Use a [CLI project configuration](../../cli/configuration/) to look for a release notice, detect unwanted text, or collect values specific to your site. Add entries to `sonjoo.toml` and adapt the selectors, scope and URL to a site you are authorized to audit. Validate the file, then run the audit with JSON output.

~~~toml
[[custom.search]]
name = "Check the documentation version notice"
where = "selector"
selector = "main .version-notice"
text = "Version"
expect = "present"
scope = "/docs/"

[[custom.extract]]
name = "Documentation headings"
selector = "main h2"
multiple = true

[[custom.extract]]
name = "Product SKU"
method = "regex"
expression = 'SKU: ([A-Z0-9-]+)'
group = 1
source = "original"
~~~

~~~sh
sonjoo config validate --config ./sonjoo.toml
sonjoo audit 'https://example.com/docs/' --config ./sonjoo.toml \
  --crawl --max-pages 25 --no-save --format json
~~~

- **Search** text, raw HTML, head HTML, body HTML, or text inside matching CSS elements. Use a literal or ECMAScript regular expression and require presence or absence. A selector-only search checks for an element. Scope searches by a path prefix, or by a regular expression when using regex matching. Set `severity` to `warn` or `fail` and `fail_ci = true` if failures should affect a [CI gate](../../guides/ci-gates/).
- **Extract** with `method`, `expression` and optional `source`. For CSS or XPath element matches, `output` accepts `text`, `attribute` or `html`. Set `attribute` for a named attribute. The original `selector` and `attribute` configuration still works. The first matching value is returned by default. Use `multiple = true` to retain more matches within the result limits.
- **Read results** in the JSON report and in the dashboard. Search results in `extras.custom` include checked, failing, and stopped counts, with up to 50 sample URLs in each failing or stopped list. Custom checks do not change built-in rule scores or add crawl targets.

CSS accepts selected legacy extensions, including `:contains()`, `:icontains()`, positional filters such as `:eq()` and `:first`, and `[attr!=value]`. For content inserted after JavaScript runs, use rendered HTML with [Chromium rendering](../accessibility-performance-rendering/). Review extracted data before sharing an export.
