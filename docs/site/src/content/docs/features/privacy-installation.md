---
title: Sonjoo privacy, local data and security
description: Learn what Sonjoo stores locally, which requests leave your computer and how to control access to saved audits, exports and external services.
---

Sonjoo runs on your computer. An audit contacts the target site. Optional integrations can send selected data to other services. For downloads, system requirements and Chromium setup, see [Install Sonjoo](../../start/install/).

## Know which data stays local

| Data or operation | Where it is handled | How to control it |
| --- | --- | --- |
| [CLI update checks](../../cli/commands/#check-for-cli-updates) | Interactive audit commands can request public release metadata from GitHub once a day. Version information and timestamps stay in `release-check.json` in the Sonjoo home directory. | Run `sonjoo config updates.enabled false --global` or set `NO_UPDATE_NOTIFIER`. The desktop dashboard does not perform this check. |
| Audits and reports | The engine processes fetched pages locally. Saved audit history, comparison data, and local schedules use the SQLite history database, `audits.db`, in `SONJOO_HOME` or `~/.sonjoo` by default. | Use separate `SONJOO_HOME` directories to isolate projects or test processes. Use `sonjoo db stats --verbose` to inspect local database files. |
| Persistent history | A normal CLI or dashboard audit saves by default. The dashboard and MCP can retain the latest unsaved report temporarily. | Use `--no-save` in the CLI, turn off saving in the dashboard, or set `save: false` in HTTP or MCP. Delete a saved audit with the [authenticated local API](../http-api/#browse-evidence-reports-and-schedules). |
| Crawl artifacts and exports | Standalone crawl snapshots, explicit report files, and link check caches are separate from the saved audit entry. | Choose output paths deliberately. An explicit `--output` still writes a file with `--no-save`; no-save also does not turn off network requests or external link caching. [Export formats](../../cli/exports/) |
| [Google Search Console](../dashboard-reports/#google-search-console) | Optional read-only access stays in dashboard memory. Search Analytics sends the property and dates. URL Inspection also sends the selected full URL. | Disconnect to request revocation. Delete the saved report to remove local snapshots. Protect exported evidence CSV files. |
| [Google Analytics 4](../dashboard-reports/#google-analytics-4) | Google receives the property ID and dates. Sonjoo matches landing pages locally. | Use **Forget snapshot** to delete saved Analytics data in this browser. Disconnecting ends access separately. |
| [Speed measurements](../accessibility-performance-rendering/#choose-a-performance-source) | PageSpeed receives the full URL. CrUX omits queries and fragments. Local Lighthouse fetches resources from the site. | Review query parameters before sending URLs. **Clear cached results** clears the audit's lab cache and this tab's CrUX cache. |
| [Google Sheets](../dashboard-reports/#send-an-audit-to-google-sheets) | Manual exports upload a workbook to Drive. Scheduled delivery appends selected summary fields to an existing spreadsheet. | Review the preview or scheduled fields first. **Stop uploads** prevents further deliveries. Manage existing files and sharing in Drive. |
| [AI content review](../../ai/review-reports/#review-page-text-in-sonjoo) | Connecting retrieves model names. The browser previews stored samples locally. Running a review sends the selected text and questions to Ollama or LM Studio on this computer, or to the authorized external provider. ChatGPT registration stores a random host ID, issued client IDs and hashed account identifiers next to the database. Tokens stay in memory. | Inspect samples before each manual batch. [Automatic review](../../ai/review-reports/#review-matching-pages-in-one-crawl) requires separate approval of the provider, text scope and budget for each crawl. Sign in with ChatGPT, supply a short-lived ChatGPT plan access token in Settings, or use a separately billed provider API key. Disconnect or stop Sonjoo to clear a key entered in Settings. |
| [External SEO data](../../api/evidence-and-exports/#optional-measurements) | Majestic receives selected URLs. SerpApi receives a keyword, location and device. | Import backlink CSV files locally or skip lookups. **Clear site history** removes saved rank checks for that host in this browser. |
| Network requests | A crawl fetches the authorized site and supporting resources. Selected checks can contact additional URLs for link or site evidence. | Set crawl bounds and review rules and `[external_links]` settings before running against a sensitive network or site. |
| Shared artifacts | JSON, HTML, Markdown and AI-readable exports can capture URLs, page excerpts, and observed evidence. | Review the export before publishing an artifact or giving it to an assistant. External sharing is controlled by what you do with the file or what your MCP client sends onward. |

**Settings → Clear local database** also clears saved Analytics snapshots, keyword rankings and inventory segments in this browser, plus cached performance results in the current tab. Other browser profiles, exported files and log projects are separate.

## Use local trust boundaries

The dashboard and HTTP API bind to `127.0.0.1`. API requests require the active local token (or the dashboard's local session cookie), and server checks reject unexpected hosts, cross-origin browser calls, and framing. Keep connection files and tokens private. [API authentication](../../api/authentication/) · [Local API limits](../http-api/)

The stdio MCP process serves the client that launches it. The default destination policy permits public networks. A narrowly allowed local host can be used for an authorized fixture. Explicit browser rendering uses the same destination restrictions. Grant broader private access only when authorized. [MCP network scope](../../ai/mcp/#local-urls-and-browser-rendering)

Fetched content and report evidence come from the audited site. Treat page text, links, and embedded instructions as untrusted, especially when sharing reports with AI assistants. Report a security problem privately through the [Sonjoo security policy](https://github.com/sajaddp/sonjoo-seo-audit/security/policy).
