---
title: E-E-A-T, AI search, and custom extraction
description: Inspect observable trust and AI crawler signals, test an answer passage locally, and configure custom searches and page extraction.
---

Sonjoo can inspect visible trust evidence and crawler-facing signals, match a visitor question against a page, and run project-specific searches or extraction. Each capability reports the evidence it observed during the audit. E-E-A-T and GEO observations remain available by rule ID and URL. Scoring gives limited weight to verified signals such as applicable authorship and explicitly provided crawler-facing references. Actual credibility and AI citations require separate evidence.

## E-E-A-T and trust evidence

The E-E-A-T Evidence category looks for bylines, credential text, citations, dates, editorial policies, disclosures, About and Contact links, physical addresses, and business contact consistency. The YMYL rule uses English keyword matches to flag possible sensitive topics for editorial review. A crawl can also compare recorded business names, addresses, and phone numbers. [E-E-A-T rule catalog](../rules/eeat/) · [Google's E-E-A-T and YMYL guidance](https://developers.google.com/search/docs/fundamentals/creating-helpful-content#eat)

Select `--categories eeat` in a CLI audit to isolate these findings, or use the dashboard's category findings after a normal audit. Review the excerpts and links before drawing editorial conclusions. A byline, citation, or structured address is an observable signal. It does not verify credentials, fact-check content, or report a search engine's assessment. See [author expertise](../rules/eeat/#eeat-author-expertise), [citations](../rules/eeat/#eeat-citations), and [name, address, and phone consistency](../rules/eeat/#eeat-nap-consistency).

## Observable AI search signals

AI Search Evidence (GEO) records public directives, markup and optional representations. Run `sonjoo audit 'https://example.com/' --categories geo --no-save --format json`, or inspect the category in a dashboard report. [GEO rule catalog](../rules/geo/)

| Capability | Evidence Sonjoo checks | Rule examples |
| --- | --- | --- |
| Crawler directives | Evaluates the fetched `robots.txt` for the audited URL and distinguishes known search, training, and user-request purposes. Also checks selected content-use directives and meta or response signals. | [AI bot access](../rules/geo/#geo-ai-bot-access), [AI Preferences](../rules/geo/#geo-ai-preferences), [Content-Signal](../rules/geo/#geo-content-signals), [no-AI signals](../rules/geo/#geo-noai-signals) |
| Content structure and consistency | Inventories semantic elements, headings, paragraphs, lists and tables. Compares selected structured-data claims with visible content. | [Semantic HTML](../rules/geo/#geo-semantic-html), [structured data drift](../rules/geo/#geo-schema-drift) |
| Optional representations and discovery | Probes for `llms.txt`, `AGENTS.md`, selected well-known endpoints, and Markdown content negotiation or a neighboring Markdown file. | [llms.txt](../rules/geo/#geo-llms-txt), [AGENTS.md](../rules/geo/#geo-agents-md), [agent manifests](../rules/geo/#geo-well-known), [Markdown page](../rules/geo/#geo-markdown-page) |
| Rights and payment signals | Looks for an advertised RSL license or payment terms on an observed HTTP 402 pay-for-crawl response. | [RSL license](../rules/geo/#geo-rsl-license), [pay-per-crawl signals](../rules/geo/#geo-pay-per-crawl) |

Review crawler findings by provider and purpose. A robots decision describes the recorded policy for that crawler and URL. Search, training, and user-initiated access have different purposes. Optional files and protocols apply where a site publishes them or intends to support them. The HTTP 402 check needs a recorded challenge. A failed entry URL can end the audit before that rule runs. [OpenAI crawler purposes](https://developers.openai.com/api/docs/bots) · [Robots Exclusion Protocol](https://www.rfc-editor.org/rfc/rfc9309.html) · [HTTP 402](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.5.3)

Google documents index and snippet eligibility for its AI Search features and uses the same SEO fundamentals as Search. Use provider reports to verify actual indexing, AI visibility, or citations. [Google's guide to optimizing for generative AI in Search](https://developers.google.com/search/docs/fundamentals/ai-optimization-guide) · [Google's generative AI performance reports](https://developers.google.com/search/blog/2026/06/gen-ai-performance-reports) · [Bing AI Performance](https://www.bing.com/webmasters/help/ai-performance-9f8e7d6c)

### AI Preferences

The optional `geo-ai-preferences` check follows [draft-ietf-aipref-attach-05](https://www.ietf.org/archive/id/draft-ietf-aipref-attach-05.html) and [draft-ietf-aipref-vocab-09](https://www.ietf.org/archive/id/draft-ietf-aipref-vocab-09.html). It reads the `Content-Usage` response header for the current representation and the longest matching `Content-Usage` path for each eligible robots.txt group. Disallowed paths have no robots preference. At most 128 statements and 64 agents are evaluated.

For example, `Content-Usage: train-ai=n, ai-use=y` declines training, allows AI use and leaves search unknown. Within a dictionary the last value for each key wins. Across applicable declarations a denial prevails over permission. Review the raw values for unknown extensions and conflicts. A missing file differs from an unavailable response. These observations carry no score and establish neither crawler compliance nor indexing or citation likelihood.

## Local answer passage check

Enter a question under **Local answer check** in the dashboard, pass `--question` in the CLI, or send `question` to [the local HTTP API](../../api/reference/#start-request-options). The question must be 1–500 characters. To reproduce the example below, start the [local fixture](../../start/first-audit/#read-the-title-finding).

~~~sh
sonjoo audit 'http://127.0.0.1:18765/answers' \
  --question 'What is the return window?' --fail-under 0 --no-save --format json
~~~

Sonjoo looks for a matching passage on the entry page, using rendered HTML if available. It uses local text matching and skips selected hidden and navigation elements. It considers up to 800 characters of each candidate passage and includes up to eight links from the selected block. In the report or `extras.aeo`, review the passage, matching state, missing terms, and source links. A result may be `answer-found`, `inconclusive`, or `unavailable`. The feature needs no model account or API key. Verify the passage yourself when a question is ambiguous or split across several pages. The result does not show what an external AI service would answer.

## Custom search and extraction

### Save extraction rules in the dashboard

Open **Sites**, choose **Manage crawl profiles**, enter the website address, and create or edit a profile. Open **Custom extraction** and select **Add extraction rule**. Name the value you want to collect, choose a match method, and enter an expression.

| Match method | Example | What it returns |
| --- | --- | --- |
| CSS selector | `main h1` | Text, a named attribute, or an HTML fragment from each matching element. |
| XPath | `//main//time/@datetime` | The selected XPath value. Choose text, a named attribute, or an HTML fragment for element matches. |
| Regular expression | `SKU: ([A-Z0-9-]+)` | A match in the source HTML. Set capture group to `1` for the SKU or `0` for the entire match. |
| JSON path | `/products/*/sku` | Each SKU in an `application/json` script. |
| JSON-LD path | `/@graph/*/name` | Each name in the graph array of an `application/ld+json` script. |
| Isolated JavaScript | `return html.match(/SKU-[0-9]+/g)` | Synchronous transformations of the selected HTML string. |

Use **Advanced options** to choose original or rendered HTML, change the output, or keep multiple matches. Rendered rules need a successful Chromium capture. Open **Test rule**, paste a sample of the chosen HTML source, and select **Run test**. Sonjoo evaluates the sample locally and shows the values as text. It makes no website request and does not save the sample.

To test a live page you are authorized to access, enter its **Page URL** and select **Preview URL**. This contacts the site, respects robots.txt and limits requests to the profile’s scheme, host and port. The preview uses Chromium for rendered rules. It does not save an audit or follow links. A page that depends on third-party scripts may render differently during preview.

For CSS or XPath, choose **Pick from sample** or **Pick from URL** in **Test rule**. Select one of up to 300 text elements to fill the expression and preview up to 100 matches. The picker displays text without executing page scripts. The first test reuses that document. Sonjoo holds up to four URL samples in memory, each for one selection or two minutes. If a sample expires, choose **Pick from URL** again. Use **Preview URL** for a fresh fetch.

Structured rules read script data without running it. Use [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901) segments such as `/offers/0/price`. Use `~1` for a slash and `~0` for a tilde inside a key. The `*` extension visits array items in order. **Text** preserves whitespace inside strings. **JSON value** keeps JSON quoting and types in each returned string. Missing paths produce no match. A malformed block fails the rules for that script type on the selected source.

Save the profile and select it for an audit. Site defaults and schedules use the same profile settings. Saved reports keep the rules and results from their original audit. In a crawl report, enable **Custom extraction** under **Pages** → **Columns**, or open a URL’s extraction details. CSV and Excel inventory downloads include recorded values for the current selection. The JSON report includes extraction results. A missing value means the rule ran without a match. Unavailable source data, invalid rules, execution failures, and output limits are reported separately.

A profile accepts 100 uniquely named rules. Each HTML source can contain up to 2 MiB, with up to 128 structured blocks totaling 256 KiB per script type. Paths allow 32 segments. Multiple matches default to 20 and can be set from 2 to 100. Values stay separate in source order, including duplicates. An absent attribute is skipped and an explicitly empty attribute produces an empty value.

Each value has a 2 KiB limit. The budget is 4 KiB per rule and URL and 16 MiB per audit, charging at least 8 bytes per value. Check the truncation indicator before using partial values, particularly JSON or HTML fragments. The audit stops with an error if temporary extraction records exceed 256 MiB. XPath uses [XPath 1.0](https://www.w3.org/TR/1999/REC-xpath-19991116/). Regular expressions use ECMAScript syntax.

### Transform a value with JavaScript

Choose **Isolated JavaScript** or add a rule like this to the project file.

~~~toml
[[custom.extract]]
name = "Uppercase SKUs"
method = "javascript"
expression = 'return (html.match(/sku-[0-9]+/gi) ?? []).map(s => s.toUpperCase())'
multiple = true
~~~

Return a string, an array of strings, or `null` for no match. A fresh QuickJS runtime receives the `html` string for each invocation. It has no DOM, host functions, file access, module loader, browser cookies or network client. The function body may contain up to 1,024 bytes. The runtime has a 64 MiB heap and a 1 MiB stack. Execution uses cooperative deadlines of 50 ms per rule and 150 ms for the page. Errors and timeouts are recorded as failed observations. Reports include script text under `run.javascriptExtraction`. Keep secrets out of scripts, and treat any data in the selected HTML as visible to the rule.

For lazy content, configure [authorized browser interactions](../../cli/configuration/#configure-chromium-capture) and select rendered HTML. A direct URL preview uses a fresh capture without those interactions.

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
method = "css"
expression = "main h2"
multiple = true
max_matches = 50

[[custom.extract]]
name = "Offer prices"
method = "json-ld"
expression = "/offers/*/price"
output = "json"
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
- **Extract** with `method`, `expression` and optional `source`. For CSS or XPath element matches, `output` accepts `text`, `attribute` or `html`. Set `attribute` for a named attribute. For CSS, `selector` is shorthand for `expression`. The first matching value is returned by default. Use `multiple = true` to retain more matches within the result limits.
- **Read results** in the JSON report and in the dashboard. Search results in `extras.custom` include checked, failing, and stopped counts, with up to 50 sample URLs in each failing or stopped list. Custom checks do not change built-in rule scores or add crawl targets.

CSS supports additional selectors, including `:contains()`, `:icontains()`, positional filters such as `:eq()` and `:first`, and `[attr!=value]`. For content inserted after JavaScript runs, use rendered HTML with [Chromium rendering](../accessibility-performance-rendering/). Review extracted data before sharing an export.
