# Crawl investigation

## Exclude individual links

Set `crawler.exclude_link_selectors = ["nav", "footer", "a.filter"]` in TOML or
enter one CSS selector per line in the profile's URL filters. A match on the
anchor itself or any ancestor skips that occurrence before deduplication in
HTTP and rendered discovery. Other occurrences, canonical links, seeds and
sitemaps remain eligible under the normal URL and robots rules. This does
not change the HTML inspected for SEO checks. Use up to 32 selectors of 512
bytes each. The report's `extras.linkExclusions` retains the active rules,
occurrence count and up to 25 examples across documents.
