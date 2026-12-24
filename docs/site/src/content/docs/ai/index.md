---
title: Build with AI and Sonjoo
description: Give an AI assistant Sonjoo documentation and audit evidence, install the Sonjoo agent skill, or connect Sonjoo over local MCP.
tableOfContents: false
---

Use Sonjoo with a coding assistant to run a scoped SEO audit, review an existing report, or turn a finding into a fix.

## Choose a workflow

- **[AI-friendly documentation](ai-friendly-documentation/)**
  Give an assistant Markdown or an exact source to cite.
- **[Install the agent skill](agent-skills/)**
  Run Sonjoo from the agent inside your project.
- **[Connect with MCP](mcp/)**
  Give a local MCP client access to Sonjoo's audit tools.
- **[Review a report with AI](review-reports/)**
  Summarize or triage findings from a report you already have.

## Give the assistant the right context

For a new audit, give the assistant the URL, page limit, chosen mode, and permission to run it.

For a report review, share the export and ask for rule IDs, affected URLs, and evidence from the file.

## Try a review without crawling a site

Download the [sample crawl report](../guides/reports-and-coverage/#inspect-a-sample-crawl-report) in JSON format. Attach it to the conversation and give the assistant this task.

> Use only the attached report. Find the broken internal link. Identify the page containing it, the destination, the HTTP response and the rule ID. Was the destination itself audited? Show the evidence for your answer.

The source path is `/broken`. The link check received HTTP 404 for `/gone`. The crawl stopped at four pages, so the report has a link check for the destination without a full page audit for it. If the answer claims that Sonjoo measured the destination’s title or headings, ask for the corresponding page result.

## Check a proposed fix

For a real report, remove sensitive query strings and private data before sharing it. Keep a consistent placeholder for each redacted URL so the assistant can still match sources to destinations. Ask it to locate the link in your template and explain which pages use that template. After reviewing the edit, repeat the audit with the same scope and check that the source page was measured again.
