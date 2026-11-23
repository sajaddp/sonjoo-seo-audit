import { CheerioAPI } from 'cheerio';
import Database from 'better-sqlite3';

/**
 * What a status means for a link to another site.
 *
 * Only `broken` is reported as broken. `blocked` (the server refused this
 * client) and `unknown` (no answer in time) are "could not verify": a bot
 * wall or a slow host says nothing about whether visitors can reach the page.
 */
type UrlVerdict = 'ok' | 'broken' | 'blocked' | 'unknown';
/** Why a request got no HTTP status */
type UrlFailure = 'timeout' | 'dns' | 'refused' | 'network' | 'private-address' | 'too-large';
interface UrlRequest {
    /** Omit for a status check: HEAD, confirmed with GET when HEAD fails */
    method?: 'HEAD' | 'GET';
    /** `false` returns the first response, with its `location` (default: follow) */
    followRedirects?: boolean;
    /** Extra request headers; part of the memo key */
    headers?: Record<string, string>;
    /** Read the first n bytes of the body (a ranged GET), or `'all'` of it */
    needBytes?: number | 'all';
    /** With `needBytes: 'all'`, the most to read (default: the page cap); part of the memo key */
    maxBytes?: number;
    /** This request's timeout in ms, instead of the service's; not part of the memo key */
    timeoutMs?: number;
}
interface UrlInfo {
    url: string;
    /** HTTP status, or 0 when there was no response (see `failure`) */
    status: number;
    /** The response headers rules read: x-robots-tag, link, content-*, location */
    headers: Record<string, string>;
    contentType: string | null;
    /** Full size: Content-Length, or the total of a Content-Range */
    contentLength: number | null;
    finalUrl: string;
    location?: string;
    bytes?: Uint8Array;
    verdict: UrlVerdict;
    /** Still 429 or 503 after the retries: could not verify, never broken */
    rateLimited?: boolean;
    failure?: UrlFailure;
    /** Answered from the persisted link cache, not the network */
    cached?: boolean;
}
/** The persisted half: `LinkCache` satisfies it */
interface StatusCache {
    get(url: string): {
        statusCode: number;
        isValid: boolean;
    } | null;
    set(url: string, statusCode: number, error?: string): void;
}
interface UrlServiceOptions {
    /** The audited site; any other host is external */
    siteUrl?: string;
    /** Per request, in milliseconds (default 10000) */
    timeoutMs?: number;
    /** Requests in flight across all hosts (default 5) */
    concurrency?: number;
    /** Requests in flight to one host (default 2) */
    perHostConcurrency?: number;
    /** Where settled external statuses persist between runs */
    cache?: StatusCache | null;
    /** Ignore what the cache holds; still write fresh answers to it */
    refresh?: boolean;
    signal?: AbortSignal;
    /** Longest single wait on a Retry-After (default 120000) */
    maxRetryAfterMs?: number;
    /** First backoff when a 429 or 503 has no Retry-After (default 5000) */
    backoffBaseMs?: number;
}
declare class UrlService {
    private readonly options;
    private readonly memo;
    private readonly global;
    private readonly hosts;
    private readonly pausedUntil;
    private readonly siteHost;
    private readonly timeoutMs;
    private readonly perHost;
    private readonly maxRetryAfterMs;
    private readonly backoffBaseMs;
    /** Network requests sent, HEAD and GET counted separately */
    requestCount: number;
    /** Random per run: lets a probe for a page that cannot exist be asked once per run */
    readonly runToken: string;
    private closed;
    constructor(options?: UrlServiceOptions);
    /**
     * Stop using the link cache: the run is over and its owner may close it.
     * The service still answers from memory.
     */
    close(): void;
    /** Whether a URL is on a different host from the audited site */
    isExternal(url: string): boolean;
    /** A status check: HEAD, confirmed with GET when HEAD fails */
    status(url: string, signal?: AbortSignal): Promise<UrlInfo>;
    /**
     * Request a URL once per run, whoever asks.
     *
     * `signal` lets one caller stop waiting (a budget running out) without
     * cancelling the run. A request it aborted is forgotten, so a later caller
     * asks again rather than inheriting the abort.
     */
    get(url: string, request?: UrlRequest, signal?: AbortSignal): Promise<UrlInfo>;
    /** Whether the persisted cache may answer for, and store, this request */
    private persists;
    /**
     * The cache saves requests; it never decides an answer. A cache that
     * opened and then fails (locked, disk full, corrupt) reads as a miss and
     * skips the write, so it costs speed, never the audit.
     */
    private readCache;
    private writeCache;
    private load;
    /** Ask again while the host answers 429 or 503, as a crawl does */
    private withRateLimitRetries;
    /** Run one request inside the global and per-host limits */
    private limited;
    /** One status check or one plain request, without rate-limit retries */
    private attempt;
    private send;
}

/**
 * External link checking for a whole run.
 *
 * Every unique external target across the run's pages is checked once, most
 * linked first, within a budget. `links-external-valid` then reads each page's
 * verdicts from the result instead of fetching, and the run's report lists
 * broken targets with the pages that link to them.
 */

interface ExternalLinkCheck {
    /** `false` when `[external_links] enabled = false`: nothing was requested */
    enabled: boolean;
    /** Target URL (no fragment) to its answer */
    results: Map<string, UrlInfo>;
    /** Targets the budget did not reach: never counted either way */
    notChecked: Set<string>;
    /** Target URL to the pages that link to it, in page order */
    linkedFrom: Map<string, string[]>;
}
interface ExternalLinksExtras {
    checked: number;
    broken: number;
    couldNotVerify: number;
    notChecked: number;
    /** Answered from the persisted link cache */
    fromCache: number;
    brokenTargets: Array<{
        url: string;
        status: number;
        reason: string;
        linkedFrom: string[];
        linkedFromCount: number;
    }>;
    unverifiedTargets: Array<{
        url: string;
        status: number;
        reason: string;
        linkedFromCount: number;
    }>;
}

/**
 * How much of each script and stylesheet a page used during load.
 *
 * Read from Chromium's coverage through Playwright. Only the per-resource
 * totals travel on: a page's script sources are large and nothing downstream
 * needs them.
 */
interface ResourceCoverage {
    url: string;
    /** Characters in the resource, a close stand-in for its uncompressed bytes */
    totalBytes: number;
    unusedBytes: number;
}
interface CodeCoverage {
    js: ResourceCoverage[];
    css: ResourceCoverage[];
}

/**
 * Internal Link Score: which pages the site's own links favour, 0 to 100.
 *
 * PageRank over the crawl's internal links, rescaled on a log curve so the
 * best-linked page scores 100 and a page only the random jump reaches scores
 * 0. A metric, not a rule: it changes no score and no ranking.
 */

interface LinkScoreSummary {
    pages: number;
    top: Array<{
        url: string;
        score: number;
    }>;
    /** The lowest-scoring pages a search engine would index */
    lowestIndexable: Array<{
        url: string;
        score: number;
    }>;
}

/**
 * Project configuration section
 */
interface ProjectConfig {
    name: string;
    domains: string[];
}
/**
 * Crawler configuration section
 */
interface CrawlerConfig {
    max_pages: number;
    delay_ms: number;
    timeout_ms: number;
    concurrency: number;
    per_host_concurrency: number;
    per_host_delay_ms: number;
    include: string[];
    exclude: string[];
    allow_query_params: string[];
    drop_query_prefixes: string[];
    respect_robots: boolean;
    breadth_first: boolean;
    follow_redirects: boolean;
    user_agent: string;
    max_prefix_budget: number;
    /** Honour robots.txt Crawl-delay, capped at 10 s */
    respect_crawl_delay: boolean;
    /** Longest Retry-After a rate-limited host is waited for, in milliseconds */
    max_retry_after_ms: number;
    /** Stop a crawl after this many seconds and score what was fetched; 0 means no limit */
    max_duration_s: number;
}

/**
 * One `[rules.override]` entry.
 *
 * Changes how a finding is ranked and whether it gates CI. Never the score:
 * the score describes the site, not a team's preferences about it.
 */
interface RuleOverride {
    priority?: OverridePriority;
    /** A `fail` from this rule exits 1 whatever the score */
    fail_ci?: boolean;
}
/**
 * Rules configuration section
 */
interface RulesConfig {
    enable: string[];
    disable: string[];
    /** Per-rule ranking and CI gating, keyed by rule id */
    override?: Record<string, RuleOverride>;
}
interface CiConfig {
    /** Exit 1 when the overall score is below this. `--fail-under` wins. */
    fail_under: number;
    /**
     * Exit 1 when a crawl measured less than this percent of the pages it
     * attempted. 0 (the default) turns the gate off. `--min-coverage` wins.
     */
    min_coverage: number;
}
/**
 * External links configuration section
 */
interface ExternalLinksConfig {
    enabled: boolean;
    cache_ttl_days: number;
    timeout_ms: number;
    concurrency: number;
}
/**
 * Output configuration section
 */
interface OutputConfig {
    format: 'console' | 'text' | 'json' | 'html' | 'markdown' | 'llm';
    path: string;
    /** Store every audit in the audits database. Default true; `--no-save` overrides per run. */
    save: boolean;
}
/** A `[[custom.search]]` entry: a site-specific check every page is tested against */
interface CustomSearchConfig {
    name: string;
    /** Where to look: page text, the HTML, the head or body HTML, or elements matching `selector` */
    where?: 'text' | 'html' | 'head' | 'body' | 'selector';
    selector?: string;
    /** What to find; omit with `where = "selector"` to test that the selector matches */
    text?: string;
    /** `text` and `scope` are literal strings, or regular expressions */
    match?: 'literal' | 'regex';
    /** What a passing page shows */
    expect?: 'present' | 'absent';
    /** How a failing page is shown */
    severity?: 'warn' | 'fail';
    /** CI exits 1 when any page fails, none was checked, or the time limit stopped one */
    fail_ci?: boolean;
    /** URL path prefix, or a regular expression when `match = "regex"`, limiting the pages */
    scope?: string;
}
interface CustomExtractConfig {
    name: string;
    selector: string;
    /** Empty: the element's text */
    attribute?: string;
    /** Every match rather than the first */
    multiple?: boolean;
}
interface CustomConfig {
    search: CustomSearchConfig[];
    extract: CustomExtractConfig[];
}
/**
 * Complete SEOmator configuration
 */
interface SeomatorConfig {
    project: ProjectConfig;
    crawler: CrawlerConfig;
    rules: RulesConfig;
    external_links: ExternalLinksConfig;
    output: OutputConfig;
    ci: CiConfig;
    rule_options: Record<string, Record<string, unknown>>;
    custom: CustomConfig;
}
/**
 * Partial config for merging
 */
type PartialSeomatorConfig = {
    project?: Partial<ProjectConfig>;
    crawler?: Partial<CrawlerConfig>;
    rules?: Partial<RulesConfig>;
    external_links?: Partial<ExternalLinksConfig>;
    output?: Partial<OutputConfig>;
    ci?: Partial<CiConfig>;
    rule_options?: Record<string, Record<string, unknown>>;
    custom?: Partial<CustomConfig>;
};

interface CustomSearchResult {
    name: string;
    expect: 'present' | 'absent';
    severity: 'warn' | 'fail';
    failCi: boolean;
    /** Pages in scope the search ran on */
    checked: number;
    failing: number;
    /** Pages where the regular expression hit the time limit */
    stopped: number;
    failingPages: string[];
    stoppedPages: string[];
}
interface CustomExtractResult {
    name: string;
    pages: Array<{
        url: string;
        values: string[];
    }>;
}
interface CustomResults {
    searches: CustomSearchResult[];
    extractions: CustomExtractResult[];
}

/**
 * Rule execution status.
 *
 * `not-measured` is a real status rather than a sentinel. It used to be encoded
 * as `status: 'warn'` with `weight: 0`, recovered by testing the weight — so
 * every consumer that branched on status alone (the markdown and LLM reporters
 * among them) reported checks that never ran as genuine warnings.
 *
 * Note for anyone reading stored history: three encodings exist in the
 * database. See `isNotMeasured()`.
 */
type RuleStatus = 'pass' | 'warn' | 'fail' | 'not-measured';
/**
 * Category definition for organizing audit rules
 */
interface CategoryDefinition {
    /** Unique category identifier */
    id: string;
    /** Human-readable category name */
    name: string;
    /** Description of what this category audits */
    description: string;
    /** Weight as percentage (0-100) for scoring */
    weight: number;
}
/**
 * Core Web Vitals metrics
 */
interface CoreWebVitals {
    /** Largest Contentful Paint in milliseconds */
    lcp?: number;
    /** First Input Delay in milliseconds */
    fid?: number;
    /** Cumulative Layout Shift score */
    cls?: number;
    /** Time to First Byte in milliseconds */
    ttfb?: number;
    /** First Contentful Paint in milliseconds */
    fcp?: number;
    /** Interaction to Next Paint in milliseconds */
    inp?: number;
    /**
     * True when `inp` came from a synthetic interaction the crawler performed
     * rather than a real user. A synthetic INP reflects whichever element the
     * crawler happened to click, so it is indicative only — never field data.
     */
    inpSynthetic?: boolean;
    /** Total Blocking Time in milliseconds (long-task time beyond 50ms, after FCP) */
    tbt?: number;
    /** CSS selector of the element that produced the Largest Contentful Paint */
    lcpElement?: string;
    /** CSS selector of the element behind the single largest layout shift */
    clsLargestShiftTarget?: string;
}
/**
 * Link information extracted from the page
 */
interface LinkInfo {
    /** Link href attribute */
    href: string;
    /** Link text content */
    text: string;
    /** Whether the link is internal or external */
    isInternal: boolean;
    /** Whether the link has nofollow rel attribute */
    isNoFollow: boolean;
    /**
     * Whether the anchor sits in site chrome (nav, header, footer) rather than
     * body copy. Absent on links built before this field existed.
     */
    inChrome?: boolean;
    /** HTTP status code if checked */
    statusCode?: number;
}
/**
 * Image information extracted from the page
 */
interface ImageInfo {
    /** Image src attribute */
    src: string;
    /** Image alt attribute */
    alt: string;
    /** Whether alt attribute is present */
    hasAlt: boolean;
    /** Image width attribute */
    width?: string;
    /** Image height attribute */
    height?: string;
    /** Whether image is lazy loaded */
    isLazyLoaded: boolean;
}
/**
 * Invalid link information
 */
interface InvalidLinkInfo {
    /** Raw href value */
    href: string;
    /** Reason it's invalid: 'empty' | 'javascript' | 'malformed' */
    reason: 'empty' | 'javascript' | 'malformed';
    /** Link text content */
    text: string;
}
/**
 * Special protocol link (tel:, mailto:)
 */
interface SpecialLinkInfo {
    /** Protocol type */
    type: 'tel' | 'mailto';
    /** Raw href value */
    href: string;
    /** Extracted value (phone number or email) */
    value: string;
    /** Link text content */
    text: string;
    /** Whether format is valid */
    isValid: boolean;
    /** Validation issue if invalid */
    issue?: string;
}
/**
 * Figure element information
 */
interface FigureInfo {
    /** Whether figure has a figcaption */
    hasFigcaption: boolean;
    /** Number of images inside the figure */
    imageCount: number;
    /** The figcaption text (if present) */
    captionText?: string;
}
/**
 * Inline SVG information
 */
interface InlineSvgInfo {
    /** Size in bytes of the SVG markup */
    sizeBytes: number;
    /** Whether SVG has viewBox attribute */
    hasViewBox: boolean;
    /** Whether SVG has title element */
    hasTitle: boolean;
    /** Snippet of SVG for identification (first 100 chars) */
    snippet: string;
}
/**
 * Picture element information
 */
interface PictureElementInfo {
    /** Whether picture has an img fallback */
    hasImgFallback: boolean;
    /** Number of source elements */
    sourceCount: number;
    /** The img src if present */
    imgSrc?: string;
    /** Source types defined (e.g., ['image/webp', 'image/avif']) */
    sourceTypes: string[];
}
/**
 * Redirect chain entry for tracking redirect hops
 */
interface RedirectChainEntry {
    /** URL at this hop */
    url: string;
    /** HTTP status code at this hop */
    statusCode: number;
}
/**
 * One `<url>` entry from a sitemap
 */
interface SitemapEntry {
    /** The URL itself */
    loc: string;
    /** Declared last modification date, as sent */
    lastmod?: string;
    /** Declared change frequency */
    changefreq?: string;
    /** Declared priority, 0.0-1.0 */
    priority?: number;
}
/**
 * One sitemap document that was fetched. The protocol's limits (50,000 URLs,
 * 50 MB uncompressed) apply to each file, so an index is never the file to
 * judge: the sitemaps it lists are.
 */
interface SitemapDocument {
    /** Document URL */
    url: string;
    /** `<url>` entries it lists; 0 for an index */
    urlCount: number;
    /** Decompressed size in bytes */
    bytes: number;
    /** Whether it is a sitemap index */
    isIndex: boolean;
}
/**
 * Result of discovering and fetching a site's sitemap(s)
 */
interface SitemapFetchResult {
    /** Raw XML of the first sitemap fetched */
    content?: string;
    /** Every page URL found, across nested sitemaps */
    urls: string[];
    /** Entries with their metadata */
    entries: SitemapEntry[];
    /** Sitemap documents actually fetched */
    sources: string[];
    /** Whether the entry point was a sitemap index */
    isIndex: boolean;
    /** Child sitemaps discovered but not fetched, because a limit was reached */
    skippedSitemaps: number;
    /** Every sitemap document fetched, in fetch order */
    documents: SitemapDocument[];
    /**
     * Which sitemap documents listed each page URL.
     *
     * Maps a page URL (`<loc>`) to the sitemap document URLs that declared it.
     * A URL appearing under several documents is how "URL in multiple XML
     * sitemaps" is detected. Omitted when nothing was fetched.
     */
    urlSources?: Map<string, string[]>;
    /**
     * Whether every sitemap the site declares was read in full. A rule that
     * needs the whole inventory ("no sitemap URL is an orphan") must not pass
     * on a partial one.
     */
    complete: boolean;
    /** Why the inventory is partial; empty when complete */
    gaps: SitemapGap[];
}
/** One reason a sitemap inventory is partial */
type SitemapGap =
/** A sitemap could not be fetched; `status` when the server answered */
{
    kind: 'fetch-failed';
    url: string;
    status?: number;
}
/** Fetched, but neither a urlset nor a sitemap index */
 | {
    kind: 'invalid';
    url: string;
}
/** More than 50,000 URLs: the rest were dropped */
 | {
    kind: 'truncated';
    limit: number;
}
/** Declared but never read, because a limit was reached first */
 | {
    kind: 'unread';
    url: string;
};
/**
 * A cookie set by the server via a `Set-Cookie` response header.
 *
 * The value is never retained — only its length — because audit results are
 * written into shareable reports and passed to LLMs.
 */
interface CookieInfo {
    /** Cookie name */
    name: string;
    /** Length of the value, kept instead of the value itself */
    valueLength: number;
    /** Secure attribute present */
    secure: boolean;
    /** HttpOnly attribute present */
    httpOnly: boolean;
    /** SameSite attribute, when set to a recognised value */
    sameSite?: 'Strict' | 'Lax' | 'None';
    /** Domain attribute */
    domain?: string;
    /** Path attribute */
    path?: string;
    /** Expires attribute, as sent */
    expires?: string;
    /** Max-Age attribute in seconds */
    maxAge?: number;
}
/**
 * A console message emitted by the page while rendering
 */
interface ConsoleMessageInfo {
    /** Console level, narrowed to the levels worth reporting */
    level: 'error' | 'warning';
    /** The message text */
    text: string;
    /** Script URL the message originated from, when known */
    sourceUrl?: string;
    /** Line number within the source, when known */
    line?: number;
}
/**
 * A subresource request that failed while rendering the page
 */
interface FailedRequestInfo {
    /** URL that failed to load */
    url: string;
    /** What the page wanted it for: script, stylesheet, image, font, xhr, … */
    resourceType: string;
    /** HTTP method */
    method: string;
    /**
     * Why it failed. Either a browser-level error (`net::ERR_NAME_NOT_RESOLVED`)
     * or an HTTP error status rendered as `HTTP 404`.
     */
    failure: string;
    /** HTTP status, when the request completed with an error status */
    statusCode?: number;
}
/**
 * Errors and failed requests observed during a Playwright render.
 *
 * These are facts only a real browser can report — a static HTML parse cannot
 * tell you that a script 404'd or threw. Present only when rendering ran.
 */
interface RenderDiagnostics {
    /** Uncaught exceptions thrown by page scripts */
    pageErrors: string[];
    /** console.error / console.warn output from the page */
    consoleMessages: ConsoleMessageInfo[];
    /** Subresources that failed to load */
    failedRequests: FailedRequestInfo[];
}
/**
 * Per-subresource response data captured during a Playwright render.
 *
 * Rules otherwise see only the page's own response (`context.headers`); this
 * carries the same kind of facts for each CSS/JS/image/font the render loaded.
 * The page's main document is not included — it is not an asset.
 */
interface AssetInfo {
    /** Final URL after redirects */
    url: string;
    /** Playwright `request.resourceType()`: 'stylesheet' | 'script' | 'image' | 'font' | … */
    resourceType: string;
    /** Final HTTP status */
    statusCode: number;
    /**
     * Response headers, lowercased keys. Only cache/encoding/length/type-relevant
     * ones are kept (cache-control, content-encoding, content-length,
     * content-type, expires, age, etag) to bound memory on asset-heavy pages.
     */
    headers: Record<string, string>;
    /** Redirect chain statuses if the request was redirected (empty array otherwise) */
    redirectChain: Array<{
        url: string;
        statusCode: number;
    }>;
    /** True when the request looped back to a URL already in its own chain */
    redirectLoop: boolean;
    /**
     * Transfer size in bytes when known (encoded body size).
     *
     * Currently never populated: Playwright exposes no transfer-size metric on a
     * completed response without fetching the body again (`response.body()`), and
     * double-fetching every subresource would distort the very page load being
     * measured. Rules should fall back to the `content-length` header when present.
     */
    transferBytes?: number;
}
/**
 * A site-wide view of the crawl, available to rules in crawl mode.
 *
 * Rules receive one page at a time, so questions that span pages — is anything
 * linking to this page, how many clicks from the entry point is it — cannot be
 * answered from AuditContext alone. This is the shared graph built once per
 * crawl and attached to every page's context.
 *
 * All keys are normalised through `normalize`, the same normalisation the
 * crawler used to dedupe URLs, so lookups line up with what was actually
 * crawled. Look a URL up with `normalize(url)` rather than the raw string.
 */
/**
 * How the crawl first learned about a URL.
 *
 * A URL can carry several sources — being linked does not stop it also being
 * in the sitemap. The isolated-URL hints look for URLs whose sources never
 * include `link`.
 */
type DiscoverySource = 'link' | 'canonical' | 'redirect' | 'sitemap' | 'entry';
/**
 * One inbound link edge: who links to a URL, and how.
 *
 * Complements `SiteContext.inboundLinksByUrl` (which only says WHO links) with
 * the two facts anchor- and nofollow-related rules need per edge.
 */
interface InboundEdge {
    /** Normalised URL of the page carrying the link */
    from: string;
    /** Whether the link carries a nofollow rel attribute */
    nofollow: boolean;
    /** The link's anchor text, trimmed; empty when the link has no text */
    anchor: string;
    /**
     * True when the link was inside nav, header, or footer.
     * Absent when the crawl did not record placement.
     */
    chrome?: boolean;
}
interface SiteContext {
    /** The URL the crawl started from, normalised */
    entryUrl: string;
    /** Number of pages successfully crawled */
    pageCount: number;
    /** Click distance from the entry URL, by normalised URL */
    depthByUrl: Map<string, number>;
    /** Normalised URLs that link TO each normalised URL */
    inboundLinksByUrl: Map<string, Set<string>>;
    /** Internal normalised URLs each normalised URL links OUT to */
    outboundLinksByUrl: Map<string, Set<string>>;
    /** Normalise a URL into the key form used by the maps above */
    normalize: (url: string) => string;
    /**
     * Per-URL crawl state, one record per fetched page, keyed by normalised URL.
     *
     * Present only in crawl mode. Lets rules answer cross-page questions the
     * link graph cannot — did this sitemap URL return a 404, is this page's
     * canonical target noindex, is this hreflang target robots.txt-disallowed.
     */
    pages?: Map<string, SitePageInfo>;
    /**
     * How each URL was discovered, by normalised URL. A URL present in the
     * sitemap but never anchor-linked carries `sitemap` without `link` — that
     * combination is what isolated-URL rules look for. Sitemap entries are
     * marked by the Auditor after the crawl (the crawler never fetches
     * sitemaps); the rest are marked by the crawler itself.
     */
    discoverySourceByUrl?: Map<string, Set<DiscoverySource>>;
    /**
     * Inbound link edges with per-edge metadata, keyed by normalised target
     * URL. Same filtering as `inboundLinksByUrl` (internal, same-domain, no
     * self-links); a page linking twice to the same target yields two edges.
     */
    inboundEdgesByUrl?: Map<string, InboundEdge[]>;
    /** Crawled URL to the URL its redirects ended at, both normalised; only for URLs that redirect */
    redirectTargetByUrl?: Map<string, string>;
}
/**
 * What the crawler learned about one fetched page, distilled to primitives so
 * a large crawl does not retain per-page HTML.
 *
 * Recorded for every page the crawler produced a result for, including pages
 * whose fetch failed: those carry `statusCode: 0` and defaults elsewhere,
 * which is exactly what sitemap cross-reference rules need to spot timeouts.
 */
interface SitePageInfo {
    /** Final HTTP status of the page fetch; 0 when it failed or timed out */
    statusCode: number;
    /**
     * Resolved absolute canonical: `link[rel=canonical]`, else the HTTP `Link`
     * header. Null when declared but unresolvable; undefined when the page
     * declares no canonical.
     */
    canonical?: string | null;
    /** Google is told not to index: `noindex` or `none` in robots/googlebot meta or a Google-scoped X-Robots-Tag */
    noindex: boolean;
    /** Google is told not to follow links, read the same way as `noindex` */
    nofollow: boolean;
    /**
     * Whether robots.txt disallows this URL. Best-effort: the crawler only
     * keeps a robots matcher when `respectRobots` is on and robots.txt was
     * reachable, so this is false whenever the answer is unknown.
     */
    disallowed: boolean;
    /** hreflang code → resolved absolute target URL, from `link[rel=alternate][hreflang]` */
    hreflangOut: Record<string, string>;
    /** Text of the first `<h1>`, trimmed; undefined when absent or empty */
    h1?: string;
    /** Document title, trimmed; undefined when absent or empty */
    title?: string;
    /** Visible word count, excluding nav, footer, and scripts */
    wordCount?: number;
    /** Coarse page kind used to compare a page with others of the same kind */
    pageKind?: 'article' | 'product' | 'other';
    /**
     * Compact JSON-LD nodes from this page, for crawl-wide identity checks.
     * Omitted when the page has no parseable typed nodes.
     */
    schemaNodes?: SchemaNodeSummary[];
    /** `<meta name="description">` content, trimmed; undefined when absent or empty */
    description?: string;
    /** `og:title` content, trimmed */
    ogTitle?: string;
    /** `og:description` content, trimmed */
    ogDescription?: string;
    /** Hash of the visible body text, for exact-duplicate detection; undefined below 50 characters */
    contentHash?: string;
    /**
     * Sorted hashed word trigrams of the first 500 words of main content, for
     * near-duplicate detection. Undefined when the page has under 100
     * characters of main content.
     */
    shingles?: Uint32Array;
    /** A later page of a series: `rel="prev"`, `/page/N`, `?page=N` and similar */
    isPaginated?: boolean;
    /**
     * The site was still rate-limiting this page after its retries. Its
     * `statusCode` is the last one seen (429 or 503); cross-page checks read
     * it as unknown, never as broken or missing.
     */
    rateLimited?: boolean;
}
/**
 * One typed JSON-LD node, reduced to the fields crawl-wide identity rules
 * compare. The page HTML is not retained.
 */
interface SchemaNodeSummary {
    /** Raw @id when the node declared one */
    id?: string;
    /** @type values, one entry per type on the node */
    types: string[];
    /** name, when it is a string */
    name?: string;
    /** logo URL, when it is a string or an ImageObject url / @id */
    logo?: string;
    /** telephone, when it is a string */
    telephone?: string;
    /** Postal address flattened to one line, when the node declares one */
    address?: string;
    /** Absolute or raw @ids this node points at (publisher, author, isPartOf, ...) */
    refs: string[];
}
/**
 * Context passed to each audit rule's run function
 */
interface AuditContext {
    /** The URL being audited */
    url: string;
    /** Raw HTML content of the page */
    html: string;
    /** Cheerio instance for DOM querying */
    $: CheerioAPI;
    /** HTTP response headers */
    headers: Record<string, string>;
    /** HTTP status code */
    statusCode: number;
    /** Response time in milliseconds */
    responseTime: number;
    /** Core Web Vitals metrics (if available) */
    cwv: CoreWebVitals;
    /** Links found on the page */
    links: LinkInfo[];
    /** Images found on the page */
    images: ImageInfo[];
    /** Invalid links found on the page */
    invalidLinks: InvalidLinkInfo[];
    /** Special protocol links (tel:, mailto:) */
    specialLinks: SpecialLinkInfo[];
    /** Figure elements on the page */
    figures: FigureInfo[];
    /** Inline SVG elements */
    inlineSvgs: InlineSvgInfo[];
    /** Picture elements */
    pictureElements: PictureElementInfo[];
    /**
     * Cookies set by the server on this response.
     *
     * Optional because it is only recoverable from a live fetch: stored crawls
     * flatten headers into a string map, which comma-joins multiple Set-Cookie
     * headers into something that cannot be reliably split again.
     */
    cookies?: CookieInfo[];
    /** robots.txt content for the site (fetched once per audit) */
    robotsTxtContent?: string;
    /** Sitemap XML content (fetched once per audit) */
    sitemapContent?: string;
    /** URLs extracted from sitemap, including nested sitemaps under an index */
    sitemapUrls?: string[];
    /**
     * Which sitemap documents listed each sitemap URL (page URL → sitemap
     * document URLs), for detecting URLs declared in multiple sitemaps.
     */
    sitemapUrlSources?: Map<string, string[]>;
    /** Sitemap entries with lastmod / changefreq / priority metadata */
    sitemapEntries?: SitemapEntry[];
    /** Whether the site's entry-point sitemap is an index of other sitemaps */
    sitemapIsIndex?: boolean;
    /** Every sitemap document fetched, with its URL count and size */
    sitemapDocuments?: SitemapDocument[];
    /** Child sitemaps an index listed that were not fetched, because a limit was reached */
    sitemapSkippedCount?: number;
    /** `false` when the sitemap inventory is partial; see `SitemapFetchResult.gaps` */
    sitemapComplete?: boolean;
    sitemapGaps?: SitemapGap[];
    /** Redirect chain followed to reach this page */
    redirectChain?: RedirectChainEntry[];
    /** HTML after JavaScript rendering */
    renderedHtml?: string;
    /** Cheerio instance of rendered DOM */
    rendered$?: CheerioAPI;
    /** Errors and failed requests observed while rendering the page */
    renderDiagnostics?: RenderDiagnostics;
    /**
     * Per-subresource response data observed while rendering the page
     * (status, cache headers, redirect chains). Present only when a render ran.
     */
    assets?: AssetInfo[];
    /** HTML after JavaScript rendering at a mobile viewport */
    mobileHtml?: string;
    /** Cheerio instance of the mobile-rendered DOM */
    mobile$?: CheerioAPI;
    /**
     * Site-wide link graph and click depths, shared across every page of a
     * crawl. Absent for single-page audits, where cross-page questions cannot
     * be answered.
     */
    site?: SiteContext;
    /**
     * Fires when the run is cancelled. Rules that make their own requests pass
     * it to `fetchUrl()` so an in-flight check stops with the run instead of
     * finishing in the background.
     */
    signal?: AbortSignal;
    /**
     * The run's requests for URLs other than its pages, made once each.
     * Absent when a rule is called on its own; see `urlServiceFor()`.
     */
    urls?: UrlService;
    /** Every external link of the run, checked once each before rules run */
    externalLinks?: ExternalLinkCheck;
    /**
     * Results of the render probes, by probe id (see `render/probes.ts`).
     * Absent without a render; a probe that failed is absent from the record.
     */
    probes?: Record<string, unknown>;
    /** Script and stylesheet usage during the render; absent without one or on the desktop app */
    coverage?: CodeCoverage;
    /**
     * The run's clock, in ms since the epoch: when the audit or crawl started.
     * Every date comparison reads it, so a stored crawl replays against the
     * time it was taken. Absent when a rule is called on its own.
     */
    now?: number;
}
/**
 * Result returned by an individual audit rule
 */
interface RuleResult {
    /** Rule identifier */
    ruleId: string;
    /** Pass/warn/fail status */
    status: RuleStatus;
    /** Human-readable result message */
    message: string;
    /** Additional details about the result */
    details?: Record<string, unknown>;
    /** Status score: 100 for pass, 50 for warn, 0 for fail */
    score: number;
    /**
     * The declared weight of the rule that produced this result, used to weight
     * the category average. Injected by the Auditor from `AuditRule.weight`;
     * results built by hand fall back to weight 1.
     */
    weight?: number;
    /**
     * Set when `[rules.override]` named this rule. Changes ranking, report
     * placement and CI gating; never `status`, `score` or `weight`.
     */
    overridden?: RuleOverrideMark;
    /** Why a `not-measured` result took no reading; see {@link NotMeasuredReason} */
    reason?: NotMeasuredReason;
    /** From an advisory rule: reported, not counted in the score */
    advisory?: boolean;
}
/** Where an overridden finding ranks; `ignore` hides it from reports but not from JSON */
type OverridePriority = 'high' | 'normal' | 'low' | 'ignore';
/** What `[rules.override]` changed about one rule's results */
interface RuleOverrideMark {
    priority?: OverridePriority;
    /** A `fail` from this rule exits 1 whatever the score */
    failCi?: boolean;
}
/**
 * Why a run exits the way it does.
 *
 * Exit 1 means a gate failed: the score, a `fail_ci` rule, or a gated rule
 * that could not be evaluated. Exit 2 (usage, config or runtime) never gets
 * this far, so it has no gate.
 */
interface AuditGate {
    /** The threshold the score was held to */
    failUnder: number;
    score: number;
    /** `fail_ci` rules that failed, with the pages they failed on */
    failedCiRules: Array<{
        ruleId: string;
        pages: string[];
    }>;
    /** `fail_ci` rules that never produced a reading, so their gate could not pass */
    unevaluated: Array<{
        ruleId: string;
        reason: string;
    }>;
    /** The coverage gate, when one is set: percent of attempted pages measured */
    coverage?: {
        minCoverage: number;
        measured: number;
        attempted: number;
        percent: number;
        passed: boolean;
    };
    /** `fail_ci` custom searches that failed, checked nothing, or were stopped by the regex time limit */
    failedCustomSearches?: Array<{
        name: string;
        failing: number;
        checked: number;
        stopped: number;
    }>;
    exitCode: 0 | 1;
    /** One line explaining a non-zero exit; absent when the run passes */
    reason?: string;
}
/**
 * Definition of an audit rule
 */
interface AuditRule {
    /** Unique rule identifier */
    id: string;
    /** Human-readable rule name */
    name: string;
    /** Description of what this rule checks */
    description: string;
    /** Category this rule belongs to */
    category: string;
    /** Weight within the category (0-100) */
    weight: number;
    /**
     * Options this rule reads, set per project under `rule_options."<id>"`.
     * Declared here so the config can be checked against them and `explain`
     * can list them; a key the rule does not declare is a config error.
     */
    options?: Record<string, RuleOptionSpec>;
    /**
     * Shown in every report, with an "Advisory" chip, but not counted in the
     * score yet. New rules start advisory and are promoted once their
     * verdicts have been checked on real sites.
     */
    advisory?: boolean;
    /**
     * Needs a browser render (`--cwv`). Without one the auditor reports the
     * rule not measured, reason `needs-render`, without running it, and the
     * console says how many checks a render would add.
     */
    requiresRender?: boolean;
    /**
     * Function that executes the rule and returns a result. The Auditor
     * always passes `options`: the rule's declared options, defaults merged
     * with the project's `rule_options`. A direct call (a test) may leave it
     * out, so a rule reads it through `readRuleOptions`.
     */
    run: (context: AuditContext, options?: RuleOptionValues) => RuleResult | Promise<RuleResult>;
}
/** One option a rule declares */
interface RuleOptionSpec {
    type: 'number' | 'string' | 'boolean' | 'string[]';
    default: number | string | boolean | string[];
    /** Inclusive bounds, for numbers */
    min?: number;
    max?: number;
    description: string;
}
/** A rule's effective options: declared defaults merged with `rule_options` */
type RuleOptionValues = Readonly<Record<string, number | string | boolean | readonly string[]>>;
/**
 * Why a check took no reading.
 *
 * - `not-applicable`: nothing to check on this page (the pattern is absent).
 * - `not-compared`: a cross-page check skipped this page on purpose
 *   (noindex, canonicalised elsewhere, paginated).
 * - `needs-render`: needs a browser render that this run did not do.
 * - `could-not-verify`: an outside resource could not be fetched reliably.
 * - `probe-failed`: the in-page script that measures it failed.
 * - `disabled`: turned off in the config.
 * - `unsupported`: the engine running this audit cannot do it.
 * - `rule-error`: the check itself crashed.
 *
 * Only `not-applicable` and `not-compared` mean "nothing was wrong to find";
 * the rest mean "could not look", which a CI gate must not read as a pass.
 */
type NotMeasuredReason = 'not-applicable' | 'not-compared' | 'needs-render' | 'needs-crawl' | 'could-not-verify' | 'probe-failed' | 'disabled' | 'unsupported' | 'rule-error';
/**
 * Aggregated results for a category
 */
interface CategoryResult {
    /** Category identifier */
    categoryId: string;
    /** Calculated score for this category (0-100) */
    score: number;
    /** Number of rules that passed */
    passCount: number;
    /** Number of rules that warned. Excludes checks that could not be measured. */
    warnCount: number;
    /** Number of rules that failed */
    failCount: number;
    /**
     * Number of checks that could not take a reading (weight 0), and so
     * contribute to neither the score nor the warning count. Optional because
     * audits stored before this field existed do not carry it.
     */
    notMeasuredCount?: number;
    /**
     * Results from advisory rules that took a reading. Counted here and not in
     * pass/warn/fail, because they do not count toward the score yet.
     */
    advisoryCount?: number;
    /** Individual rule results */
    results: RuleResult[];
}
/**
 * Complete audit result for a URL
 */
/** One entry in the rendered heading outline */
interface SnapshotHeading {
    /** Heading level, 1-6 */
    level: number;
    /** Visible heading text */
    text: string;
}
/**
 * Page-level signals captured for reporting, independent of any rule result.
 *
 * Reporters need the title, social tags and heading outline to draw previews.
 * Reading them from rule `details` would couple the reporters to each rule's
 * internal shape, so they are captured once from the parsed document instead.
 */
interface PageSnapshot {
    title?: string;
    description?: string;
    canonical?: string;
    og: {
        title?: string;
        description?: string;
        image?: string;
        siteName?: string;
        type?: string;
    };
    twitterCard?: string;
    /** Heading outline in document order */
    headings: SnapshotHeading[];
    metrics: {
        wordCount: number;
        internalLinks: number;
        externalLinks: number;
        images: number;
        /** Body text length as a percentage of total HTML length */
        textRatio: number;
    };
}
/**
 * Version of the shape `--format json` and the programmatic API emit.
 *
 * `renderJsonReport` is a bare `JSON.stringify` of `AuditResult`, so this type
 * *is* the public contract. Without a version a consumer cannot tell a 3.5.0
 * payload from a 3.6.0 one, and every semantic change below — a new status
 * value, a moved grade boundary, reordered findings — is a silent break.
 *
 * Bump on any change a consumer could notice. 1 is the shape shipped through
 * 3.5.0, so a payload with no `schemaVersion` should be read as 1.
 *
 * 3 added `gate` (why the run exits as it does), `warnings` and
 * `RuleResult.overridden`.
 * 4 added `RuleResult.reason` and `RuleResult.advisory`, and
 * `CategoryResult.advisoryCount`. A rule that crashes is now `not-measured`
 * with reason `rule-error`, not a `fail`.
 */
declare const AUDIT_SCHEMA_VERSION = 4;
/**
 * The options an audit actually ran with.
 *
 * Lives here rather than in the storage layer because it belongs to the
 * result, not to how the result is persisted: two audits of the same site are
 * only comparable if they were measured the same way, and every surface needs
 * to be able to say so.
 */
interface AuditRunOptions {
    crawl: boolean;
    maxPages: number;
    concurrency: number;
    measureCwv: boolean;
    mobile: boolean;
    simulateInteraction: boolean;
    categories: string[];
    /** Which scoring model produced the score. See SCORING_VERSION. */
    scoringVersion?: number;
    /** `rules.enable` patterns in force. Empty means every rule. */
    enableRules?: string[];
    /** `rules.disable` patterns in force. */
    disableRules?: string[];
    /**
     * Audited as a staging site: the noindex and robots.txt caps were waived
     * and a crawl ignored robots.txt. Recorded only when set, so an audit from
     * before the option existed reads as a production audit.
     */
    staging?: boolean;
    /**
     * `rule_options` values that differ from the rules' defaults, by rule id.
     * Recorded because a threshold change moves verdicts without the site
     * changing. Absent when every rule ran on its defaults.
     */
    ruleOptions?: Record<string, Record<string, unknown>>;
    timeout: number;
}
/**
 * What an audit covered, and how `categoryResults` is shaped.
 *
 * The two shapes are not interchangeable and the reporter cannot tell them
 * apart by inspection. A live crawl keeps one result per rule per page, so a
 * per-page filter is exact. A stored audit is aggregated to one result per
 * rule carrying page counts and a capped sample, so a per-page filter can only
 * see the sampled pages: it silently omitted whole pages from its list and
 * returned almost nothing for the pages it did offer.
 */
interface AuditCoverage {
    /** Every page URL the audit covered, in crawl order. */
    pages: string[];
    /**
     * `per-page` when `categoryResults` holds one result per rule per page.
     * `aggregated` when it holds one result per rule with page counts.
     */
    detail: 'per-page' | 'aggregated';
    /**
     * What a crawl could not measure. Set on crawls only; absent fields are 0.
     * `measured` of `attempted` is the "measured 4 of 5 pages" line.
     */
    attempted?: number;
    measured?: number;
    /** Pages the site was still rate-limiting after their retries */
    rateLimited?: number;
    /** Pages that could not be fetched for another reason */
    failed?: number;
    /** Queued pages never requested: a host was given up, or the time limit hit */
    notFetched?: number;
}
/**
 * How a run ended. `completed-with-gaps` means it finished, but some pages
 * were rate-limited, failed or never fetched; the score covers the rest.
 */
type CompletionState = 'completed' | 'completed-with-gaps';
/**
 * A page-level condition that holds the overall score at or below a ceiling,
 * whatever the categories average. See `src/score-caps.ts`.
 */
interface ScoreCap {
    /** Stable identifier, e.g. `noindex`, for machines and tests */
    id: string;
    /** Highest overall score the page can show while the condition holds */
    ceiling: number;
    /** One sentence naming the condition, printed beside the score */
    reason: string;
}
interface AuditResult {
    /** See {@link AUDIT_SCHEMA_VERSION}. Absent on payloads from 3.5.0 and earlier. */
    schemaVersion?: number;
    /**
     * How this audit was measured.
     *
     * Without it, a score is not comparable to another score. The CLI measures
     * Core Web Vitals by default and the desktop app does not, both write to the
     * same history, and `compare --fail-on-regression` could therefore fail a
     * build whose only change was which surface produced the baseline.
     *
     * Optional because audits stored before 3.6.0 do not carry it.
     */
    run?: AuditRunOptions;
    /** URL that was audited */
    url: string;
    /** Overall score (0-100), after any {@link AuditResult.scoreCap} */
    overallScore: number;
    /**
     * Present when a page-level condition held `overallScore` below the
     * weighted average of the categories. Records the average and every cap
     * that lowered it, so no surface shows a capped score unexplained.
     *
     * A crawl is capped only by its start page, and only when search engines
     * cannot index it. Absent on stored audits, which do not persist it yet.
     */
    scoreCap?: {
        /** The weighted category average the caps overrode */
        uncappedScore: number;
        /** The caps below that average, lowest ceiling first */
        caps: ScoreCap[];
    };
    /**
     * Caps a staging audit waived: the noindex and robots.txt conditions that
     * would hold the score down in production. A reminder of what to lift at
     * launch; `overallScore` does not reflect them.
     */
    waivedCaps?: ScoreCap[];
    /** Results grouped by category */
    categoryResults: CategoryResult[];
    /** Timestamp of when the audit was performed */
    timestamp: string;
    /** Number of pages crawled (if crawl mode enabled) */
    crawledPages: number;
    /**
     * The pages covered and the shape of `categoryResults`.
     *
     * Optional: audits stored before 3.6.0 do not carry it, and a reader that
     * lacks it must not assume per-page detail.
     */
    coverage?: AuditCoverage;
    /**
     * Page-level signals for the report's previews and outline.
     *
     * Optional: crawl runs cover many pages and have no single page to snapshot,
     * and a stored audit predating this field has none.
     */
    page?: PageSnapshot;
    /** How the run ended; see {@link CompletionState} */
    completionState?: CompletionState;
    /**
     * The CI verdict for this run: the score threshold, every `fail_ci` rule
     * that failed or could not be evaluated, and the exit code. Set by the
     * commands that exit on it (`audit`, `analyze`).
     */
    gate?: AuditGate;
    /**
     * Things the run did that a caller should know about but that are not
     * findings, such as a clamped argument. Also printed to stderr.
     */
    warnings?: string[];
    /**
     * Run-level data beyond the per-rule results, kept with a stored audit:
     * the `[rules.override]` marks, and the crawl-wide sections later steps
     * add. Null on an audit whose stored extras could not be read.
     */
    extras?: AuditExtras | null;
}
/**
 * Run-level data stored with an audit. Each section is optional; an audit
 * stored before a section existed simply lacks it.
 */
interface AuditExtras {
    /** `[rules.override]` marks by rule id, so a stored audit shows them */
    overrides?: Record<string, RuleOverrideMark>;
    /** Broken external link targets with the pages that link to each */
    externalLinks?: ExternalLinksExtras;
    /** Internal Link Score, 0 to 100, by normalised page URL (crawls only) */
    linkScores?: Record<string, number>;
    /** The ten best-linked pages and the ten weakest indexable ones */
    linkScoreSummary?: LinkScoreSummary;
    /** Results of `[[custom.search]]` and `[[custom.extract]]` */
    custom?: CustomResults;
    /** A section that exceeded its size cap, replaced by this marker */
    [section: string]: unknown;
}

/**
 * Render probes: scripts run inside the rendered page that return JSON.
 *
 * Some checks need what only a browser knows: an image's displayed size, the
 * accessibility tree. A probe is a script string, so the CLI (Playwright's
 * `page.evaluate`) and the desktop app (`webContents.executeJavaScript`) run
 * the same code. Each result lands on `context.probes[id]`; a missing result
 * means the rule is not measured.
 */
/** What a fetcher can measure in the page; the web and desktop run pages show these */
type ProbeFamily = 'imageSizing' | 'accessibilityEngine';
interface RenderProbe {
    id: string;
    family: ProbeFamily;
    /**
     * JavaScript evaluated in the page; its value (a Promise is awaited) is the
     * result. A function supplies it lazily, for a script too large to build
     * when no render runs.
     */
    script: string | (() => Promise<string>);
    timeoutMs: number;
}

/**
 * Result of fetching a page with Playwright
 */
interface PlaywrightFetchResult {
    /** Raw HTML content after JS execution */
    html: string;
    /** HTTP status code */
    statusCode: number;
    /** Response time in milliseconds (until load event) */
    responseTime: number;
    /** Core Web Vitals metrics */
    cwv: CoreWebVitals;
    /**
     * Errors and failed requests observed during the render.
     *
     * Optional so a custom `browserFetcher` need not synthesise diagnostics it
     * cannot produce; absent means "not captured", which rules report as
     * unmeasured rather than as a clean result.
     */
    diagnostics?: RenderDiagnostics;
    /**
     * Per-subresource response data observed during the render.
     *
     * Optional for the same reason as `diagnostics`: a custom `browserFetcher`
     * (e.g. the Electron BrowserWindow fetcher) cannot produce it, and absent
     * means "not captured", which rules report as unmeasured.
     */
    assets?: AssetInfo[];
    /** Render probe results by id; see `render/probes.ts` */
    probes?: Record<string, unknown>;
    /** How much of each script and stylesheet the load used */
    coverage?: CodeCoverage;
}
/** Options controlling how a page is rendered */
interface RenderOptions {
    /**
     * Render at a mobile viewport with a mobile User-Agent instead of desktop.
     * Used for mobile-first parity: comparing what a phone sees against desktop.
     */
    mobile?: boolean;
    /**
     * Perform a synthetic scroll/click/keypress after load so INP can be
     * measured. Off by default: the value reflects an arbitrary element rather
     * than real usage, so it is reported only when explicitly requested.
     */
    simulateInteraction?: boolean;
    /** Cancels the render: the page is closed and the call rejects */
    signal?: AbortSignal;
    /** Probes to run after the metrics are read; default every registered probe */
    probes?: RenderProbe[];
    /** Collect JavaScript and CSS coverage (default true; never for the mobile render) */
    coverage?: boolean;
}

/**
 * URL Filter Module
 * Provides URL filtering with glob patterns and query parameter normalization
 */
interface UrlFilterOptions {
    /** Patterns for URLs to include (if empty, all URLs are included) */
    include: string[];
    /** Patterns for URLs to exclude */
    exclude: string[];
    /** Query parameter names to keep */
    allowQueryParams: string[];
    /** Query parameter prefixes to remove (e.g., 'utm_') */
    dropQueryPrefixes: string[];
}

/**
 * Progress information during crawl.
 *
 * `crawled` and `discovered` never decrease, so a progress bar built on them
 * cannot run backwards as workers finish out of order.
 */
interface CrawlProgress {
    /** Number of URLs crawled so far */
    crawled: number;
    /** Crawled plus queued plus in-flight, capped at maxPages */
    total: number;
    /** Currently processing URL */
    currentUrl: string;
    /** Number of distinct URLs discovered so far */
    discovered: number;
    /** The crawl's page ceiling */
    maxPages: number;
    /** True on the final callback, after the queue has drained */
    done: boolean;
}
/** The crawl is waiting on a host */
interface CrawlWaiting {
    host: string;
    /** How long the wait is, in milliseconds */
    waitMs: number;
    reason: 'rate-limited';
    /** The status that caused it */
    status: number;
}
/** A robots.txt Crawl-delay the crawl will honour, and what it costs */
interface CrawlDelayNotice {
    host: string;
    /** The delay applied, after the cap, in milliseconds */
    delayMs: number;
    /** The delay the site asked for, in milliseconds */
    requestedMs: number;
    capped: boolean;
    /** How long the crawl may take at this delay, in milliseconds */
    projectedMs: number;
}
/**
 * Result of crawling a single page
 */
interface CrawledPage {
    /** The URL that was crawled */
    url: string;
    /** AuditContext for the page */
    context: AuditContext;
    /** Any error that occurred */
    error?: string;
    /** The site was still rate-limiting this page after its retries */
    rateLimited?: boolean;
}

/**
 * How an audit run treats private destinations.
 *
 * - `auto` (CLI, dashboard, desktop): private destinations are blocked,
 *   so a page cannot point the audit at your router or a cloud metadata
 *   endpoint. The one exception is a target that resolves *only* to private
 *   addresses (a local dev server, an intranet site): that hostname is let
 *   through, pinned to the addresses it resolved to at the start, so a DNS
 *   answer that changes mid-run (rebinding) cannot open the guard. Other
 *   private hosts stay blocked, and a target whose DNS answer mixes public
 *   and private addresses stays blocked.
 * - `strict` (MCP without `--allow-private`): private destinations are
 *   blocked for every request, the target included.
 * - `open`: nothing is blocked.
 */
type NetMode = 'auto' | 'strict' | 'open';

/**
 * Callback for when a category audit starts
 */
type OnCategoryStartCallback = (categoryId: string, categoryName: string) => void;
/**
 * Callback for when a category audit completes
 */
type OnCategoryCompleteCallback = (categoryId: string, categoryName: string, result: CategoryResult) => void;
/**
 * Callback for when a rule completes
 */
type OnRuleCompleteCallback = (ruleId: string, ruleName: string, result: RuleResult) => void;
/**
 * Callback for when a page audit completes (in crawl mode)
 */
type OnPageCompleteCallback = (url: string, pageNumber: number, totalPages: number) => void;
/**
 * Callback for crawl discovery progress, before any page is scored.
 *
 * A crawl spends most of its time here, and until now the CLI showed a bar
 * that only moved once the crawl had already finished.
 */
type OnCrawlProgressCallback = (progress: CrawlProgress) => void;
/**
 * Options for configuring the Auditor
 */
interface AuditorOptions {
    /** Categories to audit (empty array = all categories) */
    categories?: string[];
    /** Request timeout in milliseconds */
    timeout?: number;
    /** Whether to measure Core Web Vitals with Playwright */
    measureCwv?: boolean;
    /**
     * Also render the page at a mobile viewport and run mobile-first parity rules.
     * Requires measureCwv (a browser render). Roughly doubles render time, so it
     * is off by default.
     */
    mobileParity?: boolean;
    /**
     * Perform a synthetic interaction during the render so INP can be measured.
     * Requires measureCwv. The resulting INP is flagged as synthetic.
     */
    simulateInteraction?: boolean;
    /**
     * Whether a crawl obeys the site's robots.txt. Defaults to true; `staging`
     * turns it off.
     */
    respectRobots?: boolean;
    /**
     * Audit a staging site, which is kept out of search on purpose. The noindex
     * and robots.txt caps are waived and reported as `waivedCaps`, and a crawl
     * ignores robots.txt so a `Disallow: /` staging site can be crawled at all.
     * The content caps still apply. Defaults to false.
     */
    staging?: boolean;
    /**
     * Which URLs a crawl may visit and how they are normalised, from the
     * `[crawler]` include/exclude and query-parameter keys.
     */
    urlFilter?: Partial<UrlFilterOptions>;
    /**
     * Rule id patterns to run, from `rules.enable`. Empty (or `['*']`) means
     * every rule, matching the config default.
     */
    enableRules?: string[];
    /** Rule id patterns to skip, from `rules.disable`. Takes precedence. */
    disableRules?: string[];
    /** Minimum gap between requests, from `crawler.delay_ms` */
    delayMs?: number;
    /** Minimum gap between requests to one host, from `crawler.per_host_delay_ms` */
    perHostDelayMs?: number;
    /** Optional browser-based page fetcher (replaces Playwright when provided) */
    browserFetcher?: (url: string, timeout: number, options?: RenderOptions) => Promise<PlaywrightFetchResult>;
    /** Callback when category audit starts */
    onCategoryStart?: OnCategoryStartCallback;
    /** Callback when category audit completes */
    onCategoryComplete?: OnCategoryCompleteCallback;
    /** Callback when a rule completes */
    onRuleComplete?: OnRuleCompleteCallback;
    /** Callback when a page completes (crawl mode) */
    onPageComplete?: OnPageCompleteCallback;
    /** Callback as the crawl discovers and fetches pages (crawl mode) */
    onCrawlProgress?: OnCrawlProgressCallback;
    /** Callback as each page's fetch begins (crawl mode) */
    onPageStart?: (url: string) => void;
    /**
     * Cancels the run. Every fetch, render and page loop checks it, so an
     * aborted audit stops within a request rather than running to completion in
     * the background. The call rejects with an `AuditAbortedError`.
     */
    signal?: AbortSignal;
    /**
     * Which destinations the run may reach. `auto` (the default) blocks
     * private, loopback and link-local destinations when the target itself is
     * public, so a page cannot point the audit at an internal service. `strict`
     * blocks them for every request, the target included. `allowHosts` lists
     * `host:port` pairs that stay reachable.
     */
    network?: {
        mode?: NetMode;
        allowHosts?: string[];
    };
    /**
     * Per-rule option values, keyed by rule id: the `rule_options` table of
     * `seomator.toml`. Each rule receives its declared defaults with these laid
     * over them. Validate with `validateConfig` first; undeclared keys are
     * ignored here.
     */
    ruleOptions?: Record<string, Record<string, unknown>>;
    /** Most requests in flight to one host at once (`crawler.per_host_concurrency`) */
    perHostConcurrency?: number;
    /** Honour robots.txt Crawl-delay, capped at 10 s. Default true. */
    respectCrawlDelay?: boolean;
    /** Longest Retry-After honoured, in ms (`crawler.max_retry_after_ms`) */
    maxRetryAfterMs?: number;
    /**
     * Stop a crawl's requests after this long and score what was fetched; the
     * run ends "completed with gaps" (`crawler.max_duration_s`).
     */
    maxDurationMs?: number;
    /** Told once, before the first page, when the site's Crawl-delay applies */
    onCrawlDelay?: (notice: CrawlDelayNotice) => void;
    /** Told when the crawl waits on a rate-limited host */
    onWaiting?: (waiting: CrawlWaiting) => void;
    /**
     * `[external_links]`. Without `cacheTtlDays` nothing persists between runs;
     * the CLI passes the configured 7 days.
     */
    externalLinks?: ExternalLinksOptions;
    /** Told how many unique external URLs the run is about to check */
    onExternalLinks?: (count: number) => void;
    /** `[[custom.search]]` and `[[custom.extract]]`: a separate pass, never scored */
    custom?: Partial<CustomConfig>;
}
interface ExternalLinksOptions {
    /** `false` makes `links-external-valid` not measured and requests nothing */
    enabled?: boolean;
    /** Per request, in ms (default 10000) */
    timeoutMs?: number;
    /** Requests in flight at once (default 5) */
    concurrency?: number;
    /** Days a settled answer persists in the link cache; 0 or absent: never */
    cacheTtlDays?: number;
    /** Ask again even when the link cache has an answer (`--refresh`) */
    refresh?: boolean;
    /** A cache to use instead of opening the one under SEOMATOR_HOME (tests) */
    cache?: StatusCache;
}
/**
 * Main Auditor class for running SEO audits
 */
declare class Auditor {
    private options;
    private rulesLoaded;
    private categoriesToAudit;
    /** The current run's URL requests; see `withUrlService` */
    private urls;
    /** The current run's external link report, for `extras.externalLinks` */
    private externalLinksReport;
    /** When the current run started: every page's `context.now` */
    private runStartedAt;
    /** The current run's custom checks */
    private custom;
    constructor(options?: AuditorOptions);
    /**
     * Filter categories based on options
     */
    private filterCategories;
    /**
     * Ensure rules are loaded before running audit
     */
    private ensureRulesLoaded;
    /**
     * Fetch robots.txt content for a site
     */
    private fetchRobotsTxt;
    /**
     * Discover and fetch the site's sitemap(s).
     *
     * Delegates to the sitemap module, which follows sitemap indexes,
     * decompresses gzipped sitemaps and reads every `Sitemap:` line in
     * robots.txt rather than only the first.
     */
    private fetchSitemap;
    /**
     * Enrich audit context with robots.txt, sitemap data
     */
    private enrichContext;
    /**
     * Copy shared sitemap data onto a page context
     */
    private applySitemapData;
    /**
     * Run a single-page audit
     * @param url - URL to audit
     * @returns AuditResult for the page
     */
    audit(url: string): Promise<AuditResult>;
    /**
     * Give `fn` one URL service for the whole run, with the link cache open
     * when `externalLinks.cacheTtlDays` asks for one, and close it after.
     */
    private withUrlService;
    private createUrlService;
    /**
     * Check every external link on `contexts` once, and hand each context the
     * answers before its rules run. Skipped when `links-external-valid` will not
     * run. A crawl uses the rule's `max_urls` and `max_seconds`; a single page
     * gets 30 seconds.
     */
    private prepareExternalLinks;
    /**
     * Run `fn` with every request it makes under this run's network policy.
     * See `net/policy.ts`.
     */
    private underNetPolicy;
    private auditSinglePage;
    /**
     * Run audit with crawling (multiple pages)
     * @param url - Starting URL to crawl from
     * @param maxPages - Maximum number of pages to crawl
     * @param concurrency - Number of concurrent requests
     * @returns AuditResult with aggregated scores
     */
    auditWithCrawl(url: string, maxPages?: number, concurrency?: number): Promise<AuditResult>;
    private auditCrawl;
    /**
     * Run every category across multiple pages and aggregate the rule results.
     *
     * Each category's score is the weighted average over every rule result from
     * every page, so a rule that fails on 3 of 50 pages drags the category down
     * proportionally rather than deciding it outright.
     *
     * Used by both the live crawl path and `seomator analyze`, which replays
     * pages from a stored crawl.
     *
     * @param pages - Pages to audit; entries with an `error` are skipped
     * @returns One CategoryResult per audited category
     */
    auditPages(pages: CrawledPage[]): Promise<CategoryResult[]>;
    /** The last run's external link report, for a caller building its own result */
    getExternalLinksReport(): ExternalLinksExtras | undefined;
    /** The last run's custom check results, when it had any */
    getCustomResults(): CustomResults | undefined;
    /**
     * Run all categories against an audit context
     * @param context - The audit context to run rules against
     * @returns Array of CategoryResult
     */
    runAllCategories(context: AuditContext): Promise<CategoryResult[]>;
    /** Run one rule on one page; a crash is a not-measured result, a cancel is thrown */
    private runRule;
    /** Effective options per rule, resolved once per run */
    private resolvedOptions;
    /** A rule's declared defaults with the configured `rule_options` over them */
    private optionsFor;
    /** The `rule_options` values this run used that differ from the defaults */
    getRunRuleOptions(): Record<string, Record<string, unknown>> | undefined;
    /**
     * Configured option values that differ from the rules' defaults.
     *
     * Recorded on the run because a threshold change moves verdicts without
     * the site changing. Undefined when every rule ran on its defaults.
     */
    private changedRuleOptions;
    /**
     * The options this audit ran with, recorded on the result.
     *
     * Two scores are only comparable if they were measured the same way. Every
     * surface now starts with the browser render off, but `--cwv` and the GUI's
     * Core Web Vitals toggle turn it on per run, and audits from before the
     * default changed were rendered. All of them write to the same history.
     */
    private runOptions;
    /**
     * Get the categories that will be audited
     */
    getCategoriesToAudit(): CategoryDefinition[];
}
/**
 * Create an Auditor instance with options
 * @param options - Auditor configuration options
 * @returns Configured Auditor instance
 */
declare function createAuditor(options?: AuditorOptions): Auditor;

/**
 * Retrieves all registered rules
 * @returns Array of all registered audit rules
 */
declare function getAllRules(): AuditRule[];
/**
 * Retrieves all rules belonging to a specific category
 * @param categoryId - The category identifier to filter by
 * @returns Array of rules in the specified category
 */
declare function getRulesByCategory(categoryId: string): AuditRule[];
/**
 * Retrieves a specific rule by ID
 * @param ruleId - The rule identifier
 * @returns The rule if found, undefined otherwise
 */
declare function getRuleById(ruleId: string): AuditRule | undefined;
/**
 * Gets the total count of registered rules
 * @returns Number of rules in the registry
 */
declare function getRuleCount(): number;

/**
 * All category definitions for the SEO audit
 * Weights must sum to 100%
 *
 * 20 categories, 256 rules total
 */
declare const categories: CategoryDefinition[];
/**
 * Get a category definition by ID
 */
declare function getCategoryById(id: string): CategoryDefinition | undefined;
/**
 * Get all category IDs
 */
declare function getCategoryIds(): string[];

/**
 * Database record types for SQLite storage
 *
 * Naming conventions:
 * - Db* prefix: Raw database record (matches SQLite column names)
 * - Hydrated*: Enriched record with parsed JSON fields
 * - *Options: Query/filter options for list operations
 */

/**
 * Audit status values
 */
type AuditStatus = 'running' | 'completed' | 'failed';
/**
 * Which surface produced an audit.
 */
type AuditSource = 'cli' | 'dashboard' | 'desktop' | 'api' | 'mcp';
/**
 * Audit with parsed fields
 */
interface HydratedAudit {
    id: number;
    auditId: string;
    domain: string;
    projectName: string | null;
    crawlId: string | null;
    startUrl: string;
    overallScore: number;
    totalRules: number;
    passedCount: number;
    warningCount: number;
    failedCount: number;
    pagesAudited: number;
    config: PartialSeomatorConfig | null;
    startedAt: Date;
    completedAt: Date | null;
    status: AuditStatus;
    /** null for audits stored before 3.4.0 */
    source: AuditSource | null;
    /** null for audits stored before 3.4.0 — shown as "unknown", never as "changed" */
    engineVersion: string | null;
    /** null for audits stored before 3.4.0 */
    run: AuditRunOptions | null;
    /**
     * Run-level data stored with the audit (caps, override marks, crawl-wide
     * sections). Null when none was stored, or when the stored value could not
     * be read.
     */
    extras: Record<string, unknown> | null;
}
/**
 * Audit summary for listing
 */
interface AuditSummary {
    id: number;
    auditId: string;
    domain: string;
    projectName: string | null;
    startUrl: string;
    overallScore: number;
    pagesAudited: number;
    passedCount: number;
    warningCount: number;
    failedCount: number;
    startedAt: Date;
    completedAt: Date | null;
    status: AuditStatus;
    source: AuditSource | null;
    engineVersion: string | null;
}
/**
 * Category result with hydrated fields
 */
interface HydratedAuditCategory {
    id: number;
    auditId: number;
    categoryId: string;
    categoryName: string;
    score: number;
    weight: number;
    passCount: number;
    warnCount: number;
    failCount: number;
}
/**
 * Rule result status.
 *
 * Re-exported from the engine rather than declared again: two independent
 * copies of this union is how a new status value could cross the storage
 * boundary through a cast without the type checker noticing.
 */
type RuleResultStatus = RuleStatus;
/**
 * Audit result with parsed fields
 */
interface HydratedAuditResult {
    id: number;
    auditId: number;
    categoryId: string;
    ruleId: string;
    ruleName: string;
    pageUrl: string;
    pageUrlHash: string;
    status: RuleResultStatus;
    score: number;
    message: string;
    details: Record<string, unknown> | null;
    executedAt: Date;
    /** See `DbAuditResult.weight`; null means "written before 3.4.0" */
    weight: number | null;
}
/**
 * One rule of one audit, aggregated across every page it ran on.
 *
 * This is what the dashboard and `report` show: a 1,000-page crawl produces
 * ~332,000 result rows but only ~330 of these.
 */
interface StoredRuleSummary {
    categoryId: string;
    ruleId: string;
    ruleName: string;
    /** Worst status among measured pages; 'warn' when nothing was measured */
    status: RuleResultStatus;
    /** Score of the worst measured page; 50 when nothing was measured */
    score: number;
    /** Message of the worst measured page */
    message: string;
    details: Record<string, unknown> | null;
    totalPages: number;
    /** Pages where the rule took a reading (weight not 0) */
    measuredPages: number;
    /** Measured pages that did not pass */
    affectedPages: number;
    /** Measured pages that failed; the rest of `affectedPages` warned */
    failedPages: number;
    /** True when every page row has weight 0 */
    notMeasured: boolean;
    /** Up to five pages, worst first */
    samplePages: Array<{
        pageUrl: string;
        status: RuleResultStatus;
        message: string;
    }>;
    /** From an advisory rule: reported, not counted in the score */
    advisory: boolean;
    /** Why the rule took no reading, when it measured nothing; null when unrecorded */
    reason: string | null;
}
/**
 * Issue severity levels
 */
type IssueSeverity = 'critical' | 'warning' | 'info';
/**
 * Issue with parsed fields
 */
interface HydratedIssue {
    id: number;
    auditId: number;
    ruleId: string;
    categoryId: string;
    severity: IssueSeverity;
    title: string;
    description: string | null;
    affectedPagesCount: number;
    affectedPages: string[];
    fixSuggestion: string | null;
    priorityScore: number;
}
/**
 * Category score delta
 */
interface CategoryDelta {
    categoryId: string;
    categoryName: string;
    previousScore: number;
    currentScore: number;
    delta: number;
}
/**
 * Audit comparison with parsed fields
 */
interface HydratedAuditComparison {
    id: number;
    currentAuditId: number;
    previousAuditId: number;
    domain: string;
    scoreDelta: number;
    categoryDeltas: CategoryDelta[];
    newIssuesCount: number;
    fixedIssuesCount: number;
    comparedAt: Date;
}
/**
 * Pagination options
 */
interface PaginationOptions {
    limit?: number;
    offset?: number;
}
/**
 * Audit query options
 */
interface AuditQueryOptions extends PaginationOptions {
    domain?: string;
    projectName?: string;
    minScore?: number;
    maxScore?: number;
    since?: Date;
    until?: Date;
    status?: AuditStatus;
}
/**
 * Rule result query options
 */
interface RuleResultQueryOptions extends PaginationOptions {
    categoryId?: string;
    ruleId?: string;
    status?: RuleResultStatus;
    pageUrl?: string;
}
/**
 * Issue query options
 */
interface IssueQueryOptions extends PaginationOptions {
    severity?: IssueSeverity;
    categoryId?: string;
    ruleId?: string;
    minPriority?: number;
}
/**
 * Input for creating an audit
 */
interface CreateAuditInput {
    auditId: string;
    domain: string;
    projectName?: string;
    crawlId?: string;
    startUrl: string;
    config?: PartialSeomatorConfig;
    source?: AuditSource;
    engineVersion?: string;
    run?: AuditRunOptions;
    /** Run-level data: caps, override marks and crawl-wide sections */
    extras?: Record<string, unknown>;
}
/**
 * Input for inserting a category result
 */
interface InsertCategoryInput {
    categoryId: string;
    categoryName: string;
    score: number;
    weight: number;
    passCount: number;
    warnCount: number;
    failCount: number;
}
/**
 * Input for inserting a rule result
 */
interface InsertResultInput {
    categoryId: string;
    ruleId: string;
    ruleName: string;
    pageUrl: string;
    status: RuleResultStatus;
    score: number;
    message: string;
    details?: Record<string, unknown>;
    /** Defaults to 1; pass 0 for a not-measured result */
    weight?: number;
    /** Why a not-measured result took no reading */
    reason?: string;
    /** From an advisory rule */
    advisory?: boolean;
}
/**
 * Input for creating an issue
 */
interface InsertIssueInput {
    ruleId: string;
    categoryId: string;
    severity: IssueSeverity;
    title: string;
    description?: string;
    affectedPages: string[];
    fixSuggestion?: string;
}

/**
 * Rule-level differences between two stored audits.
 *
 * Shared by `seomator compare`, the dashboard and the Electron app so they
 * all answer "what changed?" the same way.
 */
/** A rule whose worst status moved, or that appeared or disappeared */
interface RuleChange {
    ruleId: string;
    ruleName: string;
    categoryId: string;
    /** Worst measured status before; null when the rule was not in the previous audit */
    from: RuleResultStatus | null;
    /** Worst measured status now; null when the rule is gone from the current audit */
    to: RuleResultStatus | null;
    /** Message of the worst page in the audit the status came from */
    message: string;
    /** Measured pages that did not pass in the current audit */
    affectedPages: number;
    /** Pages the rule ran on in the current audit */
    totalPages: number;
}
interface RuleDiff {
    /** Worse now than before (pass → warn, pass → fail, warn → fail) */
    regressed: RuleChange[];
    /** Better now than before */
    improved: RuleChange[];
    /** In the current audit but not the previous one (a new rule or a new page type) */
    added: RuleChange[];
    /** In the previous audit but not the current one */
    removed: RuleChange[];
}
/**
 * Diff two audits rule by rule.
 *
 * A rule that was not measured on any page (every row has weight 0) is treated
 * as absent from that audit: it cannot regress or improve, because there was
 * no reading to compare.
 *
 * @param previous - Every result row of the earlier audit
 * @param current - Every result row of the later audit
 */
declare function diffRules(previous: HydratedAuditResult[], current: HydratedAuditResult[]): RuleDiff;

/**
 * Transport-neutral shapes shared by every surface that shows stored audits:
 * the CLI `report` command, the Electron app (over IPC) and the web dashboard
 * (over HTTP). Dates travel as ISO strings so the same object can cross a
 * structured-clone boundary or a JSON one unchanged.
 */

/** One row of the audit list */
interface AuditSummaryDto {
    id: number;
    auditId: string;
    domain: string;
    projectName: string | null;
    startUrl: string;
    overallScore: number;
    pagesAudited: number;
    passedCount: number;
    warningCount: number;
    failedCount: number;
    startedAt: string;
    completedAt: string | null;
    status: AuditStatus;
    /** null for audits stored before 3.4.0 */
    source: AuditSource | null;
    /** null for audits stored before 3.4.0 */
    engineVersion: string | null;
}
/** Everything about the stored audit row itself, without its results */
interface AuditMetaDto extends AuditSummaryDto {
    totalRules: number;
    /** null for audits stored before 3.4.0 */
    run: AuditRunOptions | null;
}
/** A point on a domain's score history, oldest first */
interface ScoreTrendPointDto {
    auditId: string;
    score: number;
    date: string;
    engineVersion: string | null;
}
/** Display metadata for a rule, resolved from the registry at read time */
interface RuleMetadata {
    name: string;
    description: string;
    fix: string;
}
/**
 * A rule as the detail view shows it: one entry per rule, aggregated across
 * pages. Extends `RuleResult` so the existing reporters and the renderer keep
 * working unchanged; the extra fields let a crawl audit say "failed on 3 of
 * 12 pages" instead of listing the same rule twelve times.
 */
interface RuleSummary extends RuleResult {
    ruleName: string;
    /**
     * How much attention this finding deserves relative to the others in its
     * audit; 0 means "not something to fix". Computed server-side, because the
     * weights behind it exist only once the whole rule registry has loaded.
     */
    priority: number;
    /**
     * Score points the audit would gain if this rule passed everywhere it was
     * measured (`rules/points.ts`). The report ranks fixes by it; every
     * finding's points add up to what the score is missing. Absent on payloads
     * from builds before 8.1.
     */
    points?: number;
    totalPages: number;
    measuredPages: number;
    affectedPages: number;
    /** Measured pages where the rule failed, as opposed to warned */
    failedPages?: number;
    notMeasured: boolean;
    samplePages: Array<{
        pageUrl: string;
        status: RuleResultStatus;
        message: string;
    }>;
}
/** A stored audit rebuilt for display */
interface AuditDetail {
    audit: AuditMetaDto;
    /** `categoryResults[].results` entries are `RuleSummary` objects */
    result: AuditResult;
    ruleMetadata: Record<string, RuleMetadata>;
    /**
     * Category weights (summing to 100), so the report can draw each category
     * as wide as it counts without importing the engine. Absent from builds
     * before 8.1.
     */
    categoryWeights?: Record<string, number>;
}
/** One row of the domain overview */
interface DomainSummary {
    domain: string;
    auditCount: number;
    latest: AuditSummaryDto;
    /** Score movement since the previous audit; null when there is no previous one */
    scoreDelta: number | null;
    /** Rules that fail now and did not before; null when there is no previous one */
    regressedRules: number | null;
    /** Rules that failed before and do not now; null when there is no previous one */
    improvedRules: number | null;
    /** Up to the last ten scores, oldest first */
    sparkline: number[];
}
/** Two stored audits compared on demand */
interface StoredComparison {
    current: AuditSummaryDto;
    previous: AuditSummaryDto;
    scoreDelta: number;
    categoryDeltas: CategoryDelta[];
    /** True when both engine versions are known and differ */
    engineChanged: boolean;
    rules: RuleDiff;
}

/**
 * How many findings does an audit have? Two honest answers.
 *
 * The HTML report said 332 and the dashboard said 2,656 for the same audit,
 * and neither said which it was counting. Both were right: one counted rules,
 * the other counted rule-per-page evaluations of them (332 × 8 pages). The
 * defect was never the arithmetic, it was that the number was unlabelled — so
 * two surfaces looked like they disagreed about the same site.
 *
 * There is no single correct total, so this returns both, named. A surface
 * picks the one that matches the thing it is showing: a per-rule list quotes
 * `rules`, a per-page list quotes `evaluations`.
 */

/** Four buckets that sum to the total, by construction */
interface CountLedger {
    pass: number;
    warn: number;
    fail: number;
    notMeasured: number;
    total: number;
}
interface AuditCounts {
    /** One entry per rule — around 332, whatever the page count */
    rules: CountLedger;
    /** One entry per rule per page — 332 × pages */
    evaluations: CountLedger;
    /** Distinct pages carrying at least one measured, non-passing result */
    affectedPages: number;
    /** Pages the audit covered */
    pagesAudited: number;
}
/**
 * Count a live audit result, whose entries are one per rule per page.
 */
declare function countLiveResult(result: AuditResult): AuditCounts;
/**
 * Count from already-aggregated summaries plus the stored evaluation totals.
 *
 * @param summaries - One per rule
 * @param evaluationCounts - Per rule-page totals, as the database counts them
 * @param affectedPages - Distinct affected pages, counted in SQL
 * @param pagesAudited - Pages the audit covered
 */
declare function countFromSummaries(summaries: readonly RuleSummary[], evaluationCounts: CountLedger, affectedPages: number, pagesAudited: number): AuditCounts;
/** Whether a ledger's buckets account for its total */
declare function ledgerSums(ledger: CountLedger): boolean;

/**
 * What to fix first.
 *
 * An audit produces 332 findings and, until now, no surface could say which
 * mattered. The HTML report ordered by severity and then by registry order, so
 * a weight-1 warning sat above a weight-25 one. That is most of why the report
 * is 54,000 pixels tall: nothing could tell it what to put at the top.
 *
 * No new data was needed. The registry already carries a rule weight (13
 * distinct values, 1–25) and every category carries a weight (summing to 100),
 * and multiplying them puts Core Web Vitals, render-blocking resources and
 * missing alt text at the top — which is the right answer for an SEO tool.
 *
 * Requires the rule registry to be loaded: weights come from it, and an
 * unloaded registry makes every finding rank 0. The package entry and the
 * `Auditor` both import `rules/loader.js`, so any real caller has it; a test
 * that reaches this directly must import it too.
 *
 * This is deliberately **server-side only**. Rule weights exist only after
 * `rules/loader.ts` static-imports all 332 rule modules, and `@core` resolves
 * from `ui/`, so importing this from the renderer would pull the entire audit
 * engine into the browser bundle. The computed number travels on `RuleSummary`
 * instead.
 */

/** What the ranker needs to know about one aggregated rule */
interface PriorityInput {
    ruleId: string;
    categoryId: string;
    status: RuleStatus;
    /** Measured pages where the rule did not pass */
    affectedPages: number;
    /** Pages where the rule took a reading */
    measuredPages: number;
    /** `[rules.override]` priority for this rule, when one is set */
    override?: OverridePriority;
}
/**
 * How much attention a finding deserves, relative to the others in its audit.
 *
 * `rule weight x category weight x severity x share of pages affected`.
 * Higher is more urgent; 0 means "not something to fix".
 *
 * Returns 0 for an unknown rule or category — a rule retired since the audit
 * was stored — rather than guessing a weight for something this build no
 * longer defines.
 */
declare function rulePriority(input: PriorityInput): number;
/**
 * Order findings worst-first, deterministically.
 *
 * The tie-break matters more than it looks: 13 rule weights across 20
 * categories collide often — three rules already tie at 150 — and without a
 * total order the long tail falls back to registry order and shuffles between
 * runs. Rule weight, then category weight, then rule id, which is total.
 */
declare function byPriority<T extends PriorityInput>(items: readonly T[]): T[];

/**
 * One score, one verdict.
 *
 * Before this existed the product graded the same audit three different ways: a
 * score of 55 was **D** in the terminal (`banner.ts`, D at ≥50), **F** in the
 * report handed to an LLM (`llm-reporter.ts`, D at ≥60), and "Needs Work" in
 * the HTML report and dashboard — which used a fourth set of boundaries again
 * for its colours. Colour drift is cosmetic; grade drift is the product
 * disagreeing with itself about its own answer.
 *
 * Every surface derives its verdict here. The buckets are the terminal's,
 * because the terminal is the default output.
 */
/** The colour a verdict is drawn in, as a design-token name */
type VerdictToken = 'ink' | 'warn' | 'fail' | 'neutral';
interface Verdict {
    /** Letter grade, printed by the terminal and the machine reporters */
    grade: 'A' | 'B' | 'C' | 'D' | 'F' | '—';
    /** Word label, printed by the visual surfaces */
    label: string;
    /** Design token to colour it with; never a literal */
    colorToken: VerdictToken;
}
/**
 * The verdict for a score.
 *
 * @param score - 0–100, or null when nothing could be measured
 */
declare function scoreToVerdict(score: number | null | undefined): Verdict;
/** The CSS custom property a verdict token maps to */
declare function verdictCssVar(token: VerdictToken): string;

/**
 * Typed failures for an audit run.
 *
 * Every surface that runs an audit (CLI, desktop app, dashboard) needs to
 * tell the user what went wrong in a way they can act on: "the browser is not
 * installed" calls for a different next step than "the site did not answer".
 * The code carries that distinction across process and transport boundaries;
 * the hint says what to do about it.
 */
type AuditErrorCode = 'dns' | 'unreachable' | 'tls' | 'timeout' | 'non-html' | 'http-error' | 'playwright-missing' | 'no-pages' | 'config' | 'private-address' | 'rate-limited' | 'crawl-too-slow' | 'busy' | 'run-not-found' | 'aborted' | 'unknown';
declare class AuditError extends Error {
    readonly code: AuditErrorCode;
    /** What the user can do about it, when there is something */
    readonly hint: string | undefined;
    constructor(code: AuditErrorCode, message: string, options?: {
        cause?: unknown;
        hint?: string;
    });
}
/** The run was cancelled on purpose; nothing is wrong. */
declare class AuditAbortedError extends AuditError {
    constructor(message?: string);
}
/**
 * Whether an error came from an AbortSignal, ours or the platform's.
 *
 * `fetch` rejects with a DOMException named AbortError; `AbortSignal.timeout`
 * with one named TimeoutError, which is not a cancellation. Node's own APIs
 * use the ABORT_ERR code.
 */
declare function isAbortError(error: unknown): boolean;
/**
 * Classify any thrown value as an `AuditError` for display.
 *
 * Already-typed errors pass through. Everything else is matched on the shapes
 * Node, undici and Playwright actually produce.
 */
declare function classifyError(error: unknown): AuditError;

/**
 * A comparison that has been computed but not stored.
 */
type AuditComparison = Omit<HydratedAuditComparison, 'id' | 'comparedAt'> & {
    /** True when both engine versions are known and differ */
    engineChanged: boolean;
    currentEngineVersion: string | null;
    previousEngineVersion: string | null;
};
/**
 * One point of a domain's score history.
 */
interface ScoreTrendPoint {
    auditId: string;
    score: number;
    date: Date;
    /** null for audits stored before 3.4.0 */
    engineVersion: string | null;
}

/**
 * Centralized SQLite database for storing audit results
 *
 * Stored at ~/.seomator/audits.db to enable:
 * - Cross-project analytics
 * - Historical trend tracking
 * - Audit comparisons
 */
declare class AuditsDatabase {
    private db;
    private static instance;
    /** Where this instance's file lives */
    readonly path: string;
    /**
     * Open or create an audits database file
     */
    private constructor();
    /**
     * Get the singleton instance at the global path (`$SEOMATOR_HOME/audits.db`)
     */
    static getInstance(): AuditsDatabase;
    /**
     * Open a database at an explicit path, outside the singleton.
     *
     * For tests and for tools that need a second connection. The caller owns
     * it and must `close()` it.
     */
    static open(dbPath: string): AuditsDatabase;
    /**
     * Close the singleton instance
     */
    static closeInstance(): void;
    /**
     * Get the underlying database instance (for advanced operations)
     */
    getDb(): Database.Database;
    /**
     * Close the database connection
     */
    close(): void;
    /**
     * Get database statistics
     */
    getStats(): {
        audits: number;
        categories: number;
        results: number;
        issues: number;
        comparisons: number;
        dbSizeBytes: number;
    };
    /**
     * Create a new audit
     */
    createAudit(input: CreateAuditInput): HydratedAudit;
    /**
     * Get an audit by its ID (e.g., "2024-01-23-abc123")
     */
    getAudit(auditId: string): HydratedAudit | null;
    /**
     * Get an audit by database ID
     */
    getAuditById(id: number): HydratedAudit | null;
    /**
     * Get the most recent audit for a domain
     */
    getLatestAudit(domain: string): HydratedAudit | null;
    /**
     * Get the previous audit for comparison
     */
    getPreviousAudit(domain: string, beforeAuditId: string): HydratedAudit | null;
    /**
     * List audits with optional filtering
     */
    listAudits(options?: AuditQueryOptions): AuditSummary[];
    /**
     * Complete an audit with final results
     */
    completeAudit(auditId: string, stats: {
        overallScore: number;
        totalRules: number;
        passedCount: number;
        warningCount: number;
        failedCount: number;
        pagesAudited: number;
    }): HydratedAudit | null;
    /**
     * Fail an audit
     */
    failAudit(auditId: string): HydratedAudit | null;
    /**
     * Delete an audit and all associated data
     */
    deleteAudit(auditId: string): boolean;
    /**
     * Get audit count
     */
    getAuditCount(domain?: string): number;
    /**
     * Get unique domains with audits
     */
    getAuditedDomains(): string[];
    /**
     * Insert category results
     */
    insertCategories(auditId: number, categories: InsertCategoryInput[]): number;
    /**
     * Get category results for an audit
     */
    getCategories(auditId: number): HydratedAuditCategory[];
    /**
     * Get a specific category result
     */
    getCategory(auditId: number, categoryId: string): HydratedAuditCategory | null;
    /**
     * Insert rule results
     */
    /** One row per page: a crawl's Link Scores, too many for the extras row */
    insertLinkScores(auditId: number, scores: Record<string, number>): void;
    /** Every value the run's extractions pulled, one row per value */
    insertCustomValues(auditId: number, extractions: Array<{
        name: string;
        pages: Array<{
            url: string;
            values: string[];
        }>;
    }>): void;
    /** A stored audit's extracted values, grouped as the run reported them */
    getCustomValues(auditId: number): Map<string, Array<{
        url: string;
        values: string[];
    }>>;
    /** A stored audit's Link Scores by page URL; empty when it has none */
    getLinkScores(auditId: number): Record<string, number>;
    insertResults(auditId: number, resultInputs: InsertResultInput[]): number;
    /**
     * Get results with filtering (capped at 1,000 rows unless `limit` is given)
     */
    getResults(auditId: number, options?: RuleResultQueryOptions): HydratedAuditResult[];
    /**
     * Every result row of an audit, uncapped. For export, compare and rebuild.
     */
    getAllResults(auditId: number): HydratedAuditResult[];
    /**
     * One aggregated summary per rule, computed in SQL. For display.
     */
    getRuleSummaries(auditId: number): StoredRuleSummary[];
    /**
     * Every page this audit stored results for, in first-seen order.
     */
    getAuditPages(auditId: number): string[];
    /**
     * Get results by rule
     */
    getResultsByRule(auditId: number, ruleId: string): HydratedAuditResult[];
    /**
     * Get results by status
     */
    getResultsByStatus(auditId: number, status: RuleResultStatus): HydratedAuditResult[];
    /**
     * Get results for a page
     */
    getResultsByPage(auditId: number, pageUrl: string): HydratedAuditResult[];
    /**
     * Get failed results
     */
    getFailedResults(auditId: number): HydratedAuditResult[];
    /**
     * Get result counts
     */
    getResultCounts(auditId: number): {
        pass: number;
        warn: number;
        fail: number;
        notMeasured: number;
        total: number;
    };
    /**
     * Get failed rules
     */
    getFailedRules(auditId: number): Array<{
        ruleId: string;
        ruleName: string;
        failCount: number;
    }>;
    /**
     * Insert issues
     */
    insertIssues(auditId: number, issueInputs: InsertIssueInput[]): number;
    /**
     * Get issues with filtering
     */
    getIssues(auditId: number, options?: IssueQueryOptions): HydratedIssue[];
    /**
     * Get issues by severity
     */
    getIssuesBySeverity(auditId: number, severity: IssueSeverity): HydratedIssue[];
    /**
     * Get critical issues
     */
    getCriticalIssues(auditId: number): HydratedIssue[];
    /**
     * Get top priority issues
     */
    getTopPriorityIssues(auditId: number, limit?: number): HydratedIssue[];
    /**
     * Get issue counts
     */
    getIssueCounts(auditId: number): {
        critical: number;
        warning: number;
        info: number;
        total: number;
    };
    /**
     * Generate issues from results
     */
    generateIssuesFromResults(auditId: number): number;
    /**
     * Compute a comparison without storing it
     */
    buildComparison(currentAuditId: number, previousAuditId: number): AuditComparison | null;
    /**
     * Compute and store a comparison (the save path does this once per audit)
     */
    recordComparison(currentAuditId: number, previousAuditId: number): HydratedAuditComparison | null;
    /**
     * Get comparison for an audit
     */
    getComparison(currentAuditId: number): HydratedAuditComparison | null;
    /**
     * Get comparisons for a domain
     */
    getComparisonsByDomain(domain: string, limit?: number): HydratedAuditComparison[];
    /**
     * Get score trend for a domain
     */
    getScoreTrend(domain: string, limit?: number): ScoreTrendPoint[];
}
/**
 * Get the audits database singleton
 */
declare function getAuditsDatabase(): AuditsDatabase;
/**
 * Close the audits database singleton
 */
declare function closeAuditsDatabase(): void;

interface SavedAudit {
    /** Human-facing audit id, e.g. 2026-08-31-a1b2c3 */
    auditId: string;
    /** Database row id */
    id: number;
    /** Domain the audit was filed under */
    domain: string;
    /** The audit this one was compared against, when there was one */
    previousAuditId: string | null;
}
interface SaveAuditOptions {
    projectName?: string;
    config?: SeomatorConfig;
    /** Which surface ran the audit. Defaults to 'cli'. */
    source?: AuditSource;
    /** The options the audit ran with, stored so it can be re-run */
    run?: AuditRunOptions;
    /** Database to write to. Defaults to the global singleton. */
    db?: AuditsDatabase;
    /** How long to keep retrying when another process holds the write lock */
    retry?: BusyRetryOptions;
}
interface BusyRetryOptions {
    /** Total attempts including the first. Default 20 (≈10 s at 500 ms). */
    attempts?: number;
    /** Pause between attempts in milliseconds. Default 500. */
    delayMs?: number;
    /** Injectable pause, for tests */
    sleep?: (ms: number) => void;
}
/**
 * Persist an audit result and its per-rule detail.
 *
 * @param result - The completed audit
 * @param options - Provenance, project name, config and the database to use
 * @returns Identifiers for the stored audit
 */
declare function saveAuditToDatabase(result: AuditResult, options?: SaveAuditOptions): SavedAudit;

/**
 * One audit run, watchable from anywhere.
 *
 * The engine speaks in callbacks, which suits a terminal that prints as it
 * goes but not a UI that can be opened halfway through a run, or two UIs at
 * once. This turns those callbacks into a single bounded state object that
 * subscribers receive on every change and on subscription, so a client that
 * arrives late is immediately correct without any replay.
 *
 * One run at a time. The slot is reserved synchronously, before the first
 * await, so two clicks arriving in the same tick cannot both win it.
 */

/** What a client asks for when starting a run */
interface AuditRunArgs {
    url: string;
    crawl?: boolean;
    maxPages?: number;
    concurrency?: number;
    measureCwv?: boolean;
    mobile?: boolean;
    simulateInteraction?: boolean;
    categories?: string[];
    timeout?: number;
    /** Store the result. Defaults to true, like the CLI. */
    save?: boolean;
    /** `--staging`: waive the noindex and robots.txt caps, crawl past robots.txt */
    staging?: boolean;
    /** `--refresh`: check every external link again instead of using the cache */
    refresh?: boolean;
    /** `--ignore-crawl-delay`: do not wait out the site's robots.txt Crawl-delay */
    ignoreCrawlDelay?: boolean;
    /** `--max-duration`: stop requesting pages after this many seconds */
    maxDuration?: number;
}
/** The same request after validation, safe to hand to the engine */
interface NormalizedRunArgs extends AuditRunOptions {
    url: string;
    save: boolean;
    staging: boolean;
    refresh: boolean;
    ignoreCrawlDelay: boolean;
    /** Seconds; null means the session's own limit */
    maxDuration: number | null;
}
type RunStatus = 'idle' | 'running' | 'complete' | 'error' | 'cancelled';
/** Where a running audit currently is */
type RunPhase = 'starting' | 'crawling' | 'auditing' | 'saving' | 'done';
/** A category as the live view shows it: latest result, plus how many pages contributed */
interface CategoryProgress {
    categoryId: string;
    categoryName: string;
    score: number;
    passCount: number;
    warnCount: number;
    failCount: number;
    notMeasuredCount: number;
    /** Pages this category has been scored on so far */
    pages: number;
}
interface RunError {
    code: AuditErrorCode;
    message: string;
    hint?: string;
}
/**
 * Everything a client needs to render the run, and nothing that grows without
 * bound: categories are keyed by id rather than appended per page, and only
 * the most recent rule results are kept.
 */
interface RunState {
    status: RunStatus;
    /** Identifies this run to clients; not the stored audit id */
    runId: string | null;
    url: string | null;
    args: NormalizedRunArgs | null;
    phase: RunPhase;
    startedAt: string | null;
    finishedAt: string | null;
    /** Crawl discovery, before scoring starts */
    crawl: {
        crawled: number;
        total: number;
        discovered: number;
        maxPages: number;
        currentUrl: string;
        done: boolean;
    } | null;
    /** Page scoring */
    pages: {
        completed: number;
        total: number;
        currentUrl: string | null;
    };
    /**
     * When the first page finished scoring.
     *
     * A projection measured from `startedAt` would fold in the crawl and the
     * browser launch, both of which are one-off costs, and would overstate the
     * remaining time for the whole run. Measuring from the first completed page
     * over the pages completed since gives the steady-state rate.
     *
     * Server-side because SSE hands a late client a snapshot, not a history: a
     * browser that connects halfway through has no way to time what it missed.
     */
    firstPageAt: string | null;
    /**
     * When the most recent page finished.
     *
     * The rate has to be measured over completed work only. Dividing by `now`
     * instead inflates it for as long as the current page is in flight, so the
     * projection counts *up* between completions — 76 seconds remaining becoming
     * 127 while nothing was wrong. A countdown that grows is worse than none.
     */
    lastPageAt: string | null;
    categories: CategoryProgress[];
    recentRules: Array<{
        ruleId: string;
        ruleName: string;
        status: RuleResult['status'];
        message: string;
    }>;
    /**
     * What a long, quiet phase is doing: "Checking 312 external links",
     * "Waiting on example.com, 12 s". Null when the progress bar says enough.
     */
    activity: string | null;
    /** Set once the finished audit has been stored */
    auditId: string | null;
    error: RunError | null;
}
/** What this build can actually do, so a UI does not offer what will not work */
interface Capabilities {
    /** A browser render is available (Core Web Vitals, rendered DOM) */
    browserRender: boolean;
    /** Rendering a second time at a mobile viewport */
    mobileParity: boolean;
    /** Driving a synthetic interaction so INP can be measured */
    simulateInteraction: boolean;
    /** Finished audits can be stored */
    persistence: boolean;
    /** The render reads each image's displayed size (images-oversized-delivery) */
    imageSizing: boolean;
    /** The render runs the accessibility engine */
    accessibilityEngine: boolean;
    /** The render collects JavaScript and CSS coverage (needs the DevTools protocol) */
    codeCoverage: boolean;
}
interface AuditSessionOptions {
    /** Which surface this session belongs to; recorded on stored audits */
    source: AuditSource;
    /** What this build can do. The defaults describe the Playwright engine. */
    capabilities?: Partial<Capabilities>;
    /** Extra engine options, e.g. Electron's own browser fetcher */
    auditorOptions?: Pick<AuditorOptions, 'browserFetcher' | 'respectRobots' | 'network' | 'enableRules' | 'disableRules' | 'ruleOptions' | 'perHostConcurrency' | 'respectCrawlDelay' | 'maxRetryAfterMs' | 'maxDurationMs' | 'externalLinks' | 'custom' | 'urlFilter' | 'delayMs' | 'perHostDelayMs'>;
    /** `[rules.override]`: re-ranks findings before the result is summarized or stored */
    ruleOverrides?: Record<string, RuleOverride>;
    /** Injectable for tests */
    createAuditor?: (options: AuditorOptions) => Auditor;
    /** Injectable for tests */
    saveAudit?: typeof saveAuditToDatabase;
    /** Injectable for tests */
    now?: () => Date;
}
/**
 * Validate and bound a run request.
 *
 * The dashboard accepts these over HTTP, so nothing here may be trusted: the
 * URL must be http(s), the numbers are clamped, and unknown category ids are
 * dropped rather than producing an audit of nothing.
 *
 * @throws Error when the URL is missing or not an http(s) URL
 */
declare function normalizeRunArgs(args: AuditRunArgs, capabilities: Capabilities): NormalizedRunArgs;
/** What a finished run hands back */
interface RunOutcome {
    runId: string;
    result: AuditResult;
    ruleMetadata: Record<string, RuleMetadata>;
    saved: SavedAudit | null;
    /** Set when the audit finished but could not be stored */
    saveError?: string;
}
declare class AuditSession {
    private state;
    private listeners;
    private controller;
    private running;
    private lastOutcome;
    /** When the retained outcome stops being available */
    private retainedUntil;
    /** The args the retained run used, so a save retry records the same thing */
    private retainedArgs;
    readonly capabilities: Capabilities;
    private readonly options;
    constructor(options: AuditSessionOptions);
    /** The current state; always safe to render */
    getState(): RunState;
    /**
     * The most recent finished run, for clients that arrive after it ended.
     *
     * Expires, so a dashboard left open overnight is not holding a 1,000-page
     * result in memory.
     */
    getLastOutcome(): RunOutcome | null;
    /**
     * A run by id: the one in progress, or the retained finished one.
     *
     * @returns Its state, or null when that run is not the one being retained
     */
    getRun(runId: string): RunState | null;
    /** The aggregated result of a retained run, for a client that has to render it */
    getResult(runId: string): RunOutcome | null;
    /**
     * Store a finished run that could not be saved the first time.
     *
     * The Retry save action: same result, same provenance, so a transient
     * failure (a locked database, a full disk since cleared) does not cost the
     * user the audit they just waited for.
     *
     * @returns The stored audit, or null when there is nothing retained to save
     * @throws Whatever the save failed with, so the caller can show it
     */
    persist(runId: string): SavedAudit | null;
    isRunning(): boolean;
    /**
     * Watch the run. The current state arrives immediately, so a client that
     * connects mid-run needs no replay.
     *
     * @returns Unsubscribe
     */
    subscribe(listener: (state: RunState) => void): () => void;
    /**
     * Start a run.
     *
     * The slot is taken synchronously: by the time this returns, a second
     * caller in the same tick already sees the session as busy.
     *
     * @throws Error when a run is already in progress or the request is invalid
     */
    start(args: AuditRunArgs): Promise<RunOutcome>;
    /**
     * Cancel the run in progress. Safe to call when nothing is running.
     *
     * @returns True when a run was actually cancelled
     */
    cancel(): boolean;
    private now;
    private setState;
    private patch;
    /** Fold one category result into the bounded per-category view */
    private recordCategory;
    private run;
}

/**
 * Read-side queries over the audits database, shaped for display.
 *
 * Every function takes the database explicitly so tests and the dashboard can
 * point them at any file. Nothing here writes.
 */

/**
 * List stored audits, newest first.
 */
declare function listAudits(db: AuditsDatabase, options?: AuditQueryOptions): AuditSummaryDto[];
/**
 * Rebuild a stored audit for display.
 *
 * The result has one `RuleSummary` per rule per category, computed in SQL, so
 * a 1,000-page crawl costs the same two queries as a single page. Category
 * scores and counts come from the stored category rows, which were written
 * from the live result, so they match what the run printed. Categories come
 * back in definition order, the way a live audit reports them.
 */
declare function getAuditDetail(db: AuditsDatabase, auditId: string): AuditDetail | null;
/**
 * A domain's score history, oldest first.
 */
declare function getTrend(db: AuditsDatabase, domain: string, limit?: number): ScoreTrendPointDto[];
/**
 * One row per audited domain: its latest audit, how the score moved, and a
 * sparkline. Two queries however many domains there are.
 */
declare function listDomains(db: AuditsDatabase): DomainSummary[];
/**
 * Compare a stored audit with the one before it, or with a named one.
 * Computed on demand; nothing is written.
 */
declare function compareStored(db: AuditsDatabase, auditId: string, againstAuditId?: string): StoredComparison | null;

export { AUDIT_SCHEMA_VERSION, type AssetInfo, AuditAbortedError, type AuditContext, type AuditCounts, type AuditDetail, AuditError, type AuditErrorCode, type AuditMetaDto, type AuditResult, type AuditRule, type AuditRunArgs, type AuditRunOptions, AuditSession, type AuditSource, type AuditSummaryDto, Auditor, type AuditorOptions, AuditsDatabase, type Capabilities, type CategoryDefinition, type CategoryProgress, type CategoryResult, type ConsoleMessageInfo, type CookieInfo, type CoreWebVitals, type CountLedger, type DomainSummary, type FailedRequestInfo, type FigureInfo, type ImageInfo, type InlineSvgInfo, type InvalidLinkInfo, type LinkInfo, type NormalizedRunArgs, type OnCategoryCompleteCallback, type OnCategoryStartCallback, type OnCrawlProgressCallback, type OnPageCompleteCallback, type OnRuleCompleteCallback, type PageSnapshot, type PictureElementInfo, type PriorityInput, type RedirectChainEntry, type RenderDiagnostics, type RuleChange, type RuleDiff, type RuleMetadata, type RuleResult, type RuleStatus, type RuleSummary, type RunError, type RunOutcome, type RunPhase, type RunState, type RunStatus, type ScoreCap, type ScoreTrendPointDto, type SiteContext, type SitemapEntry, type SitemapFetchResult, type SpecialLinkInfo, type StoredComparison, type Verdict, type VerdictToken, byPriority, categories, classifyError, closeAuditsDatabase, compareStored, countFromSummaries, countLiveResult, createAuditor, diffRules, getAllRules, getAuditDetail, getAuditsDatabase, getCategoryById, getCategoryIds, getRuleById, getRuleCount, getRulesByCategory, getTrend, isAbortError, ledgerSums, listAudits, listDomains, normalizeRunArgs, rulePriority, saveAuditToDatabase, scoreToVerdict, verdictCssVar };

export type { AuditComparison, AuditCoverage, AuditExtras, AuditGate, AuditQueryOptions, AuditSessionOptions, AuditStatus, AuditSummary, BusyRetryOptions, CategoryDelta, CiConfig, CodeCoverage, CompletionState, CrawlDelayNotice, CrawlProgress, CrawlWaiting, CrawledPage, CrawlerConfig, CreateAuditInput, CustomConfig, CustomExtractConfig, CustomExtractResult, CustomResults, CustomSearchConfig, CustomSearchResult, DiscoverySource, ExternalLinkCheck, ExternalLinksConfig, ExternalLinksExtras, ExternalLinksOptions, HydratedAudit, HydratedAuditCategory, HydratedAuditComparison, HydratedAuditResult, HydratedIssue, InboundEdge, InsertCategoryInput, InsertIssueInput, InsertResultInput, IssueQueryOptions, IssueSeverity, LinkScoreSummary, NetMode, NotMeasuredReason, OutputConfig, OverridePriority, PaginationOptions, PartialSeomatorConfig, PlaywrightFetchResult, ProbeFamily, ProjectConfig, RenderOptions, RenderProbe, ResourceCoverage, RuleOptionSpec, RuleOptionValues, RuleOverride, RuleOverrideMark, RuleResultQueryOptions, RuleResultStatus, RulesConfig, SaveAuditOptions, SavedAudit, SchemaNodeSummary, ScoreTrendPoint, SeomatorConfig, SitePageInfo, SitemapDocument, SitemapGap, SnapshotHeading, StatusCache, StoredRuleSummary, UrlFailure, UrlFilterOptions, UrlInfo, UrlRequest, UrlService, UrlServiceOptions, UrlVerdict };
