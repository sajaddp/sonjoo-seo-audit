# Sonjoo: Free, open-source SEO audit tool and website crawler

[![Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/sajaddp/sonjoo-seo-audit/actions/workflows/checks.yml)
[![M8ven Live Monitored](https://m8ven.ai/badge/mcp/sajaddp-sonjoo-seo-audit-apecdq?variant=verified)](https://m8ven.ai/mcp/sajaddp-sonjoo-seo-audit-apecdq?s=readme)

Sonjoo helps SEO professionals, site owners, and developers find technical SEO issues, see which URLs are affected, and decide what to fix first. Audit one page, crawl internal links, or check a list of URLs. Sonjoo runs locally and is free under the [MIT License](LICENSE). Audits require no Sonjoo account or third-party API key.

**[Check GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases)** · [Dashboard](#dashboard) · [CLI, API, and CI](#cli-api-and-ci) · [Agent Skills and MCP](#use-audit-reports-with-an-ai-assistant) · [Sample reports](#sample-reports) · [Documentation](https://sajaddehshiri.ir/sonjoo-seo-audit/)

![Sonjoo dashboard overview showing saved audit scores, recent audits, and a scheduled crawl from a local test fixture.](docs/images/sonjoo-overview.webp)

## Dashboard

After [installing Sonjoo](#install), open the desktop app or use this terminal command to launch the dashboard.

```sh
sonjoo desktop
```

Sonjoo opens the local dashboard in your browser. Use **Sites** to review domains, **Reports** to revisit results, and **Schedules** to manage recurring crawls. Choose **New audit**, select **Single page**, **Website crawl**, or **URL list**, and enter URLs you have permission to audit. Select **Run audit** to follow the run in **Activity**. Its report opens when the audit finishes.

Open **Fix queue** for prioritized findings, **Rule coverage** to see what ran, or **Crawl Explorer** to inspect HTTP status, indexability, and the pages that link to a broken URL. [Dashboard first-audit guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/first-audit/#audit-a-page-in-the-dashboard)

## CLI, API, and CI

[Install Sonjoo](#install), then replace the example URL with a page you have permission to audit. This writes `audit.json` without saving to audit history. The zero score threshold is for inspecting a first report.

```sh
sonjoo audit https://example.com/ --no-save --fail-under 0 --format json --output audit.json
```

For regression checks, add `--crawl --max-pages 10 --max-duration 120` and set `--fail-under` and `--min-coverage` for your project. A failed gate exits with code 1 and can still produce a valid report. [CI gates](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/ci-gates/) · [Exit codes](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/exit-codes/)

For a website crawl, select **Discover URLs from XML sitemaps** or pass `--discover-sitemaps` to include URLs listed in the site's sitemaps. Enable **Render with Chromium** or pass `--render` to discover links present after JavaScript runs. Crawl Explorer shows the sources and coverage for eligible URLs. [Website crawling](https://sajaddehshiri.ir/sonjoo-seo-audit/features/crawling/)

For scripts, run `sonjoo serve --no-open --port 7360` and follow the [authenticated local HTTP API quickstart](https://sajaddehshiri.ir/sonjoo-seo-audit/api/quickstart/). [CLI commands](https://sajaddehshiri.ir/sonjoo-seo-audit/cli/commands/) · [Rust library](https://sajaddehshiri.ir/sonjoo-seo-audit/rust/embedding/)

## Use audit reports with an AI assistant

All desktop installers include the Sonjoo CLI and MCP server. No Rust toolchain or source compilation is required to use Sonjoo with AI agents.

**Agent Skill.** Make sure the agent's terminal can run `sonjoo --version`. With Node.js 22.20 or newer, run this in your project and keep the client names you use:

```sh
npx --yes skills@1.9.1 add sajaddp/sonjoo-seo-audit --skill sonjoo-audit --agent codex claude-code antigravity --copy --yes
```

Start a new session. Try “Audit the technical SEO of this URL as one page, keep it out of history, and show the rule IDs, affected URLs, and evidence.” Give the agent a URL you have permission to audit. To review an existing report, give it the JSON or AI-readable text file. [Client setup and invocation](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/agent-skills/) · [Skills.sh listing](https://www.skills.sh/sajaddp/sonjoo-seo-audit/sonjoo-audit)

**MCP.** Configure your client to launch the installed executable with `sonjoo mcp` over local stdio. For example, in Codex:

```sh
codex mcp add sonjoo -- sonjoo mcp
```

In a new session, call `list_rules` with `query: "core-title-present"` to verify discovery. The [MCP guide](https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/) covers Claude Code and Antigravity setup, unsaved audits, and how to retrieve exact evidence.

## Install

Check [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases) for published packages. The Windows x64 package is an unsigned MSI that installs the dashboard and CLI. The release workflow also builds installers and portable CLI archives for macOS on Apple silicon and supported Ubuntu and Debian x64 releases. See the [platform installation and checksum instructions](docs/RELEASING.md#download-and-run).

If a package is unavailable for your platform, you can build from source. You’ll need Git, stable Rust, and a C compiler.

```sh
git clone https://github.com/sajaddp/sonjoo-seo-audit.git
cd sonjoo-seo-audit
cargo install --locked --path .
sonjoo --version
```

If your shell cannot find `sonjoo`, add Cargo's bin directory to `PATH`. By default it is `$HOME/.cargo/bin` on macOS and Linux, or `%USERPROFILE%\.cargo\bin` on Windows. Run `sonjoo self doctor` to check your installation and Chromium detection.

See the [installation guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/) for build prerequisites, platform details, and what to do if macOS blocks an unnotarized installer. [Installation troubleshooting](https://sajaddehshiri.ir/sonjoo-seo-audit/resources/troubleshooting/)

## Sample reports

These exports are a saved Sonjoo 0.1.0 crawl of a synthetic four-page site on loopback. The run selected the Core and Links categories and measured all four attempted pages. Look for `links-broken-internal` to see the broken target, the page that links to it, and the reported fix. The reproduction guide runs the same scenario with the current CLI.

[HTML](docs/examples/crawl-report.html) (download and open in a browser) · [JSON](docs/examples/crawl-report.json) · [Markdown](docs/examples/crawl-report.md) · [AI-readable text](docs/examples/crawl-report.txt) · [Reproduce the crawl](docs/examples/README.md)

## What Sonjoo measures

- **Crawlability and indexability.** Inspect HTTP statuses, redirects, sitemaps, `robots.txt`, `noindex`, and canonicals.
- **On-page SEO and internal links.** Check titles, descriptions, headings, structured data, and broken links. Trace broken URLs to their source pages and review orphan-page candidates within the crawl's coverage.
- **Accessibility and page experience.** Inspect available page evidence. Install Chromium to add rendered-page checks and lab performance measurements.
- **Observable trust and AI search evidence.** Inspect crawler access by provider and purpose, page-level E-E-A-T observations, and local answer passage matching (AEO). E-E-A-T and GEO findings are advisory in scoring model 9. Verify actual indexing, rankings, and citations through provider data.

The [scoring methodology](docs/SCORING.md) explains how measured results become scores and links to the evidence for all 398 rules.

Browse [Sonjoo features](https://sajaddehshiri.ir/sonjoo-seo-audit/features/) for supported workflows and their prerequisites. The [audit rule catalog](https://sajaddehshiri.ir/sonjoo-seo-audit/features/rules/) describes 398 rules across 20 categories. Run `sonjoo explain --list` to check the installed version's catalog. Read [findings and coverage](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/) to see why a rule was unmeasured, and see [rule validation](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/rule-validation/) and the [crawl benchmark](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/crawl-benchmark/) for reproducible evidence.

## Project links

[Contribute](https://sajaddehshiri.ir/sonjoo-seo-audit/contribute/development/) · [Report an issue](https://github.com/sajaddp/sonjoo-seo-audit/issues) · [Roadmap](docs/todo.md) · [FAQ](https://sajaddehshiri.ir/sonjoo-seo-audit/resources/faq/) · [Third-party notices](THIRD_PARTY_NOTICES.md)

If Sonjoo helped with an audit, consider starring the repository or [supporting its development](SUPPORT.md). [Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
