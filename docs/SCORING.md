# Technical website audit-health scoring

Sonjoo scores observed technical SEO, delivery, usability, accessibility and safety in the selected audit scope. The score expresses Sonjoo’s audit priorities. Rankings, real-user performance, security certification, legal compliance, human credibility and citations in AI systems require separate evidence. [Search technical requirements](https://developers.google.com/search/docs/essentials/technical) · [WCAG 2.2](https://www.w3.org/TR/WCAG22/) · [OECD/JRC composite indicator handbook](https://doi.org/10.1787/9789264043466-en)

## Model 11, policy revision 11.1

The [rule evidence matrix](SCORING_RULE_EVIDENCE.md) defines the scoring role, prerequisite evidence and overlap policy for all 398 rules. The importance scale is 10 for critical conditions, 7 for high-impact requirements, 3 for meaningful practices and 1 for limited-impact conditions. Weight 0 preserves observations without assigning points. Verified diagnostic findings can still be urgent repairs. An unused optional feature is outside the population of its conditional checks. Arbitrary content lengths and short functional pages carry no penalty by themselves. [Descriptive titles](https://developers.google.com/search/docs/appearance/title-link) · [Structured data guidelines](https://developers.google.com/search/docs/appearance/structured-data/sd-policies)

| Category | Weight | Category | Weight |
| --- | ---: | --- | ---: |
| Core SEO | 14 | Crawlability | 14 |
| Performance | 12 | Technical SEO | 9 |
| Links | 9 | Content | 8 |
| Mobile | 7 | Accessibility | 5 |
| Structured data | 4 | JavaScript rendering | 4 |
| Security | 3 | Images | 2 |
| Redirects | 2 | Internationalization | 1 |
| URL structure | 1 | HTML validation | 1 |
| Social metadata | 1 | Legal and privacy signals | 1 |
| E-E-A-T | 1 | GEO | 1 |

The nominal weights sum to 100. E-E-A-T scores limited, observable authorship and attribution signals when the recorded evidence meets the rule’s scope. GEO scores limited crawler-facing representation when a site elects to provide that feature. The technical privacy criterion inspects authored native choices in an explicitly identified cookie dialog. An audit can observe missing or malformed signals within these narrow scopes. Trust, crawler permissions, actual consent behavior and legal obligations require further evidence. [Helpful content and E-E-A-T](https://developers.google.com/search/docs/fundamentals/creating-helpful-content) · [AI features and your website](https://developers.google.com/search/docs/appearance/ai-features) · [HTML dialog forms](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#attr-fs-method)

## How points are calculated

1. A verified pass earns 100, a limited verified defect 90, a material verified warning 50, and a verified failure 0. Binary criteria use only 0 and 100. A raw finding’s severity records the observation; a rule’s scoring projection can use a narrower verified condition. Manual review, diagnostics and advisory findings do not receive points. Unmeasured observations and unknown applicability remain unresolved.
2. Average each criterion’s measured outcomes across its applicable documents or observed origins. Related rules share one weighted criterion and use the lowest supported value once per document or origin. A page contributes once even when it contains many matching elements. Captions, for example, use the pages with verified applicable video. If only four of 100 pages have such video and all four fail, the criterion score is zero.
3. For each category, divide the sum of criterion weight × criterion score by the total measured criterion weight. Apply the same weighted average across measured categories to obtain the measured-subset quality. For illustration, a category with equally prevalent criteria scoring 90 at weight 7 and 50 at weight 3 earns 78. If that category weighs 14 and another scores 100 at weight 9, their measured quality is 86.6086956522. At presentation, the score can round to 87. The display reserves 100 for an exact 100.
4. Overall health is the minimum of measured quality and the applicable ceilings. If a fraction \(p\) of the observed intended public pages have a verified indexing or delivery blocker, the prevalence ceiling is \(100(1-p)\). A verified blocker on the intended production entry adds a ceiling of 49. Multiple blocker signals on one URL count once. The same terminal delivery outcome does not incur a second weighted penalty. A 10% blocker prevalence therefore caps the example at 90 and leaves its score unchanged. At 50% prevalence it is capped at 50, or 49 if the entry is also blocked.
5. Exact values are retained through aggregation and numeric CI gates. Estimated repair points are the difference when the scored defect is repaired, using the recorded populations, remaining correlated observations and ceilings. Estimates are available only for measured results. Rerun the audit to assess repairs that alter applicability, unblock the entry or make additional evidence observable.

### Performance

Measured FCP, LCP and CLS have relative weights of 10, 25 and 25. For the measured value, the points curve is flat at 100 through the good boundary, decreases linearly to 50 at the poor boundary, then decreases linearly to 0 at twice the poor boundary. The last anchor is a Sonjoo convention. The thresholds are 1,800 and 3,000 ms for FCP, 2,500 and 4,000 ms for LCP, and 0.10 and 0.25 for CLS. Scores retain hundredths of a point per observation. Sonjoo does not score Speed Index or a complete Total Blocking Time interval. The browser’s sampled long-task observation remains diagnostic. Static delivery checks use measured headers, transfer or document evidence within limited budgets. Proxies for a scored browser outcome use the static lane only. CDN policy, local network and rendering conditions constrain the interpretation. [First Contentful Paint](https://web.dev/articles/fcp) · [Web Vitals](https://web.dev/articles/vitals) · [Total Blocking Time](https://web.dev/articles/tbt)

### Applicability and reliability

- The production crawl entry and URLs explicitly listed for search can establish public intent. A noindex or robots directive on an unlisted non-entry page can leave intent uncertain. Intentional exclusion requires evidence of purpose, such as a noindex authentication page or staging configuration. Robots disallow can block crawler access; index membership requires separate evidence. [Block indexing with noindex](https://developers.google.com/search/docs/crawling-indexing/block-indexing) · [Robots directives](https://developers.google.com/search/docs/crawling-indexing/robots/intro)
- A deliberate static audit measures supported static criteria. Browser-only criteria are outside that measurement scope. A missing requested browser observation stays unmeasured. Measurable document overflow and accessible names require suitable captured browser evidence. Automated checks cover only parts of WCAG, and video captions remain unresolved when audible playback, cue contents or equivalent alternatives cannot be determined. [Understanding captions for prerecorded media](https://www.w3.org/WAI/WCAG22/Understanding/captions-prerecorded.html)
- A **measured** score represents the recorded scope. A **provisional** score describes its measured subset. With a fixed population the evidence bounds use 0 and 100 for unresolved observations. An unknown population, selective rule execution or incomplete crawl can require wider bounds. With a span of at least 50 points, the interfaces that show the headline use the coverage state and bounds in its place. With no valid scoring observations, the score is **unavailable**. An assessed category without applicable observations has no score.
- Coverage exposes nominal, applicable and measured weights and counts. JSON includes `overallScoreExact`, `scoreReliability`, `categoryResults[].scoreCoverage` and any `scoreCap`. A positive numeric CI gate requires a measured score; a zero threshold leaves other configured gates active.

Saved scores and evidence remain as recorded. Numeric history and comparison deltas require the same model, the same policy revision and comparable measured scope. `run.scoringPolicyRevision` identifies fresh policy-11.1 reports. Earlier model-11 data without this field remains readable in its original form.
