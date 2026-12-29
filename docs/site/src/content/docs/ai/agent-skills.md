---
title: Install the Sonjoo agent skill
description: Install and verify the sonjoo-audit skill for Codex, Claude Code, and Google Antigravity via CLI, npx or a plugin marketplace.
---

Install the `sonjoo-audit` skill to let a compatible coding agent run audits, review reports, and cite finding evidence. It applies to authorized technical SEO, including crawlability, indexability, broken internal links, and pre-deployment checks. It can also explain existing Sonjoo reports. For keyword research or general SEO strategy, choose a workflow designed for that task. For a fresh audit, install the [Sonjoo CLI](/sonjoo-seo-audit/start/install/) or connect an existing [local MCP server](../mcp/). To check a CLI setup, run `sonjoo --version` in the agent's terminal.

## Install offline with Sonjoo

The CLI includes the skill. No network connection or Node.js installation is needed.
Choose **one** destination and run the matching command in your terminal. Project installs apply to the current directory. User installs apply across projects.

| Destination | Command |
| --- | --- |
| Codex in this project | `sonjoo skill install --agent codex --scope project` |
| Claude Code for your user account | `sonjoo skill install --agent claude-code --scope user` |
| Antigravity for your user account | `sonjoo skill install --agent antigravity --scope user` |

Both flags are required. Use `--scope project` to limit any of these installations to one project. The [destination table](#destinations) lists all locations. Codex and Antigravity share one project copy. Installing for either makes that project skill visible to both.

The command prints the destination. Check that it contains `SKILL.md`, then restart your client and [verify the skill](#verify-the-package-in-a-client). After upgrading Sonjoo, use the same target to update the skill.

For example, `sonjoo skill update --agent codex --scope project` updates the Codex skill in the current project.

Repeating either command on the current revision leaves it untouched. The file `.sonjoo-install.json` records the bundled content revision, compatible CLI range and integrity check. Keep it with the skill. Updates preserve local edits and refuse redirected paths or installations managed by other tools. Back up your changes before moving a modified copy aside. Use the original installer for a marketplace, manual or npx installation.

## Check compatibility

Run `sonjoo self doctor` from the project directory. It checks project and user destinations offline, without running skill instructions, installing files or updating anything. Compare the running CLI version with each copy's declared range. The revision identifies the skill content and can change independently of the CLI version.

| Result | Next step |
| --- | --- |
| Compatible | The CLI version falls within the declared range. For example, `>=1.6.2, <2.0.0` includes 1.6.2 and excludes 2.0.0. |
| Incompatible | Run the printed `sonjoo skill update` command for that agent and scope to install the revision bundled with this CLI. |
| Missing (optional) | Use the suggested project install command if you want the skill. |
| Unknown compatibility | Check permissions and metadata. Use the original installer for an external copy. Back up local edits before reinstalling. |

If both scopes contain a copy, check which path the agent actually loads before changing anything. Doctor lists both without choosing one. Skill results are informational. A healthy CLI exits with code 0 even if a skill is missing or needs attention. A failed history check can still cause a nonzero exit.

## Install with npx

Use Node.js 22.20 or later and run this from the project where you want to use the skill.

```sh
npx --yes skills@1.9.1 add sajaddp/sonjoo-seo-audit --skill sonjoo-audit --agent codex claude-code antigravity --copy --yes
```

Keep the agent names you need after `--agent`. Add `-g` for a personal install that works across projects. To update a project install, run `npx --yes skills@1.9.1 update --project sonjoo-audit` from that project. Browse the [Skills.sh listing](https://www.skills.sh/sajaddp/sonjoo-seo-audit/sonjoo-audit) to inspect the published skill.

## Install from a plugin marketplace

Choose one installation method per client.

In a **Claude Code** session, enter the following commands.

```text
/plugin marketplace add sajaddp/sonjoo-seo-audit
/plugin install sonjoo@sonjoo
```

In a terminal with the **Codex CLI**, run the following commands.

```sh
codex plugin marketplace add sajaddp/sonjoo-seo-audit
codex plugin add sonjoo@sonjoo
```

## Install from a local checkout

Replace the repository argument with the absolute checkout path when adding a marketplace. For `npx`, point it at the checkout's `plugins/sonjoo` directory.

```sh
npx --yes skills@1.9.1 add /path/to/sonjoo-seo-audit/plugins/sonjoo --skill sonjoo-audit --agent codex claude-code antigravity --copy --yes
```

## Destinations

For a manual install, copy the entire `plugins/sonjoo/skills/sonjoo-audit/` directory into the appropriate destination.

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

For Claude Code, use `.claude/skills` as the destination. Repeat the copy to update a manual installation.

## Run your first audit with the skill

Start a new client session after installing. Select `sonjoo-audit` from the Codex `$` skill picker, enter `/sonjoo:sonjoo-audit` in Claude Code when installed from the marketplace, or enter `/sonjoo-audit` in Antigravity or Claude Code when installed with `npx`.

```text
Check the technical SEO of https://example.com/ as a single page. Report findings with the rule ID,
affected URL, and observed evidence. Keep this audit out of saved history.
```

Replace the example URL with a page you have permission to audit. The skill starts with a single page unless you ask it to crawl.

## Verify the package in a client

From the repository root, build Sonjoo and start a local test site with Python 3. If you use Claude Code, first run `claude plugin validate .` and `claude plugin validate ./plugins/sonjoo`.

```sh
cargo build --locked --bin sonjoo
python3 tests/fixtures/sites.py --port 18765
```

Add the absolute path of `target/debug` to the client’s `PATH`. Use a separate temporary project for each installation method and allow access to the loopback fixture.

Run `npx --yes skills@1.9.1 list` for a project skill, `npx --yes skills@1.9.1 list -g` for a personal skill, `claude plugin list` for a Claude Code plugin, or `codex plugin list` for a Codex plugin. In a fresh client session, ask for the title finding on `http://127.0.0.1:18765/healthy?remove-title=1`. The answer should cite `core-title-present`, the affected URL, and the missing title evidence.

For deeper checks, ask for a two-page crawl from `http://127.0.0.1:18765/crawl-branch/` and verify the client reports two of two attempted pages measured. Next, provide a [sample JSON export](../../guides/reports-and-coverage/#inspect-a-sample-crawl-report) and verify the client can summarize the evidence from the file alone. Try a keyword brainstorming request and verify it does not start an audit.

Record the client version and observed tool calls. See the [MCP setup guide](../mcp/) if you want the skill to use a configured local server. See the [repository skill source](https://github.com/sajaddp/sonjoo-seo-audit/tree/main/plugins/sonjoo/skills/sonjoo-audit) and the [Agent Skills specification](https://agentskills.io/specification).

For client-specific paths and invocation syntax, see [Codex](https://learn.chatgpt.com/docs/build-skills), [Claude Code](https://code.claude.com/docs/en/skills) and [Google Antigravity](https://antigravity.google/docs/skills).

## Manage multiple installations

Run `sonjoo skill install --dir /absolute/path/to/skills` to install the bundled `sonjoo-audit` directory and remember it under the current Sonjoo home. Use the same option with `update`. Run `sonjoo skill update --all --json` to check the current project, user locations and remembered directories once each. Missing, unmanaged and edited installations are skipped. The JSON array records results by destination. The revision is null for failed or skipped destinations. Exit code 2 means at least one operation failed. Successful updates remain installed.

For one destination, `install --replace` moves the previous directory into a sibling backup before installation. Keep the printed backup path. To restore it, move the new directory aside and move the backup back to its original location. Nothing is downloaded.
