# Audit Studio

The Rust server owns the local session, report data and URLs. Audit Studio owns presentation. Keep report IDs, filter parameters and fragment links usable after a reload. Never put report content in a browser preference.

| Entry | Workflows to preserve | Browser coverage in tests/browser |
| --- | --- | --- |
| /, /sites | First run, portfolio, project, score trends, recent reports, monitoring | dashboard, workspace |
| /run, /activity | Single page, crawl, list, sitemap, profiles, sign-in, extraction, temporary runs, cancellation | workspace, profiles, signin, extraction |
| /history, /schedules | Search, compare, replay, delete, recurring audits, delivery | workspace, exports |
| /audits/:id, /runs/:id | Summary, coverage, priorities, all checks, evidence, validation, comparison, exports | scoring, model11, actionable, validation, exports |
| #crawl-explorer | Filters, saved segments, URL details, links, content, AI review, performance, enrichment | inventory, url-detail, extraction |
| #site-architecture, #search-console | Graphs, distributions, discovery paths, search data, analytics, URL inspection | architecture, discovery, workspace |
| /logs | Projects, imports, crawler reports, filters, backup, export | dashboard, log verification scripts |
| /tools | Campaign links, draft analysis, competitor keyword gaps | dashboard |
| /settings, /donate, /license | Appearance, languages, providers, integrations, database, support, legal | dashboard |

Language names, text and direction live in `../workbench/locales.json`. English keys are the fallback. Preserve literal user data and isolate URLs from translated copy. External processing requires explicit consent.

## Build

Use Node 24, run `npm ci`, then `npm run check && npm run build` here after editing UI sources. Commit `dist/` alongside its source. Vite generates a closed list of assets for Rust to embed. Cargo builds, release packages and installed applications require no Node runtime. Never edit generated files by hand.
