# Sonjoo sample crawl report

These four exports come from one saved model-11 audit of the repository's synthetic loopback fixture. The run selected Core and Links and measured four of four attempted URLs. The measured-subset score is provisional because the run selected only part of the scoring scope. The loopback-link findings identify the fixture address. Timestamps and timings record the sample run.

| Export | Use it to |
| --- | --- |
| [HTML](crawl-report.html) | Download and review offline in a browser. |
| [JSON](crawl-report.json) | Read structured findings and coverage. |
| [Markdown](crawl-report.md) | Review or quote findings in a ticket. |
| [AI-readable text](crawl-report.txt) | Give an assistant an evidence-focused export. |

Start with `links-broken-internal`. The fixture page `/broken` contains a link to `/gone`, which returns HTTP 404. Point the link on `/broken` to a working URL or remove it. In the saved JSON export, find the rule in `result.reportSummary.repairQueue`, then open the row under `result.categoryResults[].results[]` for the URL and status evidence. A live CLI export exposes these fields at the top level.

## Run the same crawl locally

With the current Sonjoo CLI and Python 3 installed, start the fixture from the repository root in a terminal.

```sh
python3 tests/fixtures/sites.py --port 18765
```

Run this command from a separate shell in an empty working directory.

```sh
cat > sample.toml <<'TOML'
[crawler]
per_host_concurrency = 1
per_host_delay_ms = 0
delay_ms = 0

[external_links]
enabled = false
TOML

sonjoo audit http://127.0.0.1:18765/crawl --crawl --max-pages 4 --max-duration 30 \
  --concurrency 1 --categories core,links --config sample.toml \
  --fail-under 0 --no-save --format json --output crawl-report.json
```

Compare the four-page coverage and the `links-broken-internal` evidence. To generate a different format, replace `json` with `html`, `markdown`, or `llm`, and change the output extension.

## Reproduce the dashboard screenshot

1. Replace `--no-save` with `--save` in the audit command above. Run it and open **Reports** in the same Sonjoo workspace.
2. Open the saved crawl and select **Architecture → Link distance**. Follow the arrows from `/crawl` through `/broken` to `/gone`.
3. Select `/gone`. **Recorded link check** shows **HTTP 404**. The four-page limit left this fifth URL outside the page audit, so the inspector also shows **Not fetched**.

Use **Export report** to download other formats from this saved audit, or call the [saved-audit export route](https://sajaddehshiri.ir/sonjoo-seo-audit/api/reference/#routes). [Report interpretation guide](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/)
