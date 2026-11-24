# Native browser verification

The verification scripts run actual native Chromium and the actual source at
SEOmator commit `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` against the same fixture
URL. `browser_reference.mjs` compiles and calls the pinned Playwright fetcher;
`reference_browser_cli.mjs` runs its built CLI. Their only substitution is the
explicit Chromium executable used by both drivers.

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

Reproduce after installing the reference dependencies:

```sh
export SEO_AUDIT_CHROMIUM=/path/to/chromium
export SEO_AUDIT_BROWSER_TESTS=1
# Isolated environments unable to run the Chromium sandbox only:
# export SEO_AUDIT_CHROMIUM_NO_SANDBOX=1
SEO_AUDIT_BROWSER_CAPTURE=/tmp/native-browser.json \
SEO_AUDIT_BROWSER_REDIRECT_CAPTURE=/tmp/native-diagnostics.json \
SEO_AUDIT_BROWSER_COOKIE_CAPTURE=/tmp/native-cookies.json \
cargo test --test browser_live -- --nocapture
python3 tests/compare_browser.py /tmp/native-browser.json ../reference "$SEO_AUDIT_CHROMIUM" tests/browser-evidence/baseline
python3 tests/compare_browser.py /tmp/native-diagnostics.json ../reference "$SEO_AUDIT_CHROMIUM" tests/browser-evidence/diagnostics
python3 tests/compare_browser.py /tmp/native-cookies.json ../reference "$SEO_AUDIT_CHROMIUM" tests/browser-evidence/cookies
cargo test --lib browser::tests -- --nocapture
SEO_AUDIT_BROWSER_STRESS_TESTS=1 cargo test --lib browser::tests::hundred_page -- --nocapture
cargo build
python3 tests/browser_deadline.py --chromium "$SEO_AUDIT_CHROMIUM"
```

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
