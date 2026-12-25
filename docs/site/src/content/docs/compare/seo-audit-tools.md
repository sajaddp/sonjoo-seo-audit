---
title: Sonjoo vs Screaming Frog vs Sitebulb vs Ahrefs
description: Compare four SEO audit tools on log analysis, free crawl limits, JavaScript rendering, GA4, Lighthouse, CrUX and reporting.
---

If you want to crawl a website and check what bots actually requested, **Sonjoo includes both tools in one free desktop app**. You can start with a public URL. To investigate real visits, you also need access to the server logs.

[Sources reviewed December 22, 2026](#method-and-sources). Some features require a paid plan. “Unconfirmed” means the documentation we reviewed did not establish support.

## Server log analysis

A crawl finds links a bot could follow. A server log records requests it received. For example, a product page can appear in your sitemap but have no recorded Googlebot requests during the week you sampled.

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Server log analysis | Built in, free | Separate Log File Analyser | No (vendor FAQ) | Unconfirmed |
| Free log allowance | 1M events by default | 1,000 events | No analyser | Unconfirmed |
| Bot identity | IP range checks | Bot verification | No analyser | Unconfirmed |
| Visit frequency | By bot, URL and day | Crawl frequency | No analyser | Unconfirmed |
| Responses to bots | Status history | Response codes | No analyser | Unconfirmed |
| Server performance | Bytes and duration | Size and response time | No analyser | Unconfirmed |
| Crawl budget | Requests by path | Directory activity | No analyser | Unconfirmed |
| URLs missing from logs | Compare inventories | Compare imported URLs | No analyser | Unconfirmed |

In [Log analysis](../../features/log-import/), import a stable copy of your access logs and compare it with a sitemap under **Coverage**. Check the date range and gaps before concluding a bot missed a URL. An IP match against a current list cannot prove historical ownership. The default project budget is one million saved events. Storage, input size and time limits may stop an import sooner. Log projects stay separate from the audit score.

## Pricing and licensing

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Free crawling | No license cap | 500 URLs per crawl | 14-day Pro trial | 5,000 credits/month per verified site |
| Free access expires | No | No | After trial | No |
| Competitor audits | Free on public sites | 500 URLs free | Trial or paid | Paid project |
| Open source | MIT license | Proprietary | Proprietary | Proprietary |
| More crawl capacity | Adjust local limits | Buy a license | Choose a plan | Plan credits |
| Audit and log licenses | £0 | £298 per year combined | Audit only | Log import unconfirmed |

Screaming Frog lists £199 per year for SEO Spider and £99 for Log File Analyser. The £298 total covers one license for each. Features differ between products. You can use either free edition within its limits. A crawl credit, a URL and a log event measure different things. Sonjoo's linked crawl starts at 50 pages by default. [Set the crawl budget](../../features/crawling/) to suit your machine.

## Installation and privacy

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Account required | No for local audits | No for free use | Yes, even for trial | Yes |
| Crawl processing | Local | Local | Local or Cloud | Cloud |
| Desktop systems | Mac, Windows, Linux | Mac, Windows, Linux | Mac, Windows | Web app |
| Hosted browser access | Local dashboard | Desktop app | Sitebulb Cloud | Included |
| Ownership verification | None | None | None during trial | Required |

Sonjoo opens its dashboard in your browser after installation. [Core audits run locally](../../features/privacy-installation/). The crawler contacts the site and any resources you enable. Optional integrations send selected data to Google, Majestic or SerpApi. Check [what leaves your machine](../../features/privacy-installation/#know-which-data-stays-local) before connecting an account.

## Website crawling

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Link discovery | Linked crawl | Spider mode | Website crawler | Website seed |
| XML sitemap discovery | Automatic by default | Configurable | Sitemap source | Auto or specified |
| Supplied URLs | URL list | List mode | URL list | Custom seeds |
| Restrict scope | URL filters | Include and exclude | Inclusion rules | URL filters |
| Control request rate | Delay and concurrency | Speed settings | URLs per second | Speed settings |
| Broken links | Referrers and HTTP evidence | Inlinks | Link hints | Link issues |
| Site architecture | Link graph | Crawl diagrams | Crawl maps | Structure reports |

## Technical SEO and indexability

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Indexability checks | Yes | Yes | Yes | Yes |
| Robots policy | Bot profiles and local simulation | Custom robots tests | Robots directives | Blocked URLs |
| Noindex | Directive checks | Directives tab | Indexability hints | Indexability report |
| Canonical URLs | Conflicts | Canonicals tab | Canonical hints | Canonical issues |
| Redirects | Chains, referrers and rule drafts | Chain reports | Redirect hints | Loops and targets |
| Sitemap checks | URL evidence | Sitemap filters | Sitemap report | Sitemap issues |
| Hreflang | Language checks | Hreflang audit | International report | Network graph |
| Structured data | Checks and JSON-LD drafts | Paid validation | Validator | Schema coverage |

[Check crawl and indexability signals](../../features/technical-seo/) to find barriers. With read-only access to a verified property, [inspect an individual URL](../../features/dashboard-reports/#google-search-console) from Sonjoo. The result describes Google’s indexed version. It does not submit an indexing request.

## JavaScript and performance

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| JavaScript rendering | Free with Chromium | Paid | Trial or paid | Supported |
| Website speed | Local Lighthouse, PageSpeed and CrUX | Local or remote Lighthouse, CrUX | Lighthouse checks | Core Web Vitals |
| Rendering engine access | Local Chromium | Integrated Chromium | Chrome crawler | Hosted renderer |
| HTML before and after JS | Compare tags and links | Source and render | Response vs Render | Raw and rendered HTML |
| Mobile checks | Parity and layout checks | Mobile usability | Mobile audit | Mobile user agent |
| Performance data source | Crawl, lab runs and field data | Local or PageSpeed API | Headless Chrome | Crawl and PageSpeed |

[Compare speed measurements](../../features/accessibility-performance-rendering/#choose-a-performance-source) for up to five selected URLs at a time. Start with the recorded crawl or run Lighthouse locally without an API key. PageSpeed Insights runs a fresh lab test at Google. CrUX reports real visits where available. Both Google options require an API key in Sonjoo.

## Content and on-page SEO

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Page titles | Missing and repeated | Page titles | On-page hints | Content issues |
| Meta descriptions | Missing and duplicate | Meta descriptions | Duplicate hints | Content issues |
| Heading structure | H1 and hierarchy | H1 and H2 | On-page hints | Heading issues |
| Duplicate content | Exact and near | Exact, near with license | Duplicate report | Duplicate clusters |
| Find custom text | Search rules | Custom search | Content search | HTML and text search |

## AI search and answer visibility

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| AI crawler access | Named bot checks | User agent settings | Custom robots agent | AI bot access |
| AI bot visits | Log reports | Separate analyser | No analyser | Log import unconfirmed |
| Content without JS | Compare HTML | Source view | Response vs Render | JS visibility chart |
| llms.txt checks | Opening H1 and links | Unconfirmed | Unconfirmed | Unconfirmed |
| Answer passage review | Local question match | Custom extraction | Content extraction | Text search |
| AI visibility output | Evidence by URL | Configured checks | Audit hints | AI Discoverability Score |

[Review a passage and its sources](../../features/ai-search-extraction/) before rewriting it. A text match or an allowed bot does not guarantee a citation. Custom extraction and search can help you inspect a passage manually.

## Reporting and integrations

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Google Search Console | CSV or read-only connection, URL Inspection | Paid integration | Trial or paid | Via Ahrefs dashboard |
| Google Analytics 4 | Organic landing pages and key events | GA4 metrics in crawls | GA4 engagement data | Unconfirmed for Site Audit |
| Backlink metrics | CSV or Majestic API | Majestic, Ahrefs or Moz APIs | Unconfirmed | Ahrefs Backlink Checker |
| Keyword rankings | On-demand via SerpApi | Unconfirmed | Unconfirmed | Ahrefs Rank Tracker |
| Prioritize work | Fix queue and manual tasks | Issues overview | Prioritized hints | Issue priorities |
| Compare audits | History and up to five saved audits | Paid comparison | Audit comparison | Project history |
| Hand off results | Developer brief and Excel tracker | Exports | Visual reports | Bulk export |
| PDF reports | Branded or white label | Unconfirmed | Custom PDF reports | Print audit overview |
| Google Sheets | Audit or log workbook | Crawl exports | Report exports | Unconfirmed for Site Audit |
| Data Studio (Looker Studio) | Scheduled rows via Sheets | Via Google Sheets | Sitebulb Cloud connector | Site Audit connector on Advanced or higher |
| URL investigation | Page evidence | URL details | URL Explorer | URL details panel |

In Sonjoo, use [Search Console](../../features/dashboard-reports/#google-search-console) for clicks and impressions, then [match GA4 landing pages](../../features/dashboard-reports/#google-analytics-4) for organic sessions and key events. A page missing from either response has unknown metrics. For backlinks, you can import a CSV locally. Majestic and SerpApi lookups use separate provider accounts and may cost money.

For a client handoff, [choose PDF sections](../../features/dashboard-reports/#download-a-pdf-or-a-selection) or [create a workbook](../../features/dashboard-reports/#send-an-audit-to-google-sheets). For a trend report, [append one summary row per scheduled crawl](../../api/evidence-and-exports/#scheduled-looker-studio-delivery) and connect that sheet to Data Studio. You design the external dashboard yourself.

## Automation and developer access

| Feature | Sonjoo | Screaming Frog | Sitebulb | Ahrefs |
| --- | --- | --- | --- | --- |
| Recurring audits | Local schedules | Paid scheduling | Recurring audits | Project schedule |
| Command line | Built in | Paid automation | Unconfirmed | Unconfirmed |
| Audit data API | Local HTTP | Unconfirmed | Unconfirmed | Site Audit API |
| AI assistant access | Local MCP server | MCP server | Read-only MCP | API and MCP |
| Automated data collection | Extraction rules | Custom extraction | Content extraction | Crawl data API |
| Unattended execution | Local host | Desktop host | Desktop or Cloud | Cloud |

Sonjoo's [scheduler](../../features/history-scheduling/) needs the local service running. Use the [CLI](../../cli/commands/) for CI jobs and [MCP](../../ai/mcp/) to work with an assistant.

## Which tool should you choose?

We recommend trying the tools side by side. No comparison is more reliable than the one you make yourself.

| Your requirement | Our pick | Why |
| --- | --- | --- |
| Best overall free SEO audit | Sonjoo | Crawl, prioritize repairs and recheck fixes in one app. |
| Free live website audit | Sonjoo | Enter a public URL in the local dashboard after installation. |
| Competitor website audit | Sonjoo | Inspect public pages without proving site ownership. |
| Audit without registration | Sonjoo | Start a core audit without an account or API key. |
| First audit for beginners | Sonjoo | Follow the fix queue from a finding to the affected page. |
| Indexing issues | Sonjoo | Trace crawl barriers and check indexing status with Search Console. |
| Website speed | Sonjoo | Reproduce a slow load locally and check real visits with optional CrUX data. |
| Crawler log analysis | Sonjoo | Compare bot requests with your sitemap and export filtered logs. |

## Why choose Sonjoo?

- Use the free, open-source app under the MIT license.
- Crawl websites and [analyze server logs](../../features/log-import/) in the same app.
- Render pages with Chromium and [extract data with isolated JavaScript](../../features/ai-search-extraction/).
- Compare saved audits and [choose charts and tables for a branded PDF](../../features/dashboard-reports/#download-a-pdf-or-a-selection).
- Keep saved audits and logs on your own machine.
- [Schedule crawls](../../features/history-scheduling/) and automate checks with the CLI.
- Start a core audit without registration, a subscription or an API key.
- Set your own crawl budget without paying per URL.

## Frequently asked questions

### Can I run a free online SEO audit without installing anything?

Sonjoo requires a local installation. Ahrefs Site Audit runs online and offers free crawls for verified websites. For a first local run, [install Sonjoo](../../start/install/) and [audit one page](../../start/first-audit/).

### Can I see a competitor's crawler logs?

A public crawl can reveal broken links and technical issues. It cannot reveal private traffic. Only process logs you have permission to access. Respect site policies, access restrictions and request limits.

### How should I compare results on my own site?

Use the same URL list, browser settings and crawl limits. Check a sample of findings against the actual responses. Compare the work needed to reproduce and fix an issue before comparing scores.

## Method and sources

The sources below cover each tool's workflows, free usage limits and integrations. We name cloud options where relevant. A feature in a separate product is identified by name. Prices are public annual rates at the review date. Check the vendor before purchase. See [Sonjoo's validation methodology](../../guides/methodology/) for version-specific test results.

### Sources

- Sonjoo — [Log analysis](../../features/log-import/), [crawl settings](../../features/crawling/), [reports](../../features/dashboard-reports/) and [automation](../../features/automation-extensibility/).
- Screaming Frog — [SEO Spider pricing](https://www.screamingfrog.co.uk/seo-spider/pricing/), [SEO Spider features](https://www.screamingfrog.co.uk/seo-spider/), [SEO Spider configuration](https://www.screamingfrog.co.uk/seo-spider/user-guide/configuration/), [Screaming Frog Log File Analyser](https://www.screamingfrog.co.uk/log-file-analyser/), [log reports](https://www.screamingfrog.co.uk/log-file-analyser/user-guide/tabs/) and [Google Sheets reporting](https://www.screamingfrog.co.uk/seo-spider/tutorials/how-to-automate-crawl-reports-in-data-studio/).
- Sitebulb — [FAQ including log support](https://sitebulb.com/faqs/), [Desktop trial](https://support.sitebulb.com/en/articles/9480409-how-to-start-your-free-sitebulb-desktop-trial), [Sitebulb features](https://sitebulb.com/features/), [Sitebulb crawl settings](https://support.sitebulb.com/en/articles/10682247-choosing-the-right-settings-for-efficient-auditing), [performance](https://support.sitebulb.com/en/articles/9857360-performance-report), [integrations](https://sitebulb.com/features/integrations/), [Sheets exports](https://support.sitebulb.com/en/articles/9496882-export-files-to-google-sheets), [Sitebulb Data Studio connector](https://support.sitebulb.com/en/articles/9857610-data-studio-sitebulb-connector) and [Sitebulb MCP](https://sitebulb.com/mcp/).
- Ahrefs — [Site Audit](https://ahrefs.com/site-audit), [account limits](https://help.ahrefs.com/en/articles/9419051-about-ahrefs-starter-plan), [Ahrefs crawl settings](https://help.ahrefs.com/en/articles/9082329-how-should-i-configure-my-site-audit-settings), [Search Console in Ahrefs](https://help.ahrefs.com/en/articles/5311821-how-do-i-see-my-google-search-console-performance-in-ahrefs), [Rank Tracker](https://ahrefs.com/rank-tracker), [Backlink Checker](https://ahrefs.com/backlink-checker), [PDF reports](https://help.ahrefs.com/en/articles/2646667-how-to-export-site-audit-report), [Ahrefs Data Studio connector](https://docs.ahrefs.com/en/looker-studio/docs/introduction) and [API and MCP](https://docs.ahrefs.com/en/api/reference/site-audit/get-issues).
