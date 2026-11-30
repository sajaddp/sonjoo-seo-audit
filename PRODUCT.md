# Sonjoo

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

SEO specialists, site owners, and developers use Sonjoo to diagnose technical issues, verify fixes, and monitor audits over time.

## Product purpose

Run an audit of a web page, linked pages, or an explicit URL list. Find issues in the fix queue, inspect the evidence behind a finding, and open comparable reports to see what changed.

## Value proposition

Use the [Value Proposition Design framework](https://www.strategyzer.com/library/value-proposition-design-book-summary) to evaluate changes against a specific user task, the cost or uncertainty that slows it down, and the outcome that user needs. The scenarios below are product hypotheses. Check workflow changes with representative runs and validate the priorities with users when feedback is available.

| User | Job | Pain to relieve | Outcome to support |
| --- | --- | --- | --- |
| Site owner | Start an audit and decide what to fix first | Unclear crawl scope and an undifferentiated list of warnings | Choose a scope and reach the prioritized fixes for the resulting audit |
| SEO specialist | Verify a fix across runs | Score differences can reflect changed URLs, coverage, or settings | Compare evidence and inspect measurement differences before interpreting a change |
| Developer | Reproduce and resolve a finding | An aggregate rule failure does not identify the affected page or its evidence | Open the affected URL, inspect the rule evidence, and share a link or export |
| Site operator | Monitor recurring checks | A paused, missed, or failed crawl can look like a current report | See the next scheduled run and its most recent outcome, with a way to recover |

## Operating context

The desktop launcher opens a local web workspace. The embedded interface and HTTP API share the Rust engine and local SQLite history with the command-line tool. The workspace supports temporary results and saved reports. Scheduled crawls run while Sonjoo is running.

## Capabilities and constraints

- Sonjoo fetches and crawls websites directly. Optional Chromium rendering enables measurements that need a browser.
- The scope, measurement coverage, and evidence describe what was observed during a particular audit. Keep unavailable and unmeasured results visible in context.
- The local answer check looks for a relevant passage on the audited entry page. Its result describes the passage Sonjoo found.
- Report history, rule evidence, comparisons, URL inventories, and exports come from actual audits.

## Brand commitments

Keep the Sonjoo name, existing mark, direct language, and local operation.
