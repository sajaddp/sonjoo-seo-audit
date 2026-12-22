---
title: AI-friendly documentation
description: Find Sonjoo documentation as Markdown, use llms.txt and the heading map, and ask assistants for versioned answers with sources.
---

Give an assistant a single Markdown page when the task is specific. Use the documentation index for a broader task or the heading map when the answer needs an exact section.

## Choose a machine-readable source

- [`llms.txt`](/sonjoo-seo-audit/llms.txt) helps an agent choose a topic from a curated index.
- The [documentation map](/sonjoo-seo-audit/docs_map.md) links to individual headings for precise citations.
- The [audit rule catalog as Markdown](/sonjoo-seo-audit/features/rules.md) lists rule categories. Follow a category to look up what an exact rule ID measures and what evidence it needs.
- **View as Markdown** opens the current page at a stable Markdown URL.
- **Copy as Markdown** copies the same text for pasting into an assistant.

The machine-readable files contain documentation. For audit evidence, use a [Sonjoo report export](/sonjoo-seo-audit/cli/exports/).

## Ask for an answer with a source

Attach or link the [CLI exit code page as Markdown](/sonjoo-seo-audit/cli/exit-codes.md) and use a prompt like this.

```text
Use this Sonjoo documentation to answer: Can exit code 1 still produce a JSON report?
State which Sonjoo version or compatibility information the source provides.
Cite the canonical page URL and the section heading that supports your answer.
If the source is missing a detail, say what remains unverified.
```

For a finding from an audit report, include the rule ID, affected URL, evidence, and coverage. See [Review reports with AI](/sonjoo-seo-audit/ai/review-reports/).

## Verify a citation

Open the canonical URL from the Markdown file and follow the cited heading. In the example above, check whether the answer distinguishes a failed gate from a command that stopped before writing a report. Compare the command options with the help for your installed binary. If a page gives no version, record the version you tested and keep that observation separate from the documentation citation.
