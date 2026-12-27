---
title: Dashboard, scoring and report exports
description: Match Search Console and GA4 data to URLs, review audit evidence, compare sites and export to PDF, Excel or Google Sheets.
---

On your first visit, **Home** shows the audit form. Enter a URL to start without creating a project. Once you save an audit, Home shows recent reports, the latest audit’s page check results and suggested repairs. Select **Review fix** for evidence or **Open report** for the full summary. With multiple sites, use the site filter to narrow the overview. Your selection stays in the URL.

Use **Sites** to open a site's latest audit, issues, page inventory, score history, profiles and scheduling. Use the arrow beside the site name in the header to search for another domain. **Reports** lists saved audits, **Activity** shows live runs, and **Schedules** manages recurring crawls. **Log analysis** has independent projects that can span multiple hosts.

On desktop, site, report and log tools appear below the workspace links. **Collapse navigation** and **Expand navigation** control the width throughout the app. On small screens, use the menu for the workspace and the **Report section** or **Log view** selector for the current tool.

Open the date beside the site name in a saved report to switch to a recent audit of that domain. Check the URL and audit ID when two audits have the same timestamp. Use **Reports** to browse the full history.

Report data is also available through the CLI, HTTP API, and MCP.

## Change the dashboard language

Open **Settings → Dashboard language** to choose English (default), Persian, Arabic, Simplified Chinese, Russian or Turkish. The dashboard reloads and remembers your selection in this browser. All languages use the bundled Vazirmatn font. Characters it does not cover, including Chinese and Cyrillic letters, use a system font. Persian and Arabic use a right-to-left layout. URLs and code remain left to right. Captured content and technical evidence retain their original values. Interface text without a translation appears in English. This setting does not change crawling, scoring, exported data or the documentation language.

## Start and monitor a dashboard audit

Open Sonjoo from the desktop launcher or run `sonjoo serve`. Use the form on first launch or select **New audit**. Choose **Single page** to check one URL, **Website crawl** to follow links, **XML sitemap** to check listed pages, or **URL list** to paste URLs or import a CSV.

Google Search Console is optional. Leave **Without Search Console** selected, choose **Import CSV** for a Search Console export, or connect your Google account. The CSV here supplies search performance data. A CSV under **URL list** supplies the URLs to audit.

Review the scope, page limit, collection method and rules in **Run plan**. Open **Checks and collection** and use **Find a setting** for advanced options. Review any saved page text, private captures and WARC options before starting. To keep a report only temporarily, turn off **Save report to history**.

**Fetch and crawl settings** includes timeout, crawl duration, and concurrency. Rendering settings appear when Sonjoo detects a supported browser. **Local answer check** accepts a question for the entry page. Follow progress in **Activity**. **Cancel audit** only stops the run whose ID you see. If another audit has started, open Activity again to review it. The report opens when an audit you started from **New audit** finishes. **Audit again** restores recorded settings and retained URL-list seeds for review. [Crawl modes and options](../crawling/) · [Install and open the dashboard](../../start/install/#open-the-dashboard)

Open **Collection details** during a run for collection evidence and available CPU and memory measurements. In **Activity**, the current operation and elapsed time are visible while an audit runs. During collection, the discovered and fetched counts describe the crawl so far. The page-check meter uses the number of pages available for checks after collection. The last checked category can appear while a page is still being processed.

The dashboard uses the default web browser and needs JavaScript. Choose System, Light or Dark under **Settings → Appearance** or use the theme menu in the header. Use the CLI for a terminal-only workflow or `sonjoo serve --no-open` to start the service without opening a tab. [Interface and package choices](../privacy-installation/)

Choose **Donate to Sonjoo** in the sidebar to copy or scan a [recipient wallet](../../contribute/support/). Solana Mainnet supports SOL, USDT (SPL) and native USDC at the same address. Select the asset in your wallet and keep SOL for fees. You can also send USDT on Ethereum or BTC on Bitcoin. Donations are optional and sent from your own wallet. After a successful manual audit, a donation prompt can appear below **Summary** at most once every 30 days in this browser. Choose **Maybe later** to dismiss it or **Don’t show again** to turn it off.

## Use SEO tools without a crawl

Open **SEO tools** from the sidebar and select a tool. Each tool has its own page that you can bookmark. Use the **SEO tools** link above the title to return to the list. These tools leave the saved report and its score unchanged.

- **UTM link builder** creates a campaign URL from a destination, source, medium and campaign name. Review any existing campaign parameters before replacing them. The destination is never opened.
- **Draft content analysis** processes the text on your local Sonjoo server. Select a language and choose **Analyze draft**. Open a phrase group and select a phrase to highlight its first occurrence. The percentage uses all word sequences of that length in the draft. Editing clears the results. Sonjoo does not save the draft.
- **Competitor keyword gaps** accepts a local JSON array of up to 10,000 rows and 4 MiB. Expand **Example JSON** for the fields and enter the reference and competitor domains. Only an explicit complete observation outside the ranking range and a ranked competitor in a comparable sample establish a gap. Clear **Confirmed gaps only** to inspect other observations.

## Track work separately from findings

Open a site and expand **Manual review** to create tasks, assign priorities and export Markdown. Completed counts exclude tasks marked **Not applicable** from the denominator. Sonjoo saves checklists and URL targets in the local database, separately from audit scores. They survive desktop restarts. Export the checklist before clearing the database.

In a report, use **Export report → Repair tracker · Excel** for an offline copy of the repair queue. Enter owners, due dates and notes on **Actions**. Change the status to update **Progress**. Excluded rows do not count toward applicable work. Workbook edits do not change the report.

## Customize the summary

In **Summary → Customize summary**, choose which sections to show and move them up or down. The layout applies to reports in this browser. **Reset layout** restores the defaults. Hidden coverage remains available for review. Sections require the corresponding recorded data. These choices never change the score or exported report.

When you switch audits for the same site, compatible investigation filters follow you. If a section needs evidence that the selected audit lacks, the dashboard explains the change. Before replacing a temporary report, you can open it in another tab to review or export it, cancel, or continue. Export it before continuing. Opening another tab does not save it.

## Understand scores and coverage

Sonjoo combines applicable, measured findings into a technical website audit-health score. Search rankings require separate evidence. Rules and categories have explicit weights. Related checks share a construct to avoid duplicating a penalty. A verified blocker affects the intended public pages it reaches. A confirmed foundational blocker on the public entry limits the overall score. Optional features, diagnostics and advisory observations retain their evidence. [Scoring methodology and rule evidence](../../guides/scoring-methodology/)

Read rule and page coverage, applicability and crawl stop reasons alongside the score. See [score reliability](../../guides/reports-and-coverage/#understand-score-reliability) for what the dashboard displays when measurements are incomplete or unavailable.

Saved audits retain the original score and evidence. Numeric deltas require compatible measured scores and comparable scope. [Coverage fields and examples](../../guides/reports-and-coverage/#what-does-coverage-mean) · [Historical comparisons](../history-scheduling/#compare-audit-findings-and-score-trends)

## Distinguish crawl results from rule results

**Summary** counts distinct rules by outcome. Select **Failed rules** or **Rules with warnings** to open the corresponding results in **Issues → All checks**. One rule can produce results on many pages. **Recorded outcomes** counts these individual results. A single prioritized repair can cover several rules.

For a crawl, select a bar in **HTTP status** or **Indexability** to open **Pages** with that filter applied. HTTP groups use the first response recorded during the page crawl, including redirects. **No page crawl status** means the crawl recorded no response for that page. A separate link check may still have recorded a response such as HTTP 404. Choose **Review broken links** to see the referring pages and destinations when available.

Open **Crawler diagnostics** in the report summary to review recorded robots permissions and any simulated crawler responses. Check the sample state and skip reason before acting on a difference. [Enable and interpret response comparisons](../../cli/configuration/#compare-crawler-responses)

Page coverage relates measured pages to the crawl's attempted set, which can include queued URLs left unfetched by a deadline or abandoned host. Rule coverage counts selected rule IDs and separates scored measurements, advisory results, and results without usable measurements. A rule can produce multiple results in a crawl. The result for simulated INP retains its own evidence; it carries no score weight. A short crawl, unavailable Chromium, or a missing cross-page observation can change coverage without changing the site. Check `completionState`, stop reasons, and any limits before drawing site-wide conclusions. [Coverage fields and examples](../../guides/reports-and-coverage/#what-does-coverage-mean)

## Prioritize and investigate findings

A page that returns an HTTP error can still provide response diagnostics and links to the page that referred you there. Checks that need the intended content are not applicable to the error template. For site-wide findings such as a broken sitemap entry, compare affected targets with checked URLs. An unavailable count means the evidence cannot establish the total. A broken destination can have several referring pages.

For business identity findings, compare the recorded JSON-LD entity, identifier and value with the location and visible text. A different name on a node with the same identifier deserves review. Separate offices or organizations can legitimately publish different contact details.

Use **Classification** to separate issues, warnings and opportunities. Set the classification in a crawl profile or the audit settings. The recorded outcome and priority remain visible.

**Summary** shows up to three suggested repairs. Open **Issues → Prioritized fixes** for the full list, including actionable diagnostics. If a finding needs confirmation, the list is called **Prioritized issues**. Check the evidence for any item marked **Needs verification** before changing your site.

Search for a broken link by its destination, a path such as `/gone`, or a response code such as `404`. Search results keep their original priority numbers. Choose **Reset filters** after an empty search or **All issues** in the summary to see the full queue.

Category weights determine how much each category contributes to the score. Your repair preferences set the first level of priority. Within a level, confirmed delivery, indexing and immediate safety risks come first. A public page returning HTTP 500 and a confirmed broken internal link take precedence over missing response security headers, even when those headers affect more pages. Sonjoo can group repeated header failures on one origin under **Review server security headers**. Check each rule before changing the server or CDN configuration. The shared cause is a hypothesis.

When several pages link to the same broken destination, select **Inspect referring pages** to see the sources ten at a time. For a broken internal link, **Export issue → All broken inlinks CSV** downloads the crawl’s source and destination pairs. When a repair covers multiple rules, follow each rule to check its evidence. A sampled destination count only includes the broken targets retained in the evidence.

A verified shared destination can connect several rules. For example, a broken link and image may reference the same missing URL. Open the affected rules to review each source page. Sonjoo counts overlapping URLs once and leaves the combined point estimate empty. A repeated title can suggest a shared template. Check the source of each title before treating that hypothesis as a cause.

Some scoring issues show estimated points. The estimate describes the score change from correcting that finding while holding the other measured evidence constant. Repairs can still matter when no point estimate applies. Use **Repair priorities and classification** in a crawl profile or **Repair priorities and classification for this audit** in **New audit** to raise, lower, or hide rules in the queue. Their recorded findings remain available for investigation. [Crawl profiles](../history-scheduling/#save-crawl-profiles-for-a-site)

### Plan repairs

Open **Issues → Prioritized fixes → Impact and effort**. The table counts each repair once under the current filters. Select a count to see the repairs, then open a repair for affected pages and instructions or follow a rule ID for evidence. Critical blockers remain visible above the filtered table.

- **Impact** starts at moderate for a failure and limited for a warning. A site-wide issue or multiple affected URLs raise it one level. Access and safety blockers take priority. Review uncertain findings under **Verify first**.
- **Estimated effort** starts at small for a single title or description edit, medium for a shared fix or template review, and large for an HTTPS migration. **Unknown** means there is no reliable estimate. Choose a different band for your team or **Automatic** to undo it.

Estimates last only while this report is open. They do not change the score, queue order or saved preferences.

Select a prioritized fix and choose **Copy for writer or AI** to hand off one issue. The brief is always in English, even when the dashboard uses another language. URLs and quoted site content stay in their original form. The brief contains the rule ID, status, estimated points, suggested fix, and available per-URL issue evidence from the saved or retained report. The dashboard collects up to 100 rule and URL pairs and 64,000 characters of URL evidence. A limit notice tells you when to use the full issue export. If clipboard access fails, select the displayed text manually. In an offline HTML report, open **Developer briefs** to read the briefs included in that export.

In **Issues → All checks**, search by rule ID, name or message and filter by category or outcome. Open an issue to read the recommendation and recorded evidence. Where the report retains page evidence, expand or page through affected URLs. Aggregate reports can show only example URLs at first. The [per-rule page results](../../api/runs-and-findings/) provide drill-down for retained or saved reports. Deep links use `#finding-<rule-id>` in the dashboard, such as `#finding-core-title-present`. The [rule catalog entry for `core-title-present`](../rules/core/#core-title-present) describes the check independently of any run.

## Work with the page inventory

Open **Pages** in a saved or retained crawl report to use **Crawl Explorer**. Search across the collected inventory by URL or page metadata. Open **Filter URLs** to combine evidence such as HTTP status, indexability, discovery source, canonical state, missing metadata, and crawl depth. Select a column heading to sort, or use the page number to move directly to another part of the results.

Open **Columns** to show optional metadata, directives, link counts, response evidence, or recorded browser measurements. Drag a column edge or use its width control to resize it. Choose **Compact rows** to fit more URLs on screen. The browser remembers density, column visibility, widths and page size.

Select a URL for its captured evidence and internal links. On wide screens, you can select another row alongside the details. On narrow screens the details take the full width. Use **Back to URL list** or press Escape in the inspector to return to the selected row. Reloading the list in the same tab keeps its filters and position. **Export** shows the matching URL count across all pages.

When the audit collected [custom extraction](../ai-search-extraction/#save-extraction-rules-in-the-dashboard), enable its optional inventory column to inspect a preview or sort by the number of matched rules. Open a URL to see its recorded values and outcomes. Inventory CSV and Excel downloads include the recorded extraction evidence for the selected URLs.

A missing field was checked on a usable page and found absent. An unavailable value may reflect an unfetched URL or missing evidence. **Page inventory CSV** exports all available inventory columns in the current filtered order. **HTTP error inlinks CSV** includes final status, classification and final URL when recorded. Only 404 and 410 confirm a missing destination. [Crawl inventory API](../../api/runs-and-findings/#query-the-page-inventory)

In a sitemap-only crawl, open **Declared sitemap directories** to inspect and export a directory as JSON. Counts include all parsed declarations, even when a page was never fetched. Hosts stay separate. The 100 largest directories retain up to 1,000 sorted URLs each. Beyond three examples per directory they share a 256 KiB budget. Limited groups are labeled as samples. Check collection gaps for unreadable child sitemaps.

### Explore distributions and page evidence

Apply inventory filters before opening **Page distributions**. Tables and percentages cover all matching URLs. The scatter plot shows up to 2,000 measured pages. Select a group to inspect or export its URLs in batches of 2,000. Display bands are descriptive and have no scoring effect.

Choose **Content comparison** to see how many pages have matching text, a possible near match, unique measured text or no measurement. Break down the results by depth, path or recorded template. An unknown template stays unclassified. Exact comparison needs at least 50 graphemes of normalized text. A near match alone never establishes a canonical conflict.

Choose **Duplicate groups · canonical consistency** to count each exact group once. Percentages use the groups represented in your selection. URL counts use matching pages. The assessment considers every recorded member of each group, including those outside the filter.

Select a result, then a group to review its matching URLs. Check the HTML and HTTP Link declarations for each page. Conflicting declarations on one page differ from competing destinations across pages. A common target can be intentional. A target outside the crawl can remain unverified. **Export selection** downloads the matching evidence as JSON. For more than 2,000 URLs, export each loaded batch.

- Title, description and heading lengths use characters. Main text uses Unicode words. Band labels include the lower bound and exclude the upper bound. Flesch reading ease is limited to eligible English text.
- Image counts refer to occurrences. A page may occur in multiple alternative-text groups. Explicit presentation or hidden markup is reported separately for empty alternatives. Examples show up to three occurrences per category and page with queries hidden. Several hreflang values can also describe one page.
- Link scores are plotted against shortest observed link distance. Repeated followed links and distinct referring pages answer different questions. A missing measurement is unknown.
- Canonical states are exclusive. Another destination may be intentional. Target status comes from recorded inventory responses. Redacted queries and unobserved destinations have unknown status.

Open a URL to edit a **Search result preview** or set a **Target phrase** for that URL. Search engines can rewrite titles and descriptions. Phrase matches are editorial guidance. **CrUX · real-user p75** requires the Chrome UX Report API and the environment variable `SONJOO_CRUX_API_KEY` on the local server. Requesting field data sends the displayed address without its query or fragment and the device type to Google. Origin fallback is optional. Field data stays separate from local measurements and is cached in the tab for one hour.

In **Replay crawl**, choose a captured page and a source, then expand **Check task requirements**. Name a task and enter one requirement per line, such as `Text: Contact`, `Link: Book | /booking`, `Field: Email` or `Button: Send`. Reuse it on other pages or sources until you close replay. A missing match is inconclusive when the capture has gaps. This inspects markup without following links or submitting forms.

### Test crawl policies

In a crawl profile, open **Local robots.txt simulation**. Paste the original file or mark it unavailable. A known empty policy allows every path. Copy the original to preserve comments and custom directives, or apply a template. Compare the decisions for a URL and crawler before copying or downloading the file. The editor does not publish to your site.

**Missing-page probes** are optional. Enter up to four same-origin path prefixes for a linked crawl, one per line. Each selected prefix permits a diagnostic request to a generated path. Leave this field empty to disable the probes. A 200 response alone cannot establish a soft 404.

### Reuse a segment or view

In **Filter URLs**, combine a path or URL regular expression with inventory fields. To select a recorded extraction value, enter its name and the exact value. Each URL must pass every active filter. **Apply filters** shows how many URLs matched out of the full inventory and how many matches were measured.

Open **Saved segments and views**, name the selection and choose **Save segment**. Include columns and page size to restore a layout with the filters. This browser can store up to 50 selections per site origin. When the report records a saved profile, you can limit the selection to that profile. Avoid storing sensitive search terms on shared computers.

Segments may overlap. The same URL can count in several segments, so their totals cannot be added. Opening a report still shows the full inventory. Applying a segment leaves the recorded audit score unchanged. Exports follow the selection. **Compare → Crawl URLs** evaluates membership separately for each crawl. A URL may enter or leave a segment because its status or extracted value changed.

**Share page view** previews the saved audit, selected columns, sort order and supported filters. Free text and private filter values stay out of the link. The recipient needs access to the same dashboard and saved audit. A loopback link opened on another computer points to that computer. Opening a view leaves saved column preferences intact.

### Investigate changes and performance

- In **Page distributions**, compare recorded HTML and rendered robots tags, canonical links, titles, descriptions, internal links and external links. Missing, failed and incomplete captures are outside the comparable count. A change to links can include additions and removals together. Select a band to review examples or export the selection.
- Open **Page budgets · bytes** to set optional limits on decoded response bodies. The total includes the final document, captured frame documents and observed subresource responses, including repeats and redirect bodies. It excludes headers and cache hits with no request. A partial sum can prove an overrun but cannot establish a pass.
- **Performance, GA4 and local files → Performance lab and field data** keeps recorded browser evidence, local Lighthouse, remote PageSpeed Insights and CrUX field measurements separate. Load the filtered URLs, select up to five and choose the source. Cancelled URLs remain visible and count toward the selection total. CrUX counts addresses that differ only by query once. Inspect missing or partial observations before comparing bands.
- **Redirecting links and rules** shows observed source and destination pairs. Update links at the source where possible. Review mappings, choose a server and status and preview rules before download. Test in staging. Sonjoo never changes the server.
- Open a URL and choose **Keyphrases** for English or Persian text recorded during the crawl. Suggestions use up to 16 KiB and 2,048 words. Repeated two- and three-word phrases rank by frequency and length. **JSON-LD editor** prepares an editable draft from available evidence. Verify facts before publishing. Validation cannot guarantee a rich result.

### Review trends and optional data

Open **Score and coverage history** in a saved summary or **Affected page history** on a finding. Select a date to inspect that report. Changes require compatible measurement settings, versions and coverage. In **Compare → Compare multiple sites**, add up to four saved audits to the current report, filter by category and choose a rule cell for evidence.

For a keyword check, open **Summary → Google rank history**. Enter the keyword, location and device. Each lookup uses SerpApi quota and checks the first organic results page for the site's host. If the host is absent, its position is unknown. This browser retains the latest 200 observations per site. Use **Clear site history** to remove them.

In **Performance, GA4 and local files → URL evidence · Local files**, review backlink metrics before importing. **Manual disavow export** validates only entries you provide. A domain directive can exclude legitimate links across a domain. Review the preview carefully. No file is submitted.

Review [Google access by feature](../../api/evidence-and-exports/#google-access) and [optional measurement setup](../../api/evidence-and-exports/#optional-measurements) for provider credentials, quotas and local Lighthouse installation.

### Google Analytics 4

Use **Pages → Performance, GA4 and local files → Google Analytics 4** in a saved crawl to see which landing pages bring in organic sessions and key events. [Search Console](#google-search-console) reports clicks from Google Search. GA4 counts sessions from the Organic Search channel, so the two totals can differ.

1. Enable **Google Analytics Data API** in the project that owns your Desktop OAuth client. You can reuse the [Search Console client JSON](#connect-to-google-search-console). Choose the file under **Desktop OAuth client**, select **Authorize Google Analytics**, grant read-only access and return to **Check access**.
2. In Google Analytics, select the property and open **Admin → Property settings → Property details**. Copy the numeric **Property ID**. A stream ID can also be numeric. Use the ID from Property details, never a stream ID, measurement ID (`G-…`) or Tag Manager container ID (`GTM-…`).
3. Filter **Pages** to the URLs you want to examine. Enter the property ID and inclusive dates, then choose **Read organic landing pages**. Select a matched URL to review its audit evidence.

Sonjoo compares up to 1,000 landing rows ordered by sessions with up to 1,000 filtered URLs. Host, path and query must match. A dash means the metric is unknown. A zero is a value GA4 returned. If there are no organic landing pages, check the property, dates and Organic Search traffic in GA4 before drawing conclusions about individual pages.

**Save snapshot in this browser** keeps the response locally. **Read saved snapshot** matches it against the current selection. **Forget snapshot** removes it. These observations do not change the audit score.

### Find orphan pages

Open **Pages → Performance, GA4 and local files → Find orphan pages**. Preview the saved Search Console results and GA4 snapshot, select same-origin URLs and set a page budget. Preview does not contact Google. **Start linked crawl** starts a new saved audit and applies robots rules and crawl exclusions.

Filter the new inventory by discovery source. A landing URL can have both sources. Neither source counts as an incoming link. Check fetch status and inlinks in the inventory or export. An indexable landing page with no observed links is only an orphan candidate when link coverage is complete.

### Compare social meta tags

Open **Pages → Social meta tags** on a crawl. Filter by platform or tag status. Select a URL to inspect its evidence, or choose **Download all matching tags CSV** for the full filtered selection across pages.

Each column identifies the tag and its source. An absent X title, description or image can fall back to Open Graph. Repeated Open Graph images may be alternatives. Relative URLs show the recorded value and its resolution. The table reads saved tags without loading images. Missing means no usable value was found in the captured head. Not measured means the capture is unavailable, for example on private responses.

**Open Graph markup** checks the recorded title, type, image and URL together. A description is recommended. This summary adds no score penalty and does not test whether an image can be downloaded.

Choose **Preview & edit** beside a URL to estimate how Facebook, LinkedIn and X might crop the image and clip the text. Previews use supported images saved in this crawl and show a placeholder when none is available. Sonjoo never requests a preview image from the live site. Change a field or switch platforms to compare drafts. **Reset edits** restores the starting values. Closing the preview discards edits.

In a single-page report, expand **Open Graph markup** in **Summary** and choose **Preview & edit**. Check the title, type, image and URL. The description is recommended. Markup completeness does not confirm image reachability.

Select the groups to include in **HTML preview**, then choose **Copy HTML** or **Download HTML**. You can include page metadata, Open Graph, X Card and mobile app tags. Use one image URL per line to keep multiple Open Graph images. Replace matching tags in the page head instead of appending duplicates. Review canonical and robots settings yourself. They start blank, as do conflicting single values. Fallbacks appear in the preview only. The draft stays in this tab and the CSV always contains recorded evidence.

### Review anchor text and findings

Expand **Content, links and segment findings**. **Anchor totals** groups recorded text by assessment and counts occurrences, distinct sources, destinations and nofollow links. **Link occurrences** includes the source URL, destination, relationship, scope and discovery method. Filter by text, URL, assessment or link type. Download the matching rows as CSV.

The segment selects source pages. A destination can be outside the segment or the site. Counts cover recorded HTTP(S) anchors and any recorded JavaScript links. Earlier reports may lack external links or language evidence. Text includes image alternatives when used as labels and is limited to 200 characters. The generic-label check uses the existing English rule. Empty text is reported for all languages.

**Findings by rule** counts distinct selected URLs with each recorded warning or failure, separating advisory evidence. Aggregate reports without exact page results cannot supply these counts.

### Find internal link suggestions

Enable **Save text for content analysis** before crawling. In **Pages**, filter the inventory if needed. Under **Content, links and segment findings**, choose **Internal link suggestions**. Optionally include saved Search Console queries, then select **Find link suggestions**.

Sonjoo looks for short titles, keyphrases and selected query evidence in other indexable pages in the same selection and origin. It checks up to six words per phrase. Matches backed by saved queries rank first, followed by longer anchors. It excludes recorded links, including nofollow links. Check the passage and live page before editing. Clipped text, missing samples and incomplete link capture can hide matches or existing links.

Use **Download evidence CSV** for the ranked list. The comparison runs locally, makes no edits and does not affect scores. Narrow the selection if it exceeds 10,000 eligible pages, 20,000 query associations, 100,000 candidate comparisons or three minutes.

### Analyze content in a segment

**Phrase frequencies** counts one to five consecutive words in stored titles (300 characters), internal link labels (200 characters), body text or headings. A phrase cannot cross two headings or links. The CSV gives total occurrences and distinct source URLs. Missing input and recorded samples with zero matches are separate. Unicode word boundaries and lowercase matching can split compounds and perform poorly in languages without spaces. There is no stemming or language-specific tokenizer.

For body or heading analysis, enable **Save text for content analysis** before crawling. This adds the first 16 KiB of extracted visible body text, up to 64 headings of 256 characters each and up to 16 KiB of JSON-LD (32 entities, 24 levels) to the report for [content comparisons](../history-scheduling/#compare-content-by-url). New samples exclude hidden and ARIA-hidden subtrees. Earlier samples may include them. CSS visibility and dynamically inserted text can differ from this HTTP sample. Treat exported reports as sensitive. Deleting separate private captures leaves these report samples intact.

**Spelling and grammar** reviews the selected pages locally. Choose the visible body sample or headings, enter any words to ignore (up to 50 comma-separated words, 512 characters), and select **Review selection**. Open a source URL to check the excerpt before using a suggestion. The CSV contains excerpts, so treat it as site content.

The built-in checks look for common misspellings, repeated words and selected pronoun–verb agreement patterns. They use the primary HTML language tag for English, Persian and Portuguese. Unsupported or missing language tags and samples with no reviewable words are counted separately. Script changes can indicate mixed content, but a second language using the same script may go undetected. Zero suggestions does not guarantee correct writing. Review up to 1,000 URLs, 2 MiB of text and 5,000 suggestions at a time. Narrow the segment for larger sites. Suggestions do not affect scoring.

Under **Content, links and segment findings**, choose **Semantic similarity**. Pick a model, optionally enter a reference URL in the selection and select **Analyze selection**. Use **Cancel analysis** to stop. Open **Model and coverage** to see how text was processed. Missing samples, unsupported languages, capture limits and model truncation are reported separately.

**Word vectors** are the default. Prepare a trusted UTF-8 word2vec text file with a vocabulary-size and dimension header, lowercase words and up to 512 dimensions. Index it once and start the dashboard with the index path.

```sh
python3 scripts/index_embeddings.py model.vec model.db --languages en
SONJOO_EMBEDDINGS="$PWD/model.db" sonjoo serve
```

Declare only languages sharing the model’s vector space. Sonjoo matches the primary HTML language tag, sums matched word vectors and normalizes the result. A sample passage is chosen from the 40-word blocks closest to the page vector. The results show vocabulary coverage, language gaps, the model SHA-256 and the cosine threshold. A reference URL sorts results by similarity.

**Sentence embeddings · MiniLM** is optional. [Set up the local model and Python environment](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/sentence-embeddings.md) before starting Sonjoo. Select up to 250 English, Persian or Portuguese URLs. Sonjoo processes up to 1,008 subword tokens per page on the CPU. It never downloads a model or sends text to a service. Compare scores only within the same model and preprocessing settings.

Topics use the nearest qualifying seed in URL order. A page below the threshold starts a new topic. Focus compares each page with the normalized mean of the selected page vectors. It needs at least two usable vectors and a nonzero mean. Narrow the selection when it exceeds 64 topics, two million input words for embeddings or two million phrase occurrences. Frequency, topic and focus results are diagnostics. They do not establish duplication or affect the score.

### Review page content with an optional model

In **Pages → AI content review**, compare how selected pages answer a visitor’s question. For example, check whether a product page and a returns page give the same refund deadline. Review the quoted text for each answer. The results do not affect your audit score.

[Connect a model and review selected pages](../../ai/review-reports/#review-page-text-in-sonjoo). To run Sonjoo from an assistant instead, use [MCP](../../ai/mcp/).

### Import local URL evidence

In a saved crawl report, open **Pages → Performance, GA4 and local files → URL evidence · Local files → Import a CSV or URL list**. Enter the source and observation date, then paste data or load a UTF-8 file. Choose one absolute HTTP(S) URL per line or CSV with a `url` column and up to 32 uniquely named fields. Each import accepts up to 1,000 data rows and 1 MiB. Keep credentials and sensitive fields out of the file.

```csv
url,visits,orders
https://example.com/products,420,12
https://example.com/cart,115,8
```

**Import evidence** matches URLs against this saved inventory without contacting the site or a provider. Fragments are ignored. Exact matches take priority, followed by a unique match under the saved crawl's query settings when available. Redirects and canonical declarations do not move observations to another URL. The first match for a page wins. Review duplicate, ambiguous, invalid and unmatched inputs by row number.

Choose **Compare with** to view two imports side by side. Only matched inventory URLs join. A blank comparison cell indicates missing data. Select a result or search for a URL or value, then choose **Apply selection**. **Evidence CSV** includes all filtered rows with their source, observation date and import time. Imports stay local, leave the original audit and scores unchanged, and are deleted with the report. [Local evidence API](../../api/evidence-and-exports/#local-url-evidence)

### Google Search Console

Choose how to include search performance in **New audit** before you select **Run audit**. The default, **Without Search Console**, runs the audit without contacting Google for search data. Choose **Import CSV** for a local file or **Connect Google Search Console** to use a Google account.

Open **Search Console** in the resulting report to review clicks, impressions, click-through rate (CTR) and average position by page. Totals use matched pages only. This works for a single page or a crawl, including temporary reports. Saving a temporary report also saves its search data. The data stays separate from audit scores and report downloads. Each new audit starts without search data, even when you repeat an audit.

Filter the list by match and URL. **In both** shows URLs in the audit inventory and the Google data. An inventory match alone does not mean Sonjoo crawled the page. **Search Console only** shows Google URLs outside the audit. **No Google match** means the audit URL has no corresponding row in the selected data. Its clicks and impressions are unknown. The totals above the table still cover all matched pages.

To find a page with many impressions and few clicks, choose **Most impressions** and check its CTR. You can also sort by **Most clicks**, **Lowest CTR** or **Best position**. **View issues** opens the findings recorded for that page. **Back to Search Console** returns to the filtered results in the same order. Pages without a recorded HTTP status offer **View details** instead.

**Audit URL** starts a new single-page audit immediately, including for URLs found only in Search Console. It does not request new Google data. Save a temporary report first if you want to keep it, because starting another audit replaces it.

#### Import Pages.csv without signing in

1. In Google Search Console open **Performance → Search results**, select your date range and choose **Export → Download CSV**.
2. Unzip the download. In **New audit**, select **Import CSV** and choose **Pages.csv**. You can skip Google Cloud setup.

Use the standard English export with Top pages, Clicks, Impressions, CTR and Position. The file stays on your computer. Sonjoo accepts up to 10,000 rows and 1.5 MiB. It converts CTR percentages to ratios for comparison with connected results. Pages.csv omits the property and reporting dates, so Sonjoo records the import date and compares the file with all URLs in this audit. Keep the export period in mind when comparing results.

#### Connect to Google Search Console

Choose this option to request a period directly from Google or inspect an individual URL.

1. Enable the Search Console API in a Google Cloud project. Create a [Desktop app OAuth client](https://developers.google.com/identity/protocols/oauth2/native-app) and download the JSON file. Keep it private.
2. Open **Settings → Google Search Console → Connect to Google** and choose the JSON file. You can also connect from **New audit**. Select **Sign in with Google**. Use a browser on the computer running Sonjoo so the loopback redirect can complete.
3. Grant read-only access and return to the dashboard. In **New audit**, select **Connect Google Search Console** and choose a verified URL prefix or domain covering the audit URL. Accounts without access cannot load data.
4. Choose inclusive dates in Pacific time. Optionally select **Analyze queries and find competing pages**, then select **Run audit**. Sonjoo sends Google the property and period. It matches the returned URLs locally using the same rules as file imports.

[Search Analytics](https://developers.google.com/webmaster-tools/v1/searchanalytics) is fetched in batches of 1,000 up to 10,000 top pages, with final Web search clicks, impressions, CTR as a ratio and average position. Google can omit rows. At the limit the import may be truncated. A failed batch discards the entire request. Repeated matches are excluded from totals. **Missing** means the inventory URL has no confirmed match in these results. The summary counts all such URLs in scope and lists up to 1,000 with blank metrics. **Unmatched** means Google returned a URL outside the inventory. Use these URLs to plan further discovery. Sonjoo does not automatically crawl them.

In the report, open **Search Console → Possible keyword cannibalization**. Select a query to compare titles, clicks, impressions, CTR and average position for the selected period. Choose **Shared queries** beside a URL to see where it appears with other pages. Choose **All shared queries** to clear the filter. Check intent before merging pages. A product and a buying guide may serve different needs. Titles come from the audit and may be unavailable outside the crawl.

Query analysis uses additional Google quota for up to 10,000 rows per breakdown. Google may omit private or low-volume queries. An empty list cannot rule out competition. Saving the audit stores the queries locally. Pages.csv lacks query-to-page associations.

Open Search Console → Query analysis. Ranking opportunities starts at positions 4–15 with 100 impressions. Adjust the filters and open a matched URL to investigate. Title review compares the audited title with top queries for that page. Content gaps shows matching headings and excerpts when you enabled Save text for content analysis on an authorized crawl. Treat missing words as prompts to check intent and synonyms, especially with partial text.

For internal link ideas, choose Internal links in Query analysis. Select a query beside its destination to find other indexable pages that contain the same phrase. The highlighted text is a possible anchor. Open the source and check that following the link would help a reader. Already linked lists existing links separately, including nofollow links. This local search uses saved text and recorded links only. It shows at most 100 matching pages, skips the destination itself and never changes your site.

In CTR by position, choose a band to see queries and export the filtered JSON. Enter comma-separated brand variants to split queries by substring. For a device filter, select Include CTR by device before the audit. Site CTR divides total clicks by impressions in the same band and segment. Search keeps the baseline. Each detail excludes its own row and needs 10 impressions plus three peers with 100 impressions combined to show a gap in percentage points.

Select Compare with an earlier period before the audit to enable Query changes. Choose non-overlapping dates of equal length. Site clicks come from property totals. Open a query to see gains and losses by URL. A dash means missing data. Under Issues, sort priority fixes by clicks or impressions for the attached period. Critical blockers stay first. Expand Matched pages to inspect URLs and available queries. Each page counts once per repair.

For **URL Inspection**, open **Settings → Google Search Console**. If needed, select **Refresh properties**. Open **Inspect a URL from a saved crawl**, choose a property and a saved crawl, then paste an exact URL from its inventory. Check for private query parameters before you select **Inspect URL**. That action sends the selected property and full URL to Google. It costs one [URL Inspection request](https://developers.google.com/webmaster-tools/limits). Sonjoo does not retry automatically.

For a batch, filter **Pages** in a saved audit, then open **Performance, GA4 and local files → URL inspection**. Load your verified properties and select **Preview inspections**. Preview checks the first 100 filtered rows locally, removes duplicates and excludes URLs outside the property. Check the property and full URLs, including query parameters, before sending. Adjust **Request limit per run** and choose **Send to Google**.

Requests run one at a time. Cancel stops after the current request. **Resume inspections** continues pending URLs with a new request budget. If Google reports a quota limit, wait for the quota to reset before resuming. After reopening the report, preview again to reuse successful lookups from the same audit and property. **Download results** saves JSON with one row per URL. Retained snapshots show their original lookup time. Pending, excluded, denied, unavailable and failed lookups do not establish indexing status.

The response describes Google's recorded index data. A live page may differ. Compare the Google verdict, coverage, indexing state and Google-selected canonical with the saved crawl. The last Google crawl and the lookup time are separate timestamps. Missing fields show **Unavailable**. If Google returns no index status, Sonjoo reports that without inferring that the page is unindexed.

Each successful lookup creates a dated local snapshot. **View inspection results** opens the latest lookup in the report. Check its saved time before comparing or exporting. Refresh by requesting new data. Quota, permission and network errors leave the crawl and scores unchanged. The dashboard holds credentials in memory for this session only, with no refresh token. Choose **Disconnect and revoke access** to request revocation and clear local access. If Google cannot confirm revocation, remove the grant in your Google Account. Saved evidence remains until you delete the report.

## Explore site architecture

Open **Architecture** in a crawl report or choose **Open Site Architecture** in **Pages**. **Link distance** shows the shortest observed path from the starting URL. When link evidence is missing, the view can show **Recorded crawl depth** instead. **Link network** shows which recorded pages link to or from the URL you select. Use the zoom controls to change the view, or select **Jump to URL table** to inspect the same selection with the keyboard. Search by URL or title and narrow results by folder, depth, HTTP status, indexability, or recorded issue.

Start with **Broken link targets** to find destinations with a recorded HTTP error from either a page fetch or a recorded check of a specific internal link. The inspector shows link checks separately from page measurements. Select a destination to see the linking pages and open the relevant finding in **Issues → Prioritized fixes** when one was recorded. **Orphan candidates** have no recorded incoming links from the pages checked. A group can have internal links while no path connects it to the entry in the recorded graph. Exclusions, limits, and gaps in measurements affect which relationships Sonjoo can verify. The link score is Sonjoo’s relative measure of internal link strength within this crawl.

Choose **Crawl tree** to see how the crawler first discovered each URL. Select a URL to follow its path to page details. Entry URLs, sitemaps and imported seeds can create separate roots. A parent outside the window or a missing discovery record also leaves a separate root.

Choose **Start here** to trace followed links from a different URL in this window. This uses the visible graph locally and preserves the recorded depth. Missing paths do not prove a page is unreachable. Choose **Reset to recorded tree** to return.

**Radial crawl** shows the same hierarchy. Each ring adds one discovery step, up to four rings at once. A branch’s angle represents its share of URLs in the current selection. **This URL** counts the parent itself. Select a branch in the chart or keyboard-accessible list, then **Browse matching URLs**. Use the breadcrumbs to move back.

**Directory tree** groups URL path prefixes into virtual folders. **Force diagram** positions linked pages together. Use a saved segment alongside depth, indexability and issue filters. Missing edges can reflect filters, incomplete collection or pagination.

Choose **Sunburst** to explore the current window of up to 36 filtered URLs. Each URL contributes the same angle. Select a folder in the chart or its list, then choose **Browse matching URLs**. Use the breadcrumb or **Reset** to move back. **Export SVG** and **Export HTML** preserve the displayed scope. The standalone HTML file supports offline zoom and keyboard inspection. Expand the list to see the URLs and links in that scope. Choose **Fit map** to restore the full width after zooming. Check for sensitive addresses and filter values before sharing.

Large audits show one bounded slice at a time. Search and filters can reach the entire recorded inventory even when the map draws only part of it. Zoom changes the map view. Use pagination, filters, or a new focus to bring more URLs into view. Select a URL to see its status and recorded relationships and open the same report’s URL details. [Architecture API](../../api/runs-and-findings/#explore-site-architecture)

## Keep private captures

For authorized public content, select **Keep private page evidence** on a saved, single-origin crawl and choose a budget of 1–256 MiB. Keep live robots enforcement enabled. Staging, simulated policies and network profiles are incompatible with capture. Query-bearing URLs are excluded. Responses with Set-Cookie, WWW-Authenticate, private or no-store directives are skipped. A sensitive browser request can suppress DOM and screenshot capture for that viewport. Content can still contain secrets. Enable Chromium for viewport screenshots and rendered DOM, and mobile parity for the second viewport.

Open **Private captures** in the URL inspector to view inert text and PNGs or download individual files. Expand **Manage captures for this audit** to review the warning before deleting the entire capture set. Files stay in the local audit database until the set or audit is deleted. Ordinary report exports exclude these files. Each item is limited to 2 MiB. Budget, item and 10,000-record limits can leave gaps. Previously completed pages restored from a checkpoint may lack artifacts. Unlisted sources have no retained evidence.

**Include HTTP responses for WARC export** also records observed HTTP and Chromium GET responses within the same budget. **Export crawl WARC** writes a WARC 1.1 file. It includes decoded bodies, selected response headers, source and document provenance, and SHA-256 digests. Redirects followed without reading the body are marked truncated. Missing bodies have metadata records where space permits. WARC excludes DOM snapshots, credentials and request headers. Inspect untrusted archives offline with networking and active content disabled. Keep exported copies private and delete them separately.

**Export crawl WACZ** packages the same HTTP captures as individually compressed WARC records with a page list, timestamps, SHA-256 digests and a sorted CDX byte-range index for compatible archive viewers. It requires HTTP responses to have been retained during the original crawl.

Choose **Replay crawl** in saved audit history or Private captures to open archived pages. Select a page or follow a recorded link, then use **Back** or **All pages**. Replay prefers the desktop DOM and can find a redirect destination under its original address. The offline preview reconstructs text, links and supported raster images. When several versions were saved, use **Page source** to switch between desktop DOM, mobile DOM and original HTML. Open **Desktop screenshot** or **Mobile screenshot** to see the captured viewport. Site scripts, forms and styles are disabled. The preview uses the first 100 records per URL. Expand **Captured files and gaps** to browse the remaining records in batches of 100. The page list also includes URLs with only a saved DOM or screenshot. Missing captures never trigger a live fetch.

## Inspect a URL

Select an inventory URL, or choose **Inspect URL** beside a page under **Issues → Prioritized fixes**. The URL explorer opens with the recorded HTTP status, indexability, metadata and findings for that URL. Use **Jump to section** to go straight to response headers and redirects, headings and structured data, internal and external links, page resources, and available browser performance readings.

Each issue shows its observation and any recorded suggested fix. Expand **Technical evidence** to see more, or follow the issue’s link to its rule in the report. The back link returns to the inventory, Site Architecture, prioritized fixes, or finding that opened the explorer. An inventory link can also be reopened directly from the report's URL fragment.

The explorer reads stored evidence from the audit. A recorded zero means the observation found none. Missing, unavailable, and unmeasured values have their own labels. Headings, structured data, external links, and declared resources come from the original HTML. Browser-observed resources and lab metrics are available when the audit captured them. Large evidence lists show the retained sample or offer pagination. [URL detail API](../../api/runs-and-findings/#inspect-one-url)

## Validate a fix

After making a correction, choose **Validate fix** in the original report’s **Issues → Prioritized fixes**. The same action is available in **Issues → All checks** for prioritized repairs and diagnostic failures or warnings. In the URL explorer, use **Re-audit this URL** or open the validation control for one issue. For a temporary report, choose **Save report** first. Review the proposed scope, then choose **Start validation**.

Sonjoo rechecks the affected URLs for rules that can run independently. Rules that compare pages or rely on the internal link graph repeat the original linked crawl within its configured limits. A rule that needs wider evidence stays inconclusive when the original scope or the recheck cannot provide that evidence.

The **Validation** tab shows both observations and links to the original and new reports. A comparable warning or failure followed by a pass is **Resolved**. The same severity is **Persistent**, a failure that becomes a warning is **Improved**, and a warning that becomes a failure is **Regressed**. An issue that appears in comparable new evidence is **Newly detected**. Missing measurements, changed document identity, or incomplete required coverage can make a result **Inconclusive**.

For an original failure or warning with URL evidence, choose **Open original evidence** to go straight to that issue on the recorded page. Choose **Back to validation** to return to the comparison.

Completed validations appear in **Reports** alongside the original audit. Their scores cover the selected checks. Site trends and automatic comparisons use ordinary audits. If the run could not collect any usable evidence, **Activity** explains the inconclusive result and links back to the original audit. [Fix validation API](../../api/runs-and-findings/#validate-a-fix)

## Choose a report format

| Format | Where to get it | What it provides |
| --- | --- | --- |
| Google Sheets | **Export report → Google Sheets** | A new spreadsheet in My Drive with the same tabs as the full Excel report. |
| Excel (XLSX) | **Export report**, URL inventory **Export**, or **Export issue** | Filterable sheets with frozen headers, recorded measurements and issue evidence. A full crawl workbook includes the page inventory. |
| PDF | **Export report**, URL inventory **Export**, or **Export issue** | A client-ready executive report, printable inventory, or issue brief with recorded evidence. Requires local Chromium. |
| Client HTML | **Export report → Client HTML** or **Branded HTML** | A standalone client report with the same content and print layout as the PDF. No Chromium installation required. |
| Offline HTML | **Export report → Offline HTML**, HTTP or CLI `--format html` | A detailed technical report for offline review. |
| Markdown | Dashboard, HTTP or CLI `--format markdown` | Findings and recommendations suitable for an issue or handoff. |
| JSON | Dashboard, HTTP or CLI `--format json` | Structured categories, coverage and recorded details for automation. Includes a CLI gate result when recorded. |
| AI-readable text | Dashboard, HTTP or CLI `--format llm`; MCP can return bounded excerpts | Prioritized text for review by a person or agent. Use JSON or per-rule results when full evidence is required. |
| Console | CLI `--format console` | Terminal-oriented output. |
| Crawl CSV | **Pages → Export** or its HTTP route | The filtered page inventory, URL rows, or broken-link inlinks. |

### Send an audit to Google Sheets

1. Open a saved report or a completed temporary audit. Choose **Export report → Google Sheets**.
2. If you already connected Google Sheets in **Log analysis**, the preview opens automatically. Otherwise, enable **Google Drive API** in your Google Cloud project, choose your **Desktop app** JSON file and select **Sign in with Google**. You can reuse the Search Console client file. Sheets needs separate permission. [Connection steps](../log-import/#optional-google-sheets-export)
3. Check the site, date, tabs and row counts. The full workbook can contain page URLs, findings and custom extraction results. Page inventory may include discovered URLs that were never checked. To rename the file, edit its name and choose **Refresh preview**.
4. Choose **Create spreadsheet** to send the workbook to Google, then **Open spreadsheet**. Each export creates a new file. Existing spreadsheets stay unchanged.

The preview stays local for five minutes or until you prepare another export. If the workbook exceeds the 10 million cell limit, download Excel instead.

Need one row per scheduled crawl in an existing sheet? Use [scheduled delivery](../history-scheduling/#send-scheduled-results-to-google-sheets) instead. It uses separate authorization.

### Download a PDF or a selection

Choose **Client HTML** for an offline summary with prioritized fixes and coverage limits. For a custom copy, choose **Branded HTML**, enter the agency and client names and optionally add a PNG logo. **White label** removes Sonjoo branding. Fonts and images travel with the file.

Open the HTML in a browser and press **Ctrl+P** or **⌘P**. Choose **Save as PDF**, select A4 and turn off browser headers and footers. Enable background graphics to preserve the colors. With local Chromium, **Client PDF** and **Branded PDF** print the same HTML directly from Sonjoo.

Open **Custom summary or repair plan** and use **Insert evidence** to cite this audit. For example, `[pages: 12]` cites measured pages, `[coverage: 66.67%]` cites measured pages divided by attempted pages, and `[failed rules: 2]` counts failed rules. Insert a repair ID, its affected URL count or its current effort estimate. Single-page response times support milliseconds and seconds.

Sonjoo checks bracketed citations locally before preview and download. A contradiction shows the recorded value. An unknown repair ID, unsupported unit or uncited number needs review. Correct the text or acknowledge the warnings. Review other prose and forecasts yourself. The client report includes your notes with the citations. Remove sensitive information before exporting.

For either branded format, select at least one section. For **Rule coverage** and **Check outcomes**, choose **Chart**, **Table** or both independently. Coverage includes rules that do not apply, so its total can differ from the outcome count. The summary, scope and measurement limits stay in the report. For a branded PDF, choose **Preview PDF → Open PDF preview** and check the names, page breaks and evidence before downloading. Changes apply only to this copy.

In **URL inventory**, Excel and PDF downloads use the current search, filters and sort across the full selection, including rows on other pages. Choose Excel for the complete analysis columns or PDF for the primary page columns. **Export issue** includes recorded affected URL evidence for a non-advisory failure or warning. **Export evidence** includes recorded observations for an advisory finding, including unmeasured rows. Both label gaps or historical samples. Professional downloads exclude private configuration and redact recognizable secrets in recorded evidence. Review client-facing files before sharing. [Professional download routes](../../api/evidence-and-exports/#professional-downloads)

Exporting a file and saving to audit history are independent. A live CLI audit returns the result directly. A saved report read via `sonjoo report <audit-id> --format json` wraps it under `result`, along with audit metadata. Export an unsaved dashboard result while it remains available or choose **Save report**. Review any export before sharing because it can contain private URLs and page evidence. [CLI formats and JSON shapes](../../cli/exports/) · [History retention and comparison](../history-scheduling/)
