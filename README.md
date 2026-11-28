# Sonjoo — Free SEO Audit

Sonjoo is a local website crawler and technical SEO audit tool. It shows which URLs are affected, the evidence behind each finding, and what to fix first. Use it to audit a single page, crawl internal links, or check a list of URLs. It also checks signals relevant to answer engine optimization (AEO) and generative engine optimization (GEO).

Run Sonjoo from a browser dashboard or the command line. Audits run on your machine and require no Sonjoo account or third-party API key. Every feature is free for individuals, freelancers, agencies, and businesses.

## What Sonjoo checks

The audit catalog contains 398 rules across 20 categories. Results depend on the URLs crawled, the rules selected, and whether browser rendering is available.

| Area | Examples of what Sonjoo checks |
| --- | --- |
| Crawlability and indexability | HTTP status codes, redirect chains, XML sitemaps, `robots.txt`, `noindex`, canonical URLs, and hreflang |
| On-page SEO and content | Title tags, meta descriptions, headings, duplicate content, image alt text, and structured data |
| Internal links | Broken links, the pages linking to them, anchor text, and orphan-page candidates based on crawl coverage |
| Page experience | Accessibility, mobile layout, and lab performance measurements with Chromium |
| AI search readiness | Crawler access rules by provider and purpose, local answer passage matching, and page-level E-E-A-T signals |

## Quick start with the dashboard

Install Git, a stable Rust toolchain, and a C compiler. [Rust installation guide](https://rustup.rs/)

```sh
git clone https://github.com/sajaddp/sonjoo-seo-audit.git
cd sonjoo-seo-audit
cargo run --locked -- serve --port 7360 --no-open
```

1. Open the [local Sonjoo dashboard](http://127.0.0.1:7360/).
2. Enter a website URL and set a **Page limit**. Clear **Crawl linked pages** to audit a single page. For a fixed set of pages, choose **URL list**, then paste URLs or import a CSV.
3. Select **Run audit**. To inspect JavaScript-rendered pages and collect lab measurements, install Chromium and enable **Render with Chromium** before starting the audit. If Sonjoo cannot find Chromium, set `SONJOO_CHROMIUM` to the executable path before starting the dashboard.

## Read, compare, and export reports

Start with the **Fix queue**. It prioritizes findings by severity, affected URL count, and estimated effect on the Sonjoo score. Open a finding to see the evidence and suggested fix, or copy a developer brief to share with your team. Check **Rule coverage** to see what was measured and why some checks did not run.

Use **Crawl Explorer** to filter URLs by status, indexability, canonical target, URL path, or discovery source. If a crawl finds a broken internal link, open its URL to see which crawled pages point to it and the anchor text they used. Export the filtered URL rows or broken-link sources as CSV.

Open **Reports** to see saved audits and the score history for each domain. Compare two saved audits to see which findings changed. Compare two saved crawls to see added and removed URLs and changes in status, canonical targets, and indexability.

To repeat a website crawl, open a saved report and choose **Schedule this crawl**. Set it to run daily or weekly while Sonjoo is open. Under **Reports → Scheduled crawls**, change the frequency, pause a schedule, or review missed runs and regressions between comparable reports.

| Export | Use it for |
| --- | --- |
| HTML | Open or share a report offline |
| Markdown | Add findings to a ticket or a project document |
| JSON | Process findings, URLs, and coverage in scripts |
| AI-readable text | Give an AI assistant findings and supporting evidence to summarize |
| CSV | Analyze URL rows or broken-link sources from Crawl Explorer in a spreadsheet |

## AI search readiness and answer checks

- **Answer engine optimization (AEO).** Under **Local answer check (AEO)**, enter a question a visitor might ask. Sonjoo uses local text matching to find a relevant passage on the starting page and report missing terms. Results can be inconclusive when there is too little evidence.
- **Generative engine optimization (GEO).** See which `robots.txt` directives apply to supported AI crawlers. Sonjoo reports search and training access separately where the provider distinguishes them.
- **E-E-A-T signals.** Review page evidence such as author details, sources, and publication dates. Use manual review to assess expertise and source quality.

Sonjoo measures signals it can observe during the audit. Check actual indexing, rankings, and AI citations separately.

## Use the CLI in scripts and CI

From the repository root, install the command from source and confirm your shell can find it.

```sh
cargo install --locked --path .
sonjoo --version
sonjoo --help
```

If your shell cannot find `sonjoo`, add Cargo's default binary directory to your `PATH` (`$HOME/.cargo/bin` on macOS and Linux, or `%USERPROFILE%\.cargo\bin` on Windows).

Run a crawl and view your saved audits. Replace `https://example.com` with the site you want to audit.

```sh
sonjoo audit https://example.com --crawl --max-pages 10 --format html --output audit.html
sonjoo report --list
```

Use a JSON export in CI and set the minimum score and crawl coverage that your project expects. Here, coverage refers to measured pages as a share of attempted pages.

```sh
sonjoo audit https://example.com --crawl --max-pages 10 --no-save \
  --fail-under 80 --min-coverage 90 --format json --output audit.json
```

Run `sonjoo init --yes` to create a `sonjoo.toml` file for crawl limits, rule overrides, and CI thresholds. Run `sonjoo explain core-title-present` to see how an individual rule works.

For a large crawl you may need to stop and continue later. Keep the crawl ID printed at startup and run these commands from the same directory. You can increase the page limit when resuming.

```sh
sonjoo crawl https://example.com --max-pages 2000
sonjoo crawl --resume <crawl-id>
sonjoo analyze <crawl-id>
```

If you set `--output` when starting the crawl, pass the same directory when resuming and run `sonjoo analyze` from that directory. Sonjoo saves completed pages as it crawls, so resuming continues from the remaining URLs.

## Use audit reports with an AI assistant

The `sonjoo-audit` skill teaches Codex, Claude Code, and Google Antigravity how
to run Sonjoo and report findings with rule IDs, affected URLs, and evidence.
Open this repository in your local agent client and start a new session to use
the included skill. To use it in another project, follow the steps below.

### Install the skill manually

Get a Sonjoo source checkout that includes the skill. If you need a checkout,
run `git clone https://github.com/sajaddp/sonjoo-seo-audit.git`.

Copy the entire `.agents/skills/sonjoo-audit/` folder from that checkout into
one of the destinations below. Use the project folder to install in one
project, or the folder in your home directory to install for your local account.

| Client | Install in one project | Install for your local account | Invoke in chat |
| --- | --- | --- | --- |
| Codex | `.agents/skills/` | `~/.agents/skills/` | `$sonjoo-audit` |
| Claude Code | `.claude/skills/` | `~/.claude/skills/` | `/sonjoo-audit` |
| Google Antigravity | `.agents/skills/` | `~/.gemini/config/skills/` | `/sonjoo-audit` in the App or CLI |

Run the commands from the project where you want to use the skill. Replace
the checkout path and choose the destination from the table.

**macOS and Linux**

```sh
sonjoo_source='/path/to/sonjoo-seo-audit'
destination='.agents/skills'
mkdir -p "$destination"
cp -R "$sonjoo_source/.agents/skills/sonjoo-audit" "$destination/"
```

For a personal install, set `destination` to the corresponding path under
`$HOME`, for example `destination="$HOME/.agents/skills"` for Codex.

**Windows PowerShell**

```powershell
$sonjooSource = 'C:\path\to\sonjoo-seo-audit'
$destination = '.agents/skills'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
$skillSource = Join-Path $sonjooSource '.agents/skills/sonjoo-audit'
Copy-Item -LiteralPath $skillSource -Destination $destination -Recurse -Force
```

For a personal install, set `$destination` to a path under `$HOME`, for
example `$destination = Join-Path $HOME '.claude/skills'` for Claude Code.

Check that `sonjoo-audit/SKILL.md` is directly inside the chosen destination.
Start a new agent session in your project. To update the skill, copy the
folder from a newer Sonjoo checkout to the same destination.

### Run your first audit

In the terminal your agent uses, run `sonjoo --version`. If you need to install
the CLI, use a stable Rust toolchain and a C compiler, then run
`cargo install --locked --path .` from the Sonjoo repository. Add Cargo's bin
directory to `PATH` if needed (`$HOME/.cargo/bin` on macOS or Linux,
`$HOME\.cargo\bin` in PowerShell).

Start a chat in your project and enter one of these prompts. Replace the
example URL with the page you want to audit.

**Codex**

```text
$sonjoo-audit Audit https://example.com/ and show the rule IDs, affected URLs, and evidence.
```

**Claude Code or Google Antigravity**

```text
/sonjoo-audit Audit https://example.com/ and show the rule IDs, affected URLs, and evidence.
```

You can also ask in plain language, such as “Use Sonjoo to audit this site
with a limit of ten pages.” By default, the skill audits the supplied page
and keeps the report out of Sonjoo's saved history.

### Review an existing report

Provide the report file or its path to your agent. The skill can review an
existing Sonjoo JSON or AI-readable report without running a new audit.

Create an AI-readable export with `--format llm`. Add `--question` to look for a matching passage on the page.

```sh
sonjoo audit https://example.com --question "What does this site show?" \
  --format llm --output audit.txt
```

For clients that support the Model Context Protocol (MCP), you can register
`sonjoo mcp` as a local stdio server and ask the skill to use that connection.

## Troubleshooting and development

- **The dashboard does not open.** Leave Sonjoo running in the terminal and open the local URL manually. If port 7360 is in use, choose another port with `--port`.
- **A check says it was not measured.** Open the finding or **Rule coverage** for the reason. Some checks require rendered pages or a crawl with multiple pages.
- **Isolate audit history for a test or CI job.** Set `SONJOO_HOME` to a separate directory before running Sonjoo.
- **Report a bug.** Include the Sonjoo version, reproduction steps, and a shareable URL or report excerpt. [GitHub issues](https://github.com/sajaddp/sonjoo-seo-audit/issues)

See the [development guide](docs/DEVELOPMENT.md) for Rust and browser checks and the [project roadmap](docs/todo.md) for planned work.

## License and support

Sonjoo is free and open source under the MIT License. Third-party components retain their own licenses and notices. [MIT License](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)

If Sonjoo saved you time on an audit, consider helping keep it free for everyone. [How to donate](SUPPORT.md)

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
