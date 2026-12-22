---
title: Run your first SEO audit
description: Audit one URL in the Sonjoo dashboard or CLI, inspect evidence for a missing HTML title, and find the affected URL in the report.
---

Start with one URL you want to inspect. Sonjoo checks the fetched page and reports findings, supporting evidence, and which rules it could measure. [Install Sonjoo](../install/) before following either path below.

## Audit a page in the dashboard

1. Start `sonjoo serve --no-open` and open `http://127.0.0.1:7360/`.
2. Use the form on **Home** or select **New audit**. Choose **Single page** and enter the target URL. To audit a fixed set of pages, select **URL list** and paste URLs or import a CSV.
3. Leave **Without Search Console** selected for a standalone audit. Review **Run plan** and select **Run audit**. Follow the run in **Activity**.
4. When the report opens, check **Summary → Rule coverage** to see what Sonjoo measured. Open **Issues** and select a finding to see the evidence and suggested fix.

## Audit a page from the terminal

Replace the example URL with a page you want to audit. This command writes a JSON export and keeps the run out of saved audit history. Check the [exit code reference](../../cli/exit-codes/) if your shell reports a failure.

~~~sh
sonjoo audit https://example.com/ --no-save --format json --output audit.json
~~~

## Read the title finding

To reproduce a known failure, run the fixture from a Sonjoo repository checkout in a separate terminal. It uses Python 3 and listens on loopback.

~~~sh
python3 tests/fixtures/sites.py --port 18765
~~~

In an empty working directory, run this title-only audit. Its score threshold is zero so you can inspect the finding independently of the gate.

<!-- docs-test:title-finding -->
~~~sh
target="${SONJOO_DOCS_TARGET:-http://127.0.0.1:18765}"
cat > title-only.toml <<'TOML'
[rules]
enable = ["core-title-present"]
TOML
sonjoo audit "$target/healthy?remove-title=1" --config title-only.toml --no-save \
  --fail-under 0 --format json --output audit.json
~~~

Under `categoryResults[].results[]`, find `ruleId: "core-title-present"`. The row has `status: "fail"`, `details.found: false`, and a `details.pageUrl` that ends with `/healthy?remove-title=1`. The fixture intentionally serves the page without a `<title>` element. The dashboard uses `reportSummary.repairQueue`, where this rule has one affected URL.

Continue to [Read findings and coverage](../../guides/reports-and-coverage/) to see how to interpret more complex reports.
