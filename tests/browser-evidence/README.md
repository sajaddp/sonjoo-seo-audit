# Native browser verification

The recorded comparison ran actual native Chromium and the actual source at
the comparison release against the same fixture
URL. Both drivers used the same explicitly selected Chromium executable.

Each rendered case compares ten fields exactly: desktop HTML, mobile HTML, axe
violations, image sizing, JavaScript coverage, CSS coverage, asset metadata,
page errors, console messages, and failed requests. Baseline covers JavaScript
hydration, a worker, POST initialization and trusted synthetic interaction.
Diagnostics covers a redirect, missing image, console output and thrown error.
Cookies covers redirect cookies, multiple Set-Cookie headers and authenticated
JavaScript initialization in independent desktop and mobile contexts.

CWV values are retained without normalizing timings. The pinned web-vitals
attribution collector sometimes omits INP on newer Chromium. In that case the
native driver uses actual Event Timing entries with nonzero interaction IDs and
records `diagnostics.metricSources.inp`. This is an intentional correctness
improvement; numerical CWV timing equality is not claimed.

Run the native checks with a local Chromium installation:

```sh
SEO_AUDIT_CHROMIUM=/path/to/chromium SEO_AUDIT_BROWSER_TESTS=1 cargo test --locked --test browser_live
```

The comparison source and commands are preserved in the [verified checkpoint](https://github.com/sajaddp/seo-audit-with-rust/tree/90b85399bf70da291864ffb56883c6602494b5d6).

The lifecycle benchmark checks context disposal after every one of 100 captures
in a reused browser. A separate test checks observed child process exit and
profile removal. Other tests exercise three parallel contexts, cancellation in a
shared browser, bounded CDP handshakes, and mobile failure preserving desktop
evidence. Deadline CLI reports compare complete coverage, crawl metadata, score
and completion state; already active renders finish while queued URLs remain
unfetched, matching the reference scheduler.

Live sentinel tests cover unrelated private iframe, fetch, WebSocket and
blob-worker attempts. Browser networking uses DNS-pinned Rust fulfillment with
a stricter private-origin policy. Unusual browser-native protocols have not
been exhaustively audited. Request/response bodies are bounded. Browser
requests are fulfilled synchronously within each page's CDP loop, which can
influence timing relative to direct Playwright networking.
