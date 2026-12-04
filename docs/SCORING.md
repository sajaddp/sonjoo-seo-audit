# Technical website audit-health scoring

## Model 11

Sonjoo scores measured conditions in the selected audit scope. The score reflects product priorities for technical SEO, delivery, security, accessibility, and usability. Search rankings, field performance, security certification, and legal compliance each require separate evidence. [Search technical requirements](https://developers.google.com/search/docs/essentials/technical) · [WCAG 2.2](https://www.w3.org/TR/WCAG22/) · [OWASP HTTP headers guidance](https://cheatsheetseries.owasp.org/cheatsheets/HTTP_Headers_Cheat_Sheet.html)

The [rule evidence matrix](SCORING_RULE_EVIDENCE.md) documents all 398 rules across 20 categories. Positive rule weights use four importance levels. An 8 marks a fundamental or high-impact condition, 4 an important technical requirement, 2 a meaningful recommended practice, and 1 a limited optimization. Rules with weight 0 provide diagnostic or advisory evidence. E-E-A-T and GEO are evidence-only. A missing optional feature is outside the scope of its conditional checks. For example, an absent optional structured-data declaration supplies no points and incurs no penalty. Short functional content, arbitrary text lengths, and raw word counts do not affect the score. [Descriptive titles](https://developers.google.com/search/docs/appearance/title-link) · [Structured data guidelines](https://developers.google.com/search/docs/appearance/structured-data/sd-policies)

## Weights and aggregation

| Category | Weight | Category | Weight |
| --- | ---: | --- | ---: |
| Core SEO | 14 | Technical SEO | 8 |
| Performance | 9 | Links | 9 |
| Images | 5 | Security | 8 |
| Crawlability | 12 | Structured data | 4 |
| Accessibility | 6 | Content | 7 |
| Social metadata | 2 | URL structure | 2 |
| Mobile | 4 | Internationalization | 3 |
| Legal and privacy signals | 1 | JavaScript rendering | 3 |
| Redirects | 2 | HTML validation | 1 |
| E-E-A-T | 0 | GEO | 0 |

The nominal weights sum to 100. Legal and privacy signals currently provide diagnostic evidence. The category can contribute only when it has a defensible measured criterion. A category without applicable measurements does not receive a score.

1. A measured pass earns 100, a warning 50, and a failure 0. Unmeasured, inapplicable, diagnostic, and advisory observations receive no numeric value.
2. Average each criterion’s measured outcomes across its applicable pages. Related rules share one criterion and use the weakest supported outcome once per page. For site-wide criteria, repeated observations of the same policy contribute once. The category is the weighted mean of these criterion averages. Repeating pages cannot increase a page-based criterion’s category weight at the expense of a site-wide check.
3. The overall measured health is the weighted mean of the applicable category scores. The calculation uses full precision through aggregation and gate evaluation. Presentation can round the result.
4. The overall score accounts for the prevalence of verified blockers on pages with established public intent. The measured health is multiplied by the share of observed intended public pages without a verified blocker. If a foundational blocker is confirmed on the intended production entry, 49 is the maximum score. The prevalence factor and threshold use the same eligibility evidence. The ceiling limits the adjusted score, and the underlying access condition carries no separate weighted criterion penalty.

These weights express audit priorities. They can support meaningful comparisons when the scope, measurements, and scoring model are compatible. Individual estimated points describe the recoverable marginal change under the other captured evidence and the same scope. An access repair can enable new measurements, so repeat the audit to assess its effect. [OECD/JRC composite indicator handbook](https://doi.org/10.1787/9789264043466-en)

## Applicability and score reliability

- A production crawl entry and URLs deliberately listed for search can establish public intent. A noindex or robots directive on an unlisted non-entry page can leave intent uncertain. A deliberate exclusion requires evidence of its purpose, such as a noindex authentication page or staging configuration. A robots restriction establishes a crawler access condition. Search index membership requires separate evidence. [Block indexing with noindex](https://developers.google.com/search/docs/crawling-indexing/block-indexing) · [Robots directives](https://developers.google.com/search/docs/crawling-indexing/robots/intro)
- A deliberately static audit measures supported static criteria. Browser-only criteria are outside that measurement scope. A missing requested browser observation stays unmeasured. Measured local LCP and CLS describe loading and layout stability in the lab. They do not establish real-user Core Web Vitals. [Web Vitals](https://web.dev/articles/vitals)
- A measured score describes its audit scope. **Provisional scores** summarize the measured subset of an incomplete audit. Evidence bounds show how unmeasured evidence can affect the result under the scoring policy. Selectively omitting scoring checks cannot establish a verified headline score. With no scoring observations, the score is **unavailable**.
- Read coverage alongside the result. A provisional or unavailable score cannot meet a required numeric CI threshold. Full precision is retained for the threshold, so a rounded display value can differ from the value evaluated by the gate. Rule and coverage gates evaluate their own evidence.

Saved reports keep their original scores, model versions, findings, and evidence. Numeric deltas require the same scoring method and comparable measured scope. A model 10 score and a model 11 score describe different constructs.
