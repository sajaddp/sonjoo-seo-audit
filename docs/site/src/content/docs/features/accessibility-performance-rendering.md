---
title: Accessibility, speed, and JavaScript rendering
description: Compare raw and rendered HTML, run axe accessibility probes, check mobile parity, and interpret Chromium lab performance metrics.
---

Sonjoo runs HTML and response checks in a standard audit. Enable Chromium to observe the rendered page, browser network behavior, automated accessibility findings, and local performance measurements. Use both modes when you need to diagnose a difference between the HTML the server delivers and the page visitors see.

## Enable Chromium and choose a profile

In **New audit**, turn on **Render with Chromium** when the dashboard detects a browser. Choose **Mobile parity** for a single page, URL list or linked crawl. **Simulate interaction** requires a single page. In the CLI, check browser availability with `sonjoo self doctor` and select the browser options for the audit.

~~~sh
sonjoo self doctor
sonjoo audit 'https://example.com/' --render --mobile --no-save --format json
sonjoo audit 'https://example.com/' --render --simulate-interaction --no-save --format json
~~~

Install an available Chromium-based browser or point `SONJOO_CHROMIUM` at its executable. The CLI `--render` and `--cwv` enable the same rendering and measurement path. For the [HTTP API](../../api/reference/#start-request-options), use `measureCwv`, and set `mobile` or `simulateInteraction` as appropriate for the audit mode. A rendered linked crawl runs desktop measurements with bounded concurrency. Mobile parity can sample the crawl. Interaction simulation requires a single page.

Browser-required rules can be unmeasured when rendering is disabled, fails, or produces no usable evidence. Sonjoo retains supported HTML checks and reports browser coverage gaps. Check the [installation guide](../../start/install/) and [troubleshooting](../../resources/troubleshooting/) when a browser feature is unavailable.

For pages that populate content asynchronously, set a CSS readiness selector and an optional settling time in your [crawler configuration](../../cli/configuration/#look-up-crawler-link-and-output-settings). A linked crawl’s remaining time budget also limits browser capture. A custom profile can block selected resource types. Review blocked and failed requests and the capture state before drawing conclusions. Script errors observed with blocked resources remain visible, with unresolved attribution and no scoring vote. A modified profile does not produce comparable lab measurements.

## Compare rendered HTML and browser diagnostics

Chromium executes page scripts and captures the rendered DOM separately from the original response. Rules can detect changes to titles, descriptions, H1s, canonicals, and indexing directives, and report rendered-only text and links. Primary-content comparisons can show additions, removals, and reordering. Matching samples without an observed readiness condition leave final content unresolved. Text present in the original response does not establish how the server produced it. JavaScript-added content can be an observation without being an SEO defect. For up to ten frames, Sonjoo compares primary text samples when a captured HTML response and a readable document match by frame, navigation, URL and position. Each HTML input is limited to 64 KiB and each sample to 160 characters. The original DOM excerpt describes rendered content only. A separate `comparison` records the paired response and rendered samples. Unmatched excerpts stay rendered-only. Inaccessible frames remain unmeasured.

A rendered crawl can discover additional links from the Chromium-rendered page alongside links and canonical declarations from the fetched HTML. Use a [fixed URL list](../crawling/#choose-the-crawl-input) to inspect pages that require user actions to reveal their links. See [rendered content rules](../rules/js/), [rendered links](../rules/js/#js-rendered-links), and [canonical mismatch](../rules/js/#js-canonical-mismatch).

Mobile parity is off by default. In **New audit → Checks and collection**, enable **Mobile parity** with Chromium rendering on. For a crawl, set **Mobile attempts** (default 25) or select **All eligible pages**. You can also save this choice in a crawl profile.

```sh
sonjoo audit https://example.com/ --crawl --mobile --mobile-budget 30
sonjoo audit https://example.com/ --crawl --mobile --mobile-budget all
```

Each usable desktop render qualifies for a second render with an Android profile and the running Chromium major version. This adds time, traffic and memory use. Each viewport has its own timeout. The crawl's page, time, concurrency and memory limits still apply. Failed attempts count against the budget, even after resuming a crawl.

The report shows eligible pages, attempts, usable captures, failures and reasons for skipped pages in `coverage.mobile`. An empty or non-HTML mobile response counts as a failed attempt, even with HTTP 200. Missing mobile evidence leaves parity checks unmeasured and preserves desktop results.

The inspector reports missing mobile layout evidence as unmeasured. Use **Mobile lab diagnostics** to open a matching mobile Lighthouse or PageSpeed Insights JSON file up to 10 MiB locally. Only applicable binary viewport and target-size checks are shown. These lab diagnostics provide no field measurements or guarantee of usability.

**Mobile parity** compares desktop and emulated mobile content, titles, canonicals, structured data, and links. This can reveal a mobile rendering or template discrepancy. Other [mobile layout rules](../rules/mobile/) look at viewport declarations, likely horizontal overflow, small fonts, and interstitial patterns. The emulated run covers one browser configuration. Verify device-specific and interactive scenarios on representative devices when they matter.

## Choose a performance source

In a saved crawl, filter **Pages**, expand **Performance, Google data and local files → Performance lab and field data** and choose a source and device. **Performance overview** reads the whole selection without running tests. Chromium uses the saved profile. Other sources use recent samples in this tab only. The latest result per URL and device wins. The panel retains up to 100 recent observations and the existing 50-result lab cache. Clearing cached results removes both.

Shares use all matching URLs. Missing or failed observations, partial runs, synthetic interactions and origin fallbacks are separate from measured page bands. For CrUX, only the first matching query variant counts towards measured pages. Select a band to inspect its URLs or export JSON in batches of up to 2,000.

For individual measurements, choose **Load filtered URLs**. Choose a source, select up to five eligible URLs and choose **Measure selected URLs**. Pick a device for a new measurement. The recorded crawl retains its original profile.

| Source | Use it to answer | Requirements |
| --- | --- | --- |
| Recorded Chromium | What happened during this crawl? | Saved browser measurements. No new request. |
| Local Lighthouse | Can I reproduce the slowdown on this computer? | [Local runner](../../api/evidence-and-exports/#local-lighthouse) and a measured page on the audited public origin. No API key. |
| PageSpeed Insights | What does a Google lab run report on mobile or desktop? | `SONJOO_PSI_API_KEY`. Google receives the full measured URL, including its query. |
| CrUX | What did real visitors experience at the 75th percentile? | `SONJOO_CRUX_API_KEY`. Google receives the address without the query or fragment. |

Select a metric and a band to see the URLs behind it. Use **Show all results** to return to the full selection. For a redirect, check the final address. Blocked requests can make a local run partial. **Cancel measurements** preserves completed results and marks the remaining URLs as cancelled. **Export measurements** includes their states.

In **Pages**, select a public URL and device for CrUX. The field data covers the reporting period shown and stays in this tab’s cache for up to one hour. Missing data does not affect the audit score. CrUX groups query variants together. **Origin fallback** covers the whole origin when page data is unavailable. It is counted separately from page measurements. A missing value does not mean a fast page. [Configure the Google APIs](../../api/evidence-and-exports/#google-access) before requesting remote results.

## Automated accessibility checks

| Mode | What Sonjoo checks | How to interpret it |
| --- | --- | --- |
| Default audit | Markup signals for form labels, button names, link text, headings, landmarks, ARIA, tables, lists, frames, images, labels, and keyboard-related conventions. | Use affected elements to find likely template issues. Markup and CSS heuristics can have limited evidence. |
| Rendered audit | Bundled axe probes on the desktop DOM. Sonjoo reports grouped advisory findings about names, landmarks, keyboard behavior, tables, lists, media, frames, ARIA, language, and other issues. | Review violations, affected elements, and checks that need manual confirmation. Automated checks cover a subset of accessibility requirements. |

Use a manual keyboard and assistive-technology review to evaluate behavior that automated checks cannot establish. A Sonjoo audit does not certify WCAG conformance. See [accessibility rules](../rules/a11y/), [form labels](../rules/a11y/#a11y-form-labels), and [axe names](../rules/a11y/#a11y-axe-names).

## Performance and Core Web Vitals

| Evidence | What it measures and how to use it |
| --- | --- |
| Response and document checks | Review response time, HTML weight, DOM size, resource references, compression, caching, fonts, minification, and render-blocking hints. Some rules need a reachable asset or a browser-observed response. |
| Chromium lab metrics | Inspect LCP and CLS, plus available timing metrics such as TTFB and FCP. Find the observed largest-content element or layout-shift target when attribution is available. |
| Interaction timing | Enable **Simulate interaction** on a single page to collect timing from synthetic input. If the browser records synthetic [INP](../rules/perf/#cwv-inp), the numeric result is included as evidence with `reason: synthetic-only`, `status: not-measured`, and zero weight. INP remains unmeasured if there was no qualifying interaction. |
| Runtime resource diagnostics | Inspect asset compression and cache policy, image sizing or encoding, and advisory unused CSS or JS from the recorded browsing session. The `unusedBytes` coverage field measures source ranges in UTF-16 code units. It does not measure bytes transferred. Code reported unused in the session may still run on other routes or after later interactions. |

Sonjoo's browser timings are diagnostic lab observations. Use comparable run conditions to investigate regressions and consult field data for real-user Core Web Vitals. [Speed and loading rules](../rules/perf/) · [Scoring methodology](../../guides/scoring-methodology/) · [Web Vitals guide](https://web.dev/articles/vitals)
