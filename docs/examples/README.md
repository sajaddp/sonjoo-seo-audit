# Sonjoo sample crawl report

These four exports are a saved dashboard audit of the repository's synthetic loopback fixture from Sonjoo 0.1.0. The run selected the Core and Links categories and measured four of four attempted pages. Since the fixture uses loopback URLs, the localhost-link finding is expected. The exported timestamps and timings record the original run. Whitespace in the HTML export is normalized for version control.

| Export | Use it to |
| --- | --- |
| [HTML](crawl-report.html) | Download and review offline in a browser. |
| [JSON](crawl-report.json) | Read structured findings and coverage. |
| [Markdown](crawl-report.md) | Review or quote findings in a ticket. |
| [AI-readable text](crawl-report.txt) | Give an assistant an evidence-focused export. |

Start with `links-broken-internal`. The fixture page `/broken` contains a link to `/gone`, which returns HTTP 404. Point the link on `/broken` to a working URL or remove it. In the saved JSON export, find the rule in `result.reportSummary.fixQueue`, then open the row under `result.categoryResults[].results[]` for the URL and status evidence. A live CLI export exposes these fields at the top level. The AI-readable export summarizes results and can omit details; use the JSON for the exact target and HTTP status. In the dashboard, **Crawl Explorer** shows the URL inventory and inlinks. The report describes the attempted scope and the selected rules.

## Run the same crawl locally

With the current Sonjoo CLI and Python 3 installed, start the fixture from the repository root in a terminal.

```sh
python3 tests/fixtures/sites.py --port 18765
```

Run this command from a separate shell in an empty working directory.

```sh
sonjoo audit http://127.0.0.1:18765/crawl --crawl --max-pages 4 --max-duration 30 \
  --concurrency 1 --categories core,links --no-save --format json --output crawl-report.json
```

The commands reproduce the scenario with your installed version. Compare the four-page coverage and the `links-broken-internal` evidence. To generate a different format, replace `json` with `html`, `markdown`, or `llm`, and change the output extension. To export multiple formats from one run, save the crawl and use **Export report** in the dashboard or the [saved-audit export endpoint](https://sajaddehshiri.ir/sonjoo-seo-audit/api/reference/#routes). See the [report interpretation guide](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/) before comparing results across runs.
