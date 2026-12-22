---
title: Sonjoo audit glossary
description: Find definitions of Sonjoo report terms including rule ID, evidence, coverage, run ID, audit ID, advisory findings, AEO, and GEO.
---

Use these definitions when reading a report or exchanging results between the CLI, local HTTP API, and MCP.

## Rule ID

A stable identifier such as `core-title-present` for an audit check. Use it to match findings, look up evidence, or run `sonjoo explain core-title-present`.

## Evidence

Observed data supporting a finding, such as a missing element, status code, response header, or URL. Include the evidence when sharing a result or asking someone to fix it.

## Coverage

For a crawl, the measured pages out of attempted pages. Rule coverage separately reports which checks were measured and gives reasons for gaps. See [Findings and coverage](/sonjoo-seo-audit/guides/reports-and-coverage/).

## Unmeasured

A check that lacks the evidence or prerequisites required for a result. Inspect its reason to find out what additional data or rendering it needs.

## Advisory finding

A finding presented for review outside scored failures and warnings. Use its evidence to decide whether action is relevant to your site.

## Run ID

The identifier for an execution and its progress in the local HTTP API or MCP. The HTTP API returns it as `runId` when starting an audit.

## Audit ID

The identifier for a saved report in audit history. Use it to retrieve saved evidence or compare audits. See [Runs and findings](/sonjoo-seo-audit/api/runs-and-findings/).

## CI gate

A threshold that determines whether a CLI audit succeeds for automation. It can incorporate score, crawl coverage, and rule-level failures. See [CI gates](/sonjoo-seo-audit/guides/ci-gates/).

## AEO

Answer engine optimization. In Sonjoo, the local answer check finds text relevant to a question and reports the passage and missing terms when available.

## GEO

Generative engine optimization. Sonjoo checks observable signals such as robots directives for supported AI crawlers. See [Interpret AEO and GEO results](/sonjoo-seo-audit/resources/best-practices/#interpret-aeo-and-geo-results).

## Lab performance

Performance observed in a controlled browser run. Field data describes actual user visits under their own network, device, and browser conditions.
