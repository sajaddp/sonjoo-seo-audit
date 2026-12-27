# Full JSON export size for issue #191

A five-page crawl produced 2,010 findings across 402 rules. The original
direct JSON occupied 1,088,317 bytes. Of these, 414,421 bytes were formatting
whitespace. In compact JSON, category results accounted for 624,784 bytes,
extras for 26,268 and the report summary for 20,269.

The report already stores the configuration, crawl inventory and summary
once per result. The saved envelope also exposes history metadata, including
a 460-byte copy of the run configuration, and a 49,444-byte rule catalog.
These fields support independent consumers of the envelope and its result.
Equal observations on different pages are not necessarily site-wide data.
For example, the five crawler access lists matched on this fixture, but
robots directives can differ by path. Keep each finding self-contained
with its rule, status, message, evidence and page URL.

## Measurements

| Output | Original bytes | Compact bytes | Reduction |
| --- | ---: | ---: | ---: |
| Direct JSON, two runs on the same fixture | 1,088,317 | 673,872 | 38.1% |
| Saved JSON, same audit ID | 1,221,491 | 724,611 | 40.7% |
| Saved JSON.gz, same audit ID | 108,852 | 82,859 | 23.9% |

Both builds exported the same stored audit. After decoding, the complete
objects were equal, including the 2,010 URL associations. The live report
matched the saved result in each run. Fresh runs have different ports and
timings. Removing whitespace from the original live file alone gave
673,896 bytes. Both writers still stream findings. No schema change or
client-side lookup is required.

For a larger streaming check, repeating the fixture with 100 pages and
exporting the same saved audit yielded 22,007,969 bytes before and 12,884,477
after (41.5% smaller). The decoded objects matched across all 40,200 findings
and 100 URLs. Linux `wait4` measured peak RSS of 45,132 and 44,468 KiB for
the two CLI export processes. This single observation covers export only,
not the crawl or a fixed memory target.

## Reproduce

Build the CLI at `3d6e823` and the updated revision with
`cargo build --locked --bin sonjoo` (Rust 1.100.1, Linux x86_64). Start the repository fixture with
`python3 tests/fixtures/crawl_benchmark/generator.py serve healthy 5`.
In a clean directory, set `URL` to its loopback origin with a trailing slash,
and `OLD` and `NEW` to the absolute binary paths.

~~~bash
export SONJOO_HOME="$PWD/home"
cat > sonjoo.toml <<'TOML'
[crawler]
concurrency=2
per_host_concurrency=2
delay_ms=0
per_host_delay_ms=0
[external_links]
enabled=false
TOML
"$OLD" audit "$URL" --crawl --save --format json --output direct.json \
  --max-pages 5 --no-discover-sitemaps --fail-under 0 --config sonjoo.toml
id=$("$OLD" report --list --format json | jq -r '.[0].auditId')
for fmt in json json.gz; do
  "$OLD" report "$id" --format "$fmt" > "before.$fmt"
  "$NEW" report "$id" --format "$fmt" > "after.$fmt"
done
wc -c direct.json before.* after.*
python3 - <<'PY'
import gzip, json
original = json.load(open("before.json"))
assert original["result"] == json.load(open("direct.json"))
assert original == json.load(open("after.json"))
for name in ("before.json.gz", "after.json.gz"):
    assert original == json.load(gzip.open(name))
rows = [r for c in original["result"]["categoryResults"] for r in c["results"]]
assert len(rows) == 2010
assert len({r["details"]["pageUrl"] for r in rows}) == 5
PY
~~~

Repeat the audit with the new CLI in a fresh directory to compare live files.
