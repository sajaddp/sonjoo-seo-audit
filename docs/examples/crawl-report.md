# Sonjoo SEO Audit Report

**URL:** [http://127\.0\.0\.1:18765/crawl](http://127\.0\.0\.1:18765/crawl)
**Date:** 12/27/2026, 6:16:20 PM
**Scoring model:** 11
**Pages Audited:** 4

## Overall Score

Insufficient evidence for a final score. The lower bound is the lowest score consistent with the evidence. A provisional estimate covers only measured checks. See rule coverage for missing measurements. Pages of unknown applicability: 1.

**Conservative lower bound:** 0.00 / 100

**Provisional audit score:** 85/100 (measured-subset estimate)

## Category Breakdown

| Category | Score | Passed | Warnings | Failed | Not measured |
|----------|-------|--------|----------|--------|--------------|
| Core | 96/100 (provisional) | 73 | 9 | 3 | 1 |
| Links | 77/100 (provisional) | 80 | 8 | 4 | 5 |
| Mobile | 75/100 (provisional) | 0 | 0 | 0 | 0 |

## Recorded outcomes

- Scored checks: 59 passed, 2 warnings, 6 failures
- Diagnostic checks: 94 passed, 15 warnings, 1 failures
- Advisory observations: 8
- Unavailable measurements: 6
- Outside scoring scope: 25
- Counts show recorded finding severity\. Scoring uses the evidence verified for each criterion\.

## Score reliability

- Provisional\. Unresolved measurements may change the final result\.
- Coverage is limited to the recorded crawl\.
- Insufficient evidence\. The available evidence cannot support an overall headline score\.
- Possible range: 0\.00–100\.00 / 100\.
- Available measurements cannot establish a useful positive lower bound\.
- Measured pages: 3
- Pages with unknown applicability: 1
- Measured category weight: 30
- Applicable category weight: 30
- Nominal category weight: 100

## Score coverage by category

- Core · category weight 14 · measured 24 of 24 applicable criterion weight \(24 nominal\) · bounds 0\.00–100\.00 / 100
- Links · category weight 9 · measured 25 of 28 applicable criterion weight \(31 nominal\) · bounds 0\.00–100\.00 / 100
- Mobile · category weight 7 · measured 3 of 3 applicable criterion weight \(26 nominal\) · bounds 0\.00–100\.00 / 100

## URL discovery coverage

- XML sitemaps: 1 eligible, 1 measured, 0 unmeasured

## Rule coverage

- 402 catalog rules · 54 selected · 67 measured results · 1 advisory results · 6 not measured
- 110 diagnostic results
- 32 not applicable
- 0 unknown applicability
- could\-not\-verify: 1
- disabled: 4
- not\-compared: 1

## Audit focus

- E\-E\-A\-T Evidence · Not selected
- AI Search Evidence \(GEO\) · Not selected

## Fix queue

- Your preferences come first, then verified access, delivery and safety issues\. Severity, evidence and affected URLs break ties\. Estimated points refer to scored checks\.
- 1\. Broken Internal · 1 failed · 1 affected URLs · Scored
- 2\. Localhost · 3 failed · 3 affected URLs · Scored
- 3\. Description Present · 1 failed · 1 affected URLs · Scored
- 4\. Viewport Present · 1 failed · 1 affected URLs · Scored
- 5\. Weak Inbound · 3 with warnings · 3 affected URLs · Diagnostic
- 6\. Title Unique · 2 with warnings · 2 affected URLs · Scored · Hypothesis · The repeated title may come from a shared template\. Check the title source on each page before changing it\.
- 7\. Dead End Pages · 2 with warnings · 2 affected URLs · Diagnostic
- 8\. Internal Present · 2 with warnings · 2 affected URLs · Diagnostic
- 9\. Invalid · 1 with warnings · 1 affected URLs · Diagnostic

## Estimated points lost by category


## :x: Failures

Found 6 failing checks, most important first:

### links\-localhost

- **Category:** Links
- **Status:** :x: Failed
- **Message:** Found 1 localhost/development URL reference\(s\)
- **Scoring role:** Scored
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - localhostCount: `1`
  - localhostLinks: `\[\{"element":"link","href":"http://127\.0\.0\.1:18765/crawl"\}\]`
  - recommendation: `Replace localhost and development URLs with production URLs before deploying`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### core\-canonical\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;link rel="canonical"&gt; tag found in the document
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-description\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;meta name="description"&gt; tag found in the document
- **Scoring role:** Scored
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-favicon\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No favicon link tag found in the document
- **Scoring role:** Outside scoring scope
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-viewport\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;meta name="viewport"&gt; tag found in the document
- **Scoring role:** Scored
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-broken\-internal

- **Category:** Links
- **Status:** :x: Failed
- **Message:** Found 1 broken internal link\(s\) out of 1 checked
- **Scoring role:** Scored
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - totalChecked: `1`
  - totalLinks: `1`
  - destinationSamples: `\[\{"href":"http://127\.0\.0\.1:18765/gone","statusCode":404,"finalUrl":"http://127\.0\.0\.1:18765/gone",\.\.\.`
  - sourceUrl: `http://127\.0\.0\.1:18765/broken`
  - brokenCount: `1`
  - brokenLinks: `\[\{"href":"http://127\.0\.0\.1:18765/gone","statusCode":404,"finalUrl":"http://127\.0\.0\.1:18765/gone"\}\]`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

## :warning: Warnings

Found 10 warnings, most important first:

### core\-description\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Meta description is too long \(164 characters\)\. Recommended: 120\-160 characters
- **Scoring role:** Diagnostic
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - length: `164`
  - minLength: `120`
  - maxLength: `160`
  - description: `Learn how to audit a website with practical technical checks, clear evidence, accessible content,\.\.\.`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### links\-weak\-inbound

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Only one dofollow internal link points at this page
- **Scoring role:** Diagnostic
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/broken, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - from: `http://127\.0\.0\.1:18765/crawl`
  - anchor: `Read guide`
  - recommendation: `Add another followed internal link from a relevant page\.`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### core\-title\-unique

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Duplicate title found on 2 pages
- **Scoring role:** Scored
- **Affects:** 2 of 3 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy
- **Details:**
  - title: `A Practical Guide to Website SEO Auditing`
  - duplicateUrls: `\["http://127\.0\.0\.1:18765/healthy"\]`
  - duplicateCount: `1`
  - impact: `Pages that share a title compete for the same query and look identical in results`
  - recommendation: `Create unique, descriptive titles for each page \(e\.g\., "Page Topic \| Brand Name"\)`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### links\-dead\-end\-pages

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Page is a dead\-end with no outgoing internal links
- **Scoring role:** Diagnostic
- **Affects:** 2 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - internalLinkCount: `0`
  - recommendation: `Add navigation links, related content links, or breadcrumbs`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### links\-internal\-present

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** No internal links found on this page
- **Scoring role:** Diagnostic
- **Affects:** 2 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - internalLinkCount: `0`
  - selfLinks: `0`
  - suggestion: `Add internal links to improve site navigation and help search engines crawl your site`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### core\-description\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** No &lt;meta name="description"&gt; tag found in the document
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-h1\-single

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Multiple &lt;h1&gt; tags found \(2\)\. Best practice is to have only one &lt;h1&gt; per page
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - count: `2`
  - texts: `\["First","Second"\]`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-robots\-meta

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Restrictive indexing directives found: robots: "noindex", robots: "nofollow"
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/noindex
- **Details:**
  - issues: `\["robots: \\"noindex\\"","robots: \\"nofollow\\""\]`
  - allDirectives: `\[\{"source":"meta\[name=\\"robots\\"\]","directives":\["noindex","nofollow"\]\}\]`
  - impact: `These directives may limit search visibility or prevent indexation`
  - recommendation: `Remove restrictive directives unless intentionally blocking search engines`
  - pageUrl: `http://127\.0\.0\.1:18765/noindex`

### core\-title\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Title is too short \(1 characters\)\. Recommended: 30\-60 characters
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - length: `1`
  - minLength: `30`
  - maxLength: `60`
  - title: `x`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-invalid

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Found 1 invalid link\(s\): 1 javascript: link\(s\)
- **Scoring role:** Diagnostic
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - invalidCount: `1`
  - byReason: `\{"javascript":1\}`
  - invalidLinks: `\[\{"href":"javascript:void\(0\)","reason":"javascript","text":"bad"\}\]`
  - recommendation: `Replace javascript: links with buttons, fix malformed URLs, add proper hrefs to empty links`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

## Link Score

Internal link strength of the 4 crawled pages, 0 to 100. A metric: it changes no score.

**Best linked**

| Page | Link Score |
|------|-----------:|
| http://127\.0\.0\.1:18765/broken | 100.0 |
| http://127\.0\.0\.1:18765/healthy | 100.0 |
| http://127\.0\.0\.1:18765/noindex | 100.0 |
| http://127\.0\.0\.1:18765/crawl | 87.2 |

## Summary

| Metric | Count |
|--------|-------|
| Measured checks | 177 |
| :white_check_mark: Passed | 153 |
| :warning: Warnings | 17 |
| :x: Failures | 7 |

---

*Generated by Sonjoo.*