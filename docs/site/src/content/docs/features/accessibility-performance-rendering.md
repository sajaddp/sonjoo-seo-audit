---
title: Accessibility, performance, and JavaScript rendering
description: Compare raw and rendered HTML, run axe accessibility probes, check mobile parity, and interpret Chromium lab performance metrics.
---

Sonjoo runs HTML and response checks in a standard audit. Enable Chromium to observe the rendered page, browser network behavior, automated accessibility findings, and local performance measurements. Use both modes when you need to diagnose a difference between the HTML the server delivers and the page visitors see.

## Enable Chromium and choose a profile

In **New audit**, turn on **Render with Chromium** when the dashboard detects a browser. For a rendered single-page audit, **Checks and collection** also offers **Mobile parity** and **Simulate interaction**. In the CLI, check browser availability with `sonjoo self doctor` and select the browser options for the audit.

~~~sh
sonjoo self doctor
sonjoo audit 'https://example.com/' --render --mobile --no-save --format json
sonjoo audit 'https://example.com/' --render --simulate-interaction --no-save --format json
~~~

Install an available Chromium-based browser or point `SONJOO_CHROMIUM` at its executable. The CLI `--render` and `--cwv` enable the same rendering and measurement path. For the [HTTP API](../../api/reference/#start-request-options), use `measureCwv`, and set `mobile` or `simulateInteraction` for the optional single-page measurements. A rendered linked crawl runs desktop measurements with bounded concurrency; mobile parity and interaction simulation are single-page features.

Browser-required rules can be unmeasured when rendering is disabled, fails, or produces no usable evidence. Sonjoo retains supported HTML checks and reports browser coverage gaps. Check the [installation guide](../../start/install/) and [troubleshooting](../../resources/troubleshooting/) when a browser feature is unavailable.

## Compare rendered HTML and browser diagnostics

Chromium executes page scripts and captures the rendered DOM separately from the original response. Rules can detect changes to titles, descriptions, H1s, canonicals, and indexing directives, and report rendered-only text and links. Browser diagnostics can reveal console errors, failed requests, and resource redirects. Several baseline JavaScript checks, such as evidence of server-side rendering, blocked resources, document.write, and obsolete AJAX-crawling declarations, can run without Chromium.

A rendered crawl adds browser evidence to the fetched pages. Linked-crawl discovery still follows links and canonical declarations from the fetched HTML. Use a [fixed URL list](../crawling/#choose-the-crawl-input) to include pages that are only reachable through client-side navigation. See [rendered content rules](../rules/js/), [rendered links](../rules/js/#js-rendered-links), and [canonical mismatch](../rules/js/#js-canonical-mismatch).

**Mobile parity** compares desktop and emulated mobile content, titles, canonicals, structured data, and links. This can reveal a mobile rendering or template discrepancy. Other [mobile layout rules](../rules/mobile/) look at viewport declarations, likely horizontal overflow, small fonts, and interstitial patterns. The emulated run covers one browser configuration. Verify device-specific and interactive scenarios on representative devices when they matter.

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

Sonjoo's browser measurements are local lab observations. Use comparable run conditions to investigate regressions, and consult separate field data for real-user Core Web Vitals. See [speed and loading rules](../rules/perf/), [LCP resource hints](../rules/perf/#perf-lcp-hints), and [web.dev's Web Vitals guide](https://web.dev/articles/vitals).
