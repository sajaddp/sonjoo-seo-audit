# HTTP, crawl and sitemap acceptance

Reference: `seo-skills/seo-audit-skill` at `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c`.

The implementation follows `src/net/{fetch,url-service,policy,address}.ts`, `src/crawler/{crawler,fetcher,robots,url-filter,sitemap}.ts` and their upstream tests. `scripts/generate-network-oracle.mjs` bundles and executes those actual pinned modules against local HTTP fixtures and refuses a different upstream commit. Its 76 source cases cover status probes and exact request sequences, connection refusal, forbidden ports in three modes, complete crawl records/depth/coverage, query normalization, robots groups/delays, sitemap metadata, Retry-After dates and full sitemap document/source/gap inventories. JavaScript Maps are explicitly projected into JSON objects so their evidence is retained.

Regenerate and replay:

```sh
node scripts/generate-network-oracle.mjs ../reference
cargo test --test transport_crawler
cargo test --lib context::
cargo clippy --all-targets -- -D warnings
```

The final transport integration suite passes 36 real HTTP tests. Beyond the source cases, it checks concurrent singleflight, actual global/per-host connection limits, paused-host fairness, retry exhaustion, host abandonment, deadline coverage, resume frontiers, source-compatible snapshots, compressed prefixes and Content-Range evidence, gzip sitemap payloads, ten-child and 50,000-entry bounds, duplicate URLs, and an 11 MiB sitemap accepted under the sitemap's 50 MiB limit. Configuration tests count requests so disabled rules issue no hidden probes. A raw header-values regression also checks that explicit Accept/Accept-Encoding values replace defaults and ranged prefixes replace an explicit Range, with exactly one header of each name.

A direct parallel-worker gate test asserts at least 40 ms between monotonic start grants, including workers whose reserved slots are already late. A separate real HTTP crawl uses a 200 ms crawl-delay, verifies four page requests and the exact report notice, and asserts at least 600 ms elapsed. Server receive-time gaps are not the reference contract: DNS, runtime and handler scheduling can compress arrivals even when fetch-call starts are paced correctly.

Cancellation tests genuinely stall response headers and partially received bodies with a 300-second request timeout. Cancellation must return within 500 ms and the server must observe socket EOF. Separate 100 ms header/body deadlines must close the connection. A local UDP DNS server deliberately withholds its answer; cancellation must stop that actual lookup within 500 ms. HTTP and DNS use asynchronous I/O without detached blocking resolver/request workers.

The caller's budget is independent of cancellation of the entire audit. A HEAD 404 followed by an abandoned GET confirmation propagates abandonment and evicts the pending memo; it cannot turn the partial HEAD result into a cached broken link. Exponential fallback and parsed Retry-After waits both obey the URL service's configured maximum. Actual HTTP tests use zero/10 ms caps with a 30-second fallback base and verify all four HEAD/GET attempts finish within the caller budget.

DNS answers are reused until their authoritative positive TTL; negative answers require a positive SOA negative TTL. Transient failures, timeouts and cancellation are not put in that cache. Every reused answer still goes through the active connection policy. A and AAAA records are queried in parallel so one public address cannot hide a private address in the other family. An actual UDP DNS fixture verifies mixed-family refusal. Independent tests cover private-address rejection after cache reuse, open mode, expired-negative replacement through the system hosts file and a public entry later resolving private. Auto entry trust is decided once; a DNS change cannot grant new private trust.

## Intentional security and reliability differences

- Environment HTTP proxies are disabled so the address checked by the guard is the address used by the connection.
- Private entry pins authorize their specific hostname and resolved addresses. Another hostname sharing the same IP does not inherit that authorization.
- Browser subrequests to private destinations must match the entry origin or an explicitly traversed entry redirect origin. An unrelated private port is rejected. Explicit open mode and host allowlists remain available.
- URL credentials are rejected and credential URLs are not added to the crawl frontier.
- Saved native crawl snapshots omit raw Set-Cookie, Cookie and authorization headers. Safe cookie attribute metadata is retained and restored, preserving cookie findings without secret cookie values. Upstream stored crawls remain readable; additive safe metadata is ignored by upstream.
- Native resume extends the upstream CLI, which warns that resume is unsupported. Snapshots retain its plain JSON StoredCrawl fields and add frontier/depth/discovery metadata.
- Crawl pacing rechecks actual start times to prevent late scheduled workers from starting in a burst. Deadline checks also run after waiting for a slot.

These differences are deliberate and are not claimed as identical upstream behavior. Benchmark measurements belong to the integration acceptance report; no speed improvement is inferred merely from the presence of a cache.

## Retry-After parser boundary

The parser supports relative seconds, RFC 1123/RFC 850/asctime HTTP dates, ISO timestamps/dates and the three verified V8 legacy tokens `-1`, `+1` and `1.`. Those tokens mean January 1, 2001 at local midnight. Nine pinned-source oracle cases use three fixed clocks in UTC; a separate offset test verifies local-midnight semantics.

The native parser does not implement V8's entire permissive grammar for arbitrary malformed date strings, such as every informal month-name spelling, separator combination or numeric date form that `Date.parse` may accept. Unsupported nonstandard values use the normal invalid Retry-After fallback. This is a remaining parser compatibility boundary, not exhaustive V8 date parsing parity.
