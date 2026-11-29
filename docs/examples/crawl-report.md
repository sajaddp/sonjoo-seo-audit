# Sonjoo SEO Audit Report

**URL:** [http://127\.0\.0\.1:18765/crawl](http://127\.0\.0\.1:18765/crawl)
**Date:** 11/29/2026, 4:31:48 AM
**Pages Audited:** 4

## Overall Score

| Score | Rating |
|-------|--------|
| **90/100** :white_check_mark: | Excellent |

> :white_check_mark: **Audit passed** (score >= 70)

## Category Breakdown

| Category | Score | Passed | Warnings | Failed | Not measured |
|----------|-------|--------|----------|--------|--------------|
| Core | 92 :white_check_mark: | 81 | 10 | 4 | 9 |
| Links | 87 :yellow_circle: | 92 | 12 | 4 | 0 |

## Rule coverage

- 398 catalog rules · 54 selected · 203 measured results · 4 advisory results · 9 not measured
- not\-applicable: 8
- not\-compared: 1

## Audit focus

- E\-E\-A\-T Signals · Not selected
- AI Search Readiness \(GEO\) · Not selected

## Fix queue

- Ordered by severity, affected URLs, then estimated score impact\.
- 1\. Localhost · Failed · 3 affected URLs · 3\.12 estimated points
- 2\. Viewport Present · Failed · 1 affected URLs · 1\.66 estimated points
- 3\. Description Present · Failed · 1 affected URLs · 1\.24 estimated points
- 4\. Canonical Present · Failed · 1 affected URLs · 0\.83 estimated points
- 5\. Broken Internal · Failed · 1 affected URLs · 0\.13 estimated points
- 6\. Favicon Present · Failed · 1 affected URLs · 0\.08 estimated points
- 7\. Description Length · Warning · 4 affected URLs · 0\.17 estimated points
- 8\. Orphan Pages · Warning · 3 affected URLs · 1\.17 estimated points
- 9\. Weak Inbound · Warning · 3 affected URLs · 0\.58 estimated points
- 10\. Title Unique · Warning · 2 affected URLs · 0\.41 estimated points
- 11\. Dead End Pages · Warning · 2 affected URLs · 0\.13 estimated points
- 12\. Internal Present · Warning · 2 affected URLs · 0\.13 estimated points
- 13\. Robots Meta · Warning · 1 affected URLs · 0\.21 estimated points
- 14\. Anchor Text · Warning · 1 affected URLs · 0\.06 estimated points
- 15\. Invalid · Warning · 1 affected URLs · 0\.06 estimated points
- 16\. Canonical Valid · Warning · 1 affected URLs · 0\.04 estimated points
- 17\. H1 Single · Warning · 1 affected URLs · 0\.04 estimated points
- 18\. Title Length · Warning · 1 affected URLs · 0\.04 estimated points

## Estimated points lost by category

- Links · 5\.39 points
- Core · 4\.72 points

## :x: Failures

Found 6 failing checks, most important first:

### core\-viewport\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;meta name="viewport"&gt; tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-localhost

- **Category:** Links
- **Status:** :x: Failed
- **Message:** Found 1 localhost/development URL reference\(s\)
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - localhostCount: `1`
  - localhostLinks: `\[\{"element":"link","href":"http://127\.0\.0\.1:18765/crawl"\}\]`
  - recommendation: `Replace localhost and development URLs with production URLs before deploying`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### core\-description\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;meta name="description"&gt; tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-canonical\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No &lt;link rel="canonical"&gt; tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-favicon\-present

- **Category:** Core
- **Status:** :x: Failed
- **Message:** No favicon link tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-broken\-internal

- **Category:** Links
- **Status:** :x: Failed
- **Message:** Found 1 broken internal link\(s\) out of 1 checked
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - totalChecked: `1`
  - totalLinks: `1`
  - brokenCount: `1`
  - brokenLinks: `\[\{"href":"http://127\.0\.0\.1:18765/gone","statusCode":404\}\]`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

## :warning: Warnings

Found 13 warnings, most important first:

### core\-title\-unique

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Duplicate title found on 2 pages
- **Affects:** 2 of 3 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy
- **Details:**
  - title: `A Practical Guide to Website SEO Auditing`
  - duplicateUrls: `\["http://127\.0\.0\.1:18765/healthy"\]`
  - duplicateCount: `1`
  - impact: `Pages that share a title compete for the same query and look identical in results`
  - recommendation: `Create unique, descriptive titles for each page \(e\.g\., "Page Topic \| Brand Name"\)`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### links\-orphan\-pages

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Only one internal link points to this page, so it is one edit away from being orphaned
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/broken, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - inboundLinkCount: `1`
  - outboundInternalLinkCount: `0`
  - pagesCrawled: `4`
  - linkedFrom: `\["http://127\.0\.0\.1:18765/crawl"\]`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### links\-weak\-inbound

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Only one dofollow internal link points at this page
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/broken, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - from: `http://127\.0\.0\.1:18765/crawl`
  - anchor: `Read guide`
  - recommendation: `Add another followed internal link from a relevant page\.`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### core\-robots\-meta

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Restrictive indexing directives found: robots: "noindex", robots: "nofollow"
- **Page:** http://127\.0\.0\.1:18765/noindex
- **Details:**
  - issues: `\["robots: \\"noindex\\"","robots: \\"nofollow\\""\]`
  - allDirectives: `\[\{"source":"meta\[name=\\"robots\\"\]","directives":\["noindex","nofollow"\]\}\]`
  - impact: `These directives may limit search visibility or prevent indexation`
  - recommendation: `Remove restrictive directives unless intentionally blocking search engines`
  - pageUrl: `http://127\.0\.0\.1:18765/noindex`

### core\-description\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Meta description is too long \(164 characters\)\. Recommended: 120\-160 characters
- **Affects:** 3 of 4 pages — http://127\.0\.0\.1:18765/crawl, http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - length: `164`
  - minLength: `120`
  - maxLength: `160`
  - description: `Learn how to audit a website with practical technical checks, clear evidence, accessible content,\.\.\.`
  - pageUrl: `http://127\.0\.0\.1:18765/crawl`

### links\-dead\-end\-pages

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Page is a dead\-end with no outgoing internal links
- **Affects:** 2 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - internalLinkCount: `0`
  - recommendation: `Add navigation links, related content links, or breadcrumbs`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### links\-internal\-present

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** No internal links found on this page
- **Affects:** 2 of 4 pages — http://127\.0\.0\.1:18765/healthy, http://127\.0\.0\.1:18765/noindex
- **Details:**
  - internalLinkCount: `0`
  - selfLinks: `0`
  - suggestion: `Add internal links to improve site navigation and help search engines crawl your site`
  - pageUrl: `http://127\.0\.0\.1:18765/healthy`

### core\-canonical\-valid

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** No &lt;link rel="canonical"&gt; tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-description\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** No &lt;meta name="description"&gt; tag found in the document
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - found: `false`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-h1\-single

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Multiple &lt;h1&gt; tags found \(2\)\. Best practice is to have only one &lt;h1&gt; per page
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - count: `2`
  - texts: `\["First","Second"\]`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### core\-title\-length

- **Category:** Core
- **Status:** :warning: Warning
- **Message:** Title is too short \(1 characters\)\. Recommended: 30\-60 characters
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - length: `1`
  - minLength: `30`
  - maxLength: `60`
  - title: `x`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-anchor\-text

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Found 1 link\(s\) with non\-descriptive anchor text \(100\.0% of all links\)
- **Page:** http://127\.0\.0\.1:18765/broken
- **Details:**
  - issueCount: `1`
  - totalLinks: `1`
  - issues: `\[\{"href":"http://127\.0\.0\.1:18765/gone","text":"click here","issue":"Non\-descriptive anchor text"\}\]`
  - suggestion: `Use descriptive anchor text that tells users and search engines what the linked page is about`
  - pageUrl: `http://127\.0\.0\.1:18765/broken`

### links\-invalid

- **Category:** Links
- **Status:** :warning: Warning
- **Message:** Found 1 invalid link\(s\): 1 javascript: link\(s\)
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
| Total Checks | 192 |
| :white_check_mark: Passed | 173 |
| :warning: Warnings | 13 |
| :x: Failures | 6 |

---

*Generated by Sonjoo.*