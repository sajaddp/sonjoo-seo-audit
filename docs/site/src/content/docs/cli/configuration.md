---
title: Configure Sonjoo CLI audits
description: Create and validate sonjoo.toml, resolve configuration precedence, and control crawl scope, rule gates, and report output.
---

Use `sonjoo.toml` for settings you want to share and review with the project. Run `sonjoo config show` from the same working directory as your audit to see the effective configuration.

Start with the [audit flags](../commands/#audit) for a single run. For recurring checks, [create a project file](#create-and-validate-a-project-configuration) and review the [crawl limits](#look-up-crawler-link-and-output-settings). See [saved crawls](../commands/#crawl-and-analyze), [report comparisons](../commands/#report-and-compare) or [local server diagnostics](../commands/#serve-mcp-and-diagnostics) for the corresponding commands.

## How does Sonjoo choose a configuration?

For CLI commands that load configuration, later sources override earlier ones.

1. Built-in defaults.
2. User settings at `$SONJOO_HOME/settings.json`, or `~/.sonjoo/settings.json` by default. Sonjoo resolves that default from `HOME`, then `USERPROFILE`.
3. The nearest `sonjoo.toml` found upward from the working directory, stopping at `HOME` if reached, or the file explicitly supplied with `--config`.
4. Working-directory overrides at `.sonjoo/settings.json`.
5. Supported command-line flags for the current invocation.

Use `SONJOO_HOME` to isolate user settings, saved audit history, cache, and dashboard runtime state. An explicitly named TOML file changes step 3. Working-directory overrides and supported flags still take precedence. The local dashboard and HTTP API use built-in project settings and the run options you submit. The CLI and MCP can load project files.

## Create and validate a project configuration

Run `sonjoo init --yes` in a new project or write a configuration in an empty directory. This example limits newly discovered crawl URLs to paths under `/docs/` and requires the title rule in CI. Start the crawl at `/docs/` to include only that section from the first page.

<!-- docs-test:configuration -->
~~~sh
cat > sonjoo.toml <<'TOML'
[project]
name = "Documentation checks"

[crawler]
max_pages = 25
concurrency = 2
timeout_ms = 10000
include = ["/docs/**"]
respect_robots = true

[rules.override]
core-title-present = { fail_ci = true }

[output]
format = "json"
path = "reports/audit.json"
save = false

[ci]
fail_under = 75
min_coverage = 90
TOML

sonjoo config validate --json --config ./sonjoo.toml
sonjoo config show --json --config ./sonjoo.toml
~~~

Change the include pattern to match the URL paths you want to inspect. `timeout_ms` is in milliseconds and `max_duration_s` is in seconds. The `ci` initialization preset disables robots compliance and external link checks, so review the generated crawler settings before targeting a live site. The example above explicitly keeps robots compliance enabled.

## Set user or project overrides

Use `--local` for the working directory or `--global` for settings in the Sonjoo home directory.

~~~sh
sonjoo config crawler.concurrency 2 --local
sonjoo config show --json
~~~

To diagnose an unexpected setting, check your working directory, the selected TOML file, the local JSON overrides, and the command flags. See [CI gates](../../guides/ci-gates/) to choose thresholds and [exports](../exports/) for format and path precedence.

## Look up crawler, link and output settings

Run `sonjoo config show --json` from an empty project with an empty `SONJOO_HOME` to inspect the installed binary's defaults. Run `sonjoo config validate --config ./sonjoo.toml` to validate the effective settings with your project and local overrides.

| Setting | Built-in value | What it controls |
| --- | --- | --- |
| `project.name`, `project.domains` | Empty | Optional project label and domain list. Use `crawler.include` and `crawler.exclude` to constrain discovery. |
| `crawler.max_pages` | `50` | Positive linked-page budget. Use `--max-pages` to override it for an individual CLI run. Check `extras.crawl.diagnostics` for actual coverage and the stop reason. |
| `crawler.memory_budget_bytes` | Automatic | Optional per-run maximum in whole bytes, at least 512 MiB and within the platform address range. Includes 256 MiB for infrastructure. Sonjoo adjusts admission to available memory across concurrent work. Set `SONJOO_PROCESS_MEMORY_BYTES` before launch to cap shared reservations in the process. Allow additional RAM for the browser and operating system. |
| `crawler.max_depth` | Unset | Optional link-following limit, from 0 to 10,000. Applies to linked crawls. The page budget still applies. |
| `crawler.concurrency`, `crawler.per_host_concurrency` | `3`, `2` | Global and per-host crawl concurrency limits. Accepted ranges are 1–20 and 1–5. |
| `crawler.delay_ms`, `crawler.per_host_delay_ms` | `100`, `200` | Global and per-host crawl pacing in milliseconds. Each accepts 0–60,000. |
| `crawler.timeout_ms` | `30000` | Request timeout in milliseconds. TOML accepts 1,000–300,000. The `audit --timeout` flag accepts 1,000–120,000. |
| `crawler.max_duration_s` | `0` | Enables a collection time budget when positive for `audit --crawl` or `crawl`. Set whole seconds up to 86,400. `0` leaves the CLI crawl unbounded by time. MCP applies its own fallback. |
| `crawler.discover_sitemaps` | `true` | Queue eligible XML sitemap URLs in linked crawls. Override with `--discover-sitemaps` or `--no-discover-sitemaps`. |
| `crawler.render` | `true` | Request Chromium rendering and browser evidence. Override with `--render` or `--no-render`. |
| `crawler.exclude_link_selectors` | Empty list | [Skip specific link occurrences](../../features/crawling/#exclude-individual-links) by CSS selector. |
| `crawler.check_slash_variants` | `false` | [Compare paths with and without a trailing slash](../../features/technical-seo/#compare-trailing-slash-variants). |
| `crawler.compare_crawler_responses` | `false` | [Compare browser and crawler responses](#compare-crawler-responses) on up to two eligible pages of one public origin. |
| `crawler.max_retry_after_ms` | `120000` | Maximum accepted `Retry-After` wait for the crawl, in milliseconds. Accepted range is 0–600,000. |
| `crawler.include`, `crawler.exclude` | Empty lists | Match newly discovered paths. An exclusion wins when both match. |
| `crawler.allow_query_params`, `crawler.drop_query_prefixes` | Empty allowlist, tracking prefixes `utm_`, `gclid`, `fbclid`, `mc_`, `_ga` | Choose which query parameters are retained during crawl URL normalization. An explicit allowlist takes precedence. |
| `crawler.respect_robots`, `crawler.respect_crawl_delay`, `crawler.user_agent` | `true`, `true`, empty string | Respect site directives and use Sonjoo's default crawler identity unless you supply one. |
| `external_links.enabled`, `external_links.cache_ttl_days` | `true`, `7` | Enable external link verification and set its cache lifetime. The TTL accepts 0–365 days. |
| `external_links.timeout_ms`, `external_links.concurrency` | `10000`, `5` | External-link probe timeout (1,000–60,000 ms) and concurrency (1–20). |
| `output.format`, `output.path`, `output.save` | `console`, empty path, `true` | Choose output type, optional path, and history persistence. See [export precedence](../exports/#write-an-html-report). |
| `ci.fail_under`, `ci.min_coverage` | `0`, `0` | Set optional CLI score and measured crawl coverage thresholds. Each accepts 0–100. |

See [crawl path and query rules](../../features/crawling/#control-link-discovery-and-url-scope) for examples.

### Compare crawler responses

Enable the diagnostic for a project with `sonjoo config crawler.compare_crawler_responses true --local`, or set `compare_crawler_responses = true` under `[crawler]` in TOML. Run `sonjoo audit 'https://example.com/' --format json` on a site you are authorized to audit. Open **Crawler diagnostics** in the Dashboard report or read `extras.crawlerResponseComparison` in the full JSON report, including API downloads. MCP’s `get_audit` includes the diagnostic evidence in its text report.

To limit the comparison to specific agents, set `comparison_agents = ["Googlebot", "Applebot"]` under `[crawler]`. An empty list selects all registered profiles. A simulated robots policy disables extra requests. A redirect with `Retry-After` stops further probes on that host. When the crawl exhausts retries or abandons a host, it also skips further slash checks.

Sonjoo sends the same basic HTTP request using browser, Googlebot, Bingbot, OAI-SearchBot, GPTBot, ClaudeBot, PerplexityBot, and Applebot User-Agent values. Bingbot and ClaudeBot are labeled product-token simulations. Bing publishes a header template with a changing browser version, and Anthropic publishes the crawler token. Sonjoo samples up to two successfully collected URLs on one public origin, follows at most two same-origin redirects per request, and stops probing an origin after a rate limit is observed. Requests are sequential, with an overall ceiling of 24 requests and 12 seconds, a per-request timeout of up to three seconds, and a 512 KiB body limit. Probes honor crawl scope and the remaining audit budget. They skip disallowed URLs, unavailable robots policies, and applicable crawl delays. Staging audits skip response comparison, and probes reject private destinations even when the audit allows them. [Bing User-Agent format](https://blogs.bing.com/webmaster/2022/4/Announcing-user-agent-change-for-Bing-crawler-bingbot/) · [Anthropic crawler tokens](https://privacy.claude.com/en/articles/8896518-does-anthropic-crawl-data-from-the-web-and-how-can-site-owners-block-the-crawler)

Observed statuses and selected headers remain available when a body could not be collected. The report distinguishes complete, partial, and unmeasured samples. Complete redirect paths are compared before credentials, queries, and fragments are removed from display evidence. Challenge signals distinguish shared, browser-only, crawler-only and inconclusive observations. Sonjoo does not solve challenges. For complete HTML samples without redirect chains, including empty samples, it filters common timestamps and rotating banners and shows up to five added or removed primary-text blocks per direction. Similarity remains unmeasured if there is too little text. Differences can arise from personalization, transient failures, or other delivery variations. These requests simulate a User-Agent and do not authenticate crawler identity or establish cloaking.

If a simulated crawler gets an unexpected error, challenge, or rate limit, review the server or CDN logs for the sampled URL before changing access rules. If the HTTP path or text differs, check whether User-Agent routing or content variation explains it. These observations are diagnostic and carry no scoring weight.

The separate `extras.robotsDiagnostics` section explains observed access decisions, relevant source lines, possible token misspellings, and extension handling. For Googlebot, Googlebot-Image and Storebot-Google, compare the site root with the audited URL. A wildcard group can apply when the crawler has no matching group. An unavailable file gives no observed decision. Review a proposed token correction against provider documentation. A robots permission does not establish that a crawler actually fetched or indexed a page. [RFC 9309](https://www.rfc-editor.org/rfc/rfc9309.html) · [Google robots.txt interpretation](https://developers.google.com/search/docs/crawling-indexing/robots/robots_txt) · [OpenAI crawler identities](https://platform.openai.com/docs/bots)

### Configure Chromium capture

For a custom Chromium capture, configure only the controls you need. Omitting `crawler.rendering` keeps the standard profile.

~~~toml
[crawler.rendering]
timeout_ms = 10000
ready_selector = "main[data-loaded]"
settle_ms = 200
block_resources = ["media"]
~~~

`timeout_ms` accepts 1,000–300,000 ms and cannot extend the existing rendering deadline. `ready_selector` waits for a CSS selector to match. `settle_ms` accepts 0–5,000 ms and replaces the normal post-readiness settling strategy when set. `block_resources` accepts `image`, `font`, `media`, `stylesheet`, `script`, `fetch`, and `xhr`. These settings also apply when passed through a supported API or site profile.

With the default profile, stable desktop pages without executable scripts may settle after 200 ms of network quiet once Chromium reports paint and font readiness. Scripted and mobile pages retain a 500 ms observation window. Recent DOM changes or pending requests can extend the default wait up to one second. For content that appears later, set `ready_selector` to a specific element that signals completion.

To inspect content revealed by an interaction, enable Chromium and explicitly authorize the steps under **Browser interactions** in a crawl profile, or configure them here.

~~~toml
[crawler.rendering]
authorize_interactions = true
interactions = [{ scroll = 600 }, { mouseover = "#product" }]
~~~

Sonjoo performs at most five actions after readiness, waiting 100 ms after each within the capture deadline. Scroll by 1–2,000 pixels or dispatch a mouseover to a CSS selector of up to 256 bytes. A missing target fails the capture. There are no click, form or typing actions. From the first action onward, the browser blocks network requests, including requests triggered by page handlers. Use this for content already present locally. The report records the interaction profile under `run.renderingProfile` and excludes standard lab metrics for modified captures.

### Sign in for one website crawl

For a private HTTPS site you control, install Node.js 22+ and Chrome or Chromium. In a trusted local directory run `npm install playwright@1.57.0`. Set `SONJOO_PLAYWRIGHT_ROOT` to that directory’s absolute path before starting Sonjoo.

1. Choose **New audit → Website crawl** and enter a protected starting URL. Under **Checks and collection**, select **Sign in for this crawl**.
2. Enter a CSS ID or class such as `#account-menu` that appears in the original HTML of every signed-in page, never on a sign-in form. Authorize this origin and run the audit.
3. Sign in, including MFA, only in the separate browser window. If access expires, sign in again there. Sonjoo retries the pending page. Cancel from Activity at any time.

The temporary session is limited to one origin and one run. It uses a single worker, checks public robots.txt and reads up to 2 MiB of HTML per page. Cross-site sign-in, redirected audit pages, JavaScript-only content, captures and other credentials are unsupported. No session is saved for future audits. Reports, including saved text if enabled, may contain sensitive content. Review before sharing. A scheduled crawl does not inherit this access.

### Scope private requests and proxies

Requests go directly to the target by default. To use a network profile, set its name under **Fetch and network settings** or in the project configuration.

~~~toml
[crawler]
network_profile = "review"
~~~

Provide the local Sonjoo process with a **single** `SONJOO_NETWORK_PROFILE` environment variable containing a JSON object like the one below. Inject secrets through your local secret manager. Keep values out of the project, command line, shared logs and MCP arguments.

~~~json
{
  "name": "review",
  "origin": "https://staging.example.com",
  "proxy": "socks5://127.0.0.1:1080",
  "headers": { "Accept-Language": "fa", "Authorization": "Bearer REPLACE_LOCALLY" },
  "allow_mcp": false
}
~~~

- Supply headers, a proxy, or both. The origin must match the starting scheme, hostname and effective port exactly, with no trailing slash. The CLI, dashboard and scheduled runs must have access to the named local profile. MCP also requires explicit `allow_mcp` permission and keeps its destination restrictions.
- The HTTP and Chromium transports use the same local DNS checks. Only a trusted local SOCKS5 endpoint at `127.0.0.1` with an explicit port is supported. Optional username and password each allow up to 255 letters, digits or `-._~`. Remote DNS and direct fallback are disabled. Direct TLS diagnostics are unavailable with a proxy.
- Use `Accept`, `Accept-Language`, `Cookie`, `Authorization` (Basic or Bearer), or allowed custom `X-` headers. Private headers require HTTPS or a literal loopback address. A private profile only allows same-origin GET and HEAD requests, including redirects and browser assets. Use a short-lived, read-only account. Static session cookies are injected by the transport. Interactive login and session renewal are outside this feature.
- Profile values are excluded from report settings. Sonjoo withholds responses that directly echo a configured secret. Private page content can still appear in saved evidence and exports. Protect those files. Reanalyzing a stored crawl with a network profile or simulated policy runs offline to avoid sending follow-up requests over a different route. Check `run.networkProfile` and `run.evidenceScope` before comparing results with a public crawl.

### Test a local robots.txt policy

Open **Sites → Manage crawl profiles**, enter the website address and select **Show profiles**. Create or edit a crawl profile and expand **Local robots.txt simulation**. Paste the original and proposed policies, enter a URL and select **Compare local policies**. This uses the crawl parser locally. It shows the matched group, deciding directive, line and permission. Testing alone neither authorizes a crawl nor publishes a file.

For an authorized website crawl, select the authorization checkbox or use this configuration with `sonjoo audit https://example.com/ --crawl`.

~~~toml
[crawler.robots_simulation]
origin = "https://example.com"
authorized = true
text = """
User-agent: *
Disallow: /drafts/
"""
~~~

Use a linked crawl with staging mode off and robots enforcement on. The scope stays on the authorized origin. Each local policy allows 64 KiB within the parser budget. Empty text allows all paths. The starting URL must be permitted. Sonjoo still collects the live policy for SEO checks. The simulated directives govern crawl scheduling. Compare both in `extras.crawl.robotsSimulation`. Permission counts cover discovered same-origin URLs, with up to 20 examples. They do not predict URLs that another crawl might discover. The original text preview is limited to 64 KiB. When the original policy cannot be established, the difference is unknown.

## Select and configure audit rules

If you exclude a rule required by `fail_ci`, validation fails.

All rules are selected by default (`rules.enable = ["*"]`). [Scoring eligibility](../../guides/scoring-methodology/) depends on the rule and the available evidence. Narrow `rules.enable` or `rules.disable` using rule IDs or patterns such as `links-*`. Disable takes precedence. Under `[rules.override]`, set a rule's `priority` to `high`, `normal`, `low`, or `ignore` for reporting, or set `fail_ci = true` for a required result. Use `classification` to label findings as `issue`, `warning` or `opportunity`. Set it to `default` to restore outcome-based labels. Neither priority nor classification changes the measured outcome or score.

```toml
[rules.override.core-title-present]
classification = "issue"
priority = "high"
```

Under `[rule_options."<rule-id>"]`, set options supported by the selected rule. `sonjoo explain <rule-id> --json` shows option names, defaults, and validation bounds. The [catalog](../../features/rules/) explains what each check measures. Add project-specific searches and extractions in [`[custom]`](../../features/ai-search-extraction/#custom-search-and-extraction).
