---
title: Frequently asked questions
description: Get direct answers about Sonjoo setup, audit scope, coverage, CI exit codes, API authentication, and what AEO and GEO results measure.
---

Use these answers to choose an audit workflow and find the relevant Sonjoo reference.

## Do I need an account or an API key?

Sonjoo audits run on your machine. Install the CLI or open the local dashboard to get started. The local HTTP API uses its own per-process token, which Sonjoo creates at startup. [Install Sonjoo](/sonjoo-seo-audit/start/install/) · [Authenticate local API requests](/sonjoo-seo-audit/api/authentication/)

## When should I use a page audit or a crawl?

Use a page audit to inspect one URL. Use a bounded crawl to follow internal links and find patterns across pages. Use the resumable crawl command for work you may need to continue later. [Audit and crawl guide](/sonjoo-seo-audit/guides/audit-and-crawl/)

## What does coverage mean in Sonjoo?

Crawl coverage reports measured pages against attempted pages. Rule coverage explains which individual checks ran and why others could not measure a result. Check both when interpreting the score. [Findings and coverage](/sonjoo-seo-audit/guides/reports-and-coverage/)

## Can exit code 1 still produce a JSON report?

Yes. Exit code `1` means the audit did not pass a CI gate, such as a score or coverage threshold. If Sonjoo wrote a report, retain it and inspect its `gate` and evidence. [CLI exit codes](/sonjoo-seo-audit/cli/exit-codes/)

## Where does the local API token come from?

`sonjoo serve` writes its port and token to `serve.json` in `SONJOO_HOME`, or to `~/.sonjoo/serve.json` by default. Send the token as the `X-Sonjoo-Token` request header. [Local API authentication](/sonjoo-seo-audit/api/authentication/)

## How do I resume an interrupted crawl?

Pass the existing crawl ID to `sonjoo crawl --resume`. Keep the original crawl output directory when the first run specified one. [Crawl and resume guide](/sonjoo-seo-audit/guides/audit-and-crawl/)

## Does an unmeasured check count as a pass?

An unmeasured check lacks the evidence to determine an outcome, so treat its reason as part of the result. Examples include a missing render or a failed fetch. [Findings and coverage](/sonjoo-seo-audit/guides/reports-and-coverage/)

## Why is my audit score unavailable?

**No score** means there were no usable scoring measurements. **Insufficient evidence** means the report cannot support an overall point headline. It still shows a conservative lower bound when supported by a valid interval and scoring evidence. [Understand score reliability](/sonjoo-seo-audit/guides/reports-and-coverage/#understand-score-reliability)

## Does Sonjoo measure rankings or AI citations?

Sonjoo measures local audit evidence such as crawler access and visible answer passages. Check live rankings, indexing, and AI citations in the relevant service. [Interpret AEO and GEO results](/sonjoo-seo-audit/resources/best-practices/#interpret-aeo-and-geo-results)

## How can I give an assistant an existing report?

Provide your JSON or AI-readable text export and ask the assistant to cite rule IDs, affected URLs, and evidence from the file. [Review Sonjoo reports with AI](/sonjoo-seo-audit/ai/review-reports/)
