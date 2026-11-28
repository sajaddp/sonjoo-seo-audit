# Sonjoo agent skill

The README covers [installation and first use](../README.md#use-audit-reports-with-an-ai-assistant).

The shared `SKILL.md` uses the Agent Skills specification. Check the client
documentation when changing the folder layout or invocation instructions.
[Agent Skills](https://agentskills.io/specification) · [Codex](https://learn.chatgpt.com/docs/build-skills) · [Claude Code](https://code.claude.com/docs/en/skills) · [Google Antigravity](https://antigravity.google/docs/skills)

## Verify the package in a client

Build the CLI and start the existing local test site from the Sonjoo checkout.
These commands require Python 3 for the fixture.

```sh
cargo build --locked --bin sonjoo
python3 tests/fixtures/sites.py --port 18765
```

In a separate temporary project, install the skill using the appropriate
project path and make the built CLI available on `PATH`. Start the client in
that project, confirm discovery, and try these requests in fresh sessions.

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
