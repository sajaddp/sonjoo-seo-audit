# Sonjoo agent skill

The README covers [installation and first use](../README.md#use-audit-reports-with-an-ai-assistant).

The shared `SKILL.md` uses the Agent Skills specification. Check the client
documentation when changing the folder layout or invocation instructions.
[Agent Skills](https://agentskills.io/specification) · [Codex](https://learn.chatgpt.com/docs/build-skills) · [Claude Code](https://code.claude.com/docs/en/skills) · [Google Antigravity](https://antigravity.google/docs/skills)

## Install from a local checkout

With a Sonjoo checkout on disk, use its path as the source for `npx` or
the marketplace. Run the installer from the project where you want to use
the skill. The pinned `skills` installer requires Node.js 22.20 or later.

```sh
npx --yes skills@1.9.1 add /path/to/sonjoo-seo-audit/plugins/sonjoo --skill sonjoo-audit --agent codex claude-code antigravity --copy --yes
```

For Claude Code, run `/plugin marketplace add /path/to/sonjoo-seo-audit` and
`/plugin install sonjoo@sonjoo` in a session. For Codex, run
`codex plugin marketplace add /path/to/sonjoo-seo-audit` and
`codex plugin add sonjoo@sonjoo` in a terminal.

For a manual install, copy the entire `plugins/sonjoo/skills/sonjoo-audit/`
folder into one of these destinations. Copy the updated folder again to
update the skill.

| Client | Project | Personal |
| --- | --- | --- |
| Codex | `.agents/skills/` | `~/.agents/skills/` |
| Claude Code | `.claude/skills/` | `~/.claude/skills/` |
| Google Antigravity | `.agents/skills/` | `~/.gemini/config/skills/` |

For example, to install in a Codex or Antigravity project on macOS or Linux:

```sh
mkdir -p .agents/skills
cp -R /path/to/sonjoo-seo-audit/plugins/sonjoo/skills/sonjoo-audit .agents/skills/
```

On Windows PowerShell:

```powershell
$destination = '.agents/skills'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
$skillSource = 'C:\path\to\sonjoo-seo-audit\plugins\sonjoo\skills\sonjoo-audit'
Copy-Item -LiteralPath $skillSource -Destination $destination -Recurse -Force
```

## Verify the package in a client

Validate the Claude Code marketplace and plugin, then build the CLI and
start the local test site from the Sonjoo checkout. The fixture requires
Python 3.

```sh
claude plugin validate .
claude plugin validate ./plugins/sonjoo
cargo build --locked --bin sonjoo
python3 tests/fixtures/sites.py --port 18765
```

In a separate temporary project for each installation method, install from
GitHub or the local checkout. Run `npx --yes skills@1.9.1 list` for an npx
project install, `npx --yes skills@1.9.1 list -g` for a personal install,
`claude plugin list` for a Claude Code plugin, or `codex plugin list` for a
Codex plugin. Make the built Sonjoo CLI available on `PATH`, start the
client in that project, and confirm it recognizes `sonjoo-audit`. Try these
requests in fresh sessions.

1. Invoke the skill directly and audit `http://127.0.0.1:18765/healthy?remove-title=1`.
   Ask for the title check with its evidence. The report should cite
   `core-title-present`, the affected URL, and the missing `<title>` tag.
2. Ask in plain language to run a Sonjoo crawl from
   `http://127.0.0.1:18765/crawl-branch/` with a two-page limit. Confirm the
   session uses the skill, runs Sonjoo, and reports two of two pages measured.
3. Give the agent one of the JSON exports and ask it to review the findings.
   Confirm that it cites the report evidence and makes no new audit request.

Use the configured client permissions to allow the fixture on loopback.
Record the client version and observed tool calls when verifying a package.
For a local MCP workflow, see the [MCP guide](site/src/content/docs/ai/mcp.md).

## Distribution for maintainers

The [Skills.sh entry](https://www.skills.sh/sajaddp/sonjoo-seo-audit/sonjoo-audit) uses the public GitHub repository. The [Skills.sh FAQ](https://www.skills.sh/docs/faq) explains how the CLI and listing work.

The current MCP install uses the local `sonjoo mcp` command. To add an official MCP Registry listing once a release is approved:

1. Build a versioned [MCP bundle](https://github.com/modelcontextprotocol/mcpb) that launches the platform binary with `mcp`. Test installation and an audit in a compatible client.
2. Attach the `.mcpb` artifact to a public GitHub Release. Add its stable URL and SHA-256 to a versioned `server.json` under `io.github.sajaddp/sonjoo`, with package type `mcpb` and transport `stdio`. [MCP Registry package requirements](https://modelcontextprotocol.io/registry/package-types#mcpb-packages)
3. Sign in with `mcp-publisher login github`, publish with `mcp-publisher publish`, and verify the exact name and version in the Registry API. [Official publishing quickstart](https://modelcontextprotocol.io/registry/quickstart)
