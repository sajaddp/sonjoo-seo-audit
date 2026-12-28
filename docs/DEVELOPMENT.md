# Sonjoo development

Sonjoo embeds Audit Studio in the local Rust server. Svelte components live
in `ui/studio/src/`. The feature modules, shared CSS and shell template live
in `ui/workbench/`. Vite compiles the modules, Svelte components and Tailwind
utilities into a single set of assets. Node is only needed to rebuild them.

After editing the dashboard, use Node 24 and run the following from the repository root.

```sh
npm ci --prefix ui/studio
npm run check --prefix ui/studio
npm run build --prefix ui/studio
cargo run --locked -- serve
```

Commit `ui/studio/dist/` with the source. CI checks the generated files.
Keep language names, reading direction and interface translations in
`ui/workbench/locales.json`. The server embeds this catalog separately.
See the [workflow coverage matrix](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/ui/studio/README.md).

The offline HTML export embeds `assets/report/theme.css` so downloaded reports can open
without the application running.

## Optional design review

Impeccable is a developer tool. The dashboard, CLI and Sonjoo agent plugin work without it.
To opt in, review the [upstream installer](https://github.com/pbakaus/impeccable) and use
`npx impeccable@4.13.21 install --project --providers=claude,codex --no-hooks`.
This installs local skills and agent definitions for the selected clients in this checkout.
Git ignores those files. Review any installer prompts before accepting changes.

## Rule and report boundaries

`src/rules/group1.rs` selects categories in report order. Each category lives under
`src/rules/group1/`. Dashboard query bounds and run options are parsed in
`src/server/request.rs` before the handlers start work.

`src/report_fields.rs` shares the rule identity, status, message and score metadata
used by rendering and history. Readers borrow one row at a time. Missing, null
or malformed text uses an empty label. An absent scoring role with zero weight
marks an unmeasured result unless it is advisory. Missing or nonnumeric scores
stay absent. A measured zero is valid. A zero with no measured outcomes does not by itself
establish a score. A nested run version takes precedence over a
top-level report version.

Evidence stays JSON because rules record different shapes, including individual
URLs, redirect chains and page samples. Category extensions and imported dataset
columns also vary by source. Keep them with their original rows so streaming
exports can preserve them without cloning the report.

## Dashboard design

**Home** reuses the **New audit** form until there is saved history. For
returning users it links to the latest repair and recent reports. Load the
bounded priority summary here so opening Home does not require the full report.
Use `/sites?domain=…` for the domain overview. Link to the exact origin for a
crawl profile and show the origin on schedules. Keep log projects separate.
Use **Activity** for live runs and **Schedules** for recurring crawls.

The global links and site picker belong to the application shell. Mount local
site, report or log tools in `#section-nav`. Give each action an accessible name,
an icon and a title for compact navigation. The saved desktop preference is
applied before first paint. Opening a tool must preserve it. For narrow
layouts provide a local section selector alongside the navigation drawer.
See the [workbench design guidelines](../DESIGN.md).

Use normal route links between workspaces. Keep report fragments stable so
links to specific fixes, checks and URLs can be shared locally. **Issues** groups
prioritized fixes and all checks. **Pages** opens the crawl inventory. The
**Compare** views distinguish whole audits from changes to crawl URLs. On
narrow screens, keep navigation keyboard accessible and return focus to the
originating control when closing a menu or detail view.

Use the shared palette and typography in `ui/workbench/base.css`. Use text and
semantic color together for findings, tabular numerals for time and counts, and
monospace for URLs and code evidence. Prefer native forms and tables, concise
statuses, and recovery actions beside the affected work. Keep recorded
observations and coverage gaps visible as separate states, including inventory
pages that did not produce completed rule measurements.

## Local checks

Run the Rust checks:

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

For the browser integration checks, install Python 3 and Node.js 24 to match
CI. Use the Chromium build installed by Playwright.

```sh
npm ci --prefix tests/browser
(cd tests/browser && npx playwright install chromium)
cargo build --locked
export CHROMIUM_PATH="$(cd tests/browser && node --input-type=module -e 'import { chromium } from "playwright"; console.log(chromium.executablePath())')"
SONJOO_CHROMIUM="$CHROMIUM_PATH" cargo test --locked --test browser_live -- --ignored --test-threads=1
python3 scripts/verify_entry_responses.py
python3 scripts/verify_workflows.py --playwright
```

The workflow runner starts a local fixture and a temporary dashboard. It
exercises saved reports, downloads, and HTTP access controls. The Playwright
check repeats an audit and verifies history and filtering at a narrow viewport.

### Dashboard interaction checks

Use an isolated `SONJOO_HOME` and the local fixture server. Save a single-page
audit of `/healthy` and two crawls of `/inventory` with a 25-page limit. Run
`BASE_URL=http://127.0.0.1:7360 CAPTURE_DIR=/tmp/sonjoo-views node tests/browser/dashboard-baseline.mjs`
with the Chromium path above. Keep captures out of the repository. Compare the
same fixture, browser, viewport and build profile across runs. The timings
include browser automation and the heap samples are snapshots, not peaks.

Check these tasks in both themes with a keyboard and at phone width.

- Start a single-page audit without a project. Identify any missing measurements.
- Find the latest full crawl for a site, open its broken link and identify the
  referring pages. Return to the same selection and locate fix validation.
- Filter the inventory, inspect a URL and return. Check focus, ordering and the
  exported row count against the entire filtered selection.
- Switch between two runs in separate tabs. A stale cancellation must leave
  the newer run active. Check temporary reports separately from saved ones.

## GitHub Actions checks

**Sonjoo CI** is the aggregate review-ready check. See the [CI guide](CI.md)
for change selection, check coverage, package verification, and publishing.
Test routing from the repository root with `python3 -B scripts/test_ci_changes.py`.

## Local application data

The dashboard binds to loopback. It uses a per-launch session cookie. For
local API clients, the token in `serve.json` can be sent as
`X-Sonjoo-Token`. Sonjoo stores application data in `~/.sonjoo` by default.
Set `SONJOO_HOME` to use a different directory or to isolate application state.
To relocate an existing data directory, stop Sonjoo before copying it.

## Sonjoo agent skill

Edit `plugins/sonjoo/skills/sonjoo-audit/`. Both marketplaces use this
package. Sync the project copies so the skill is also available when opening
this checkout directly in a supported client. CI compares each copy with the
package.

```sh
skill=plugins/sonjoo/skills/sonjoo-audit
cp -R "$skill" .agents/skills/
cp -R "$skill" .claude/skills/
diff -ru "$skill" .agents/skills/sonjoo-audit
diff -ru "$skill" .claude/skills/sonjoo-audit
```

Remove any deleted package files from both copies. When releasing an updated
plugin, bump the version in both manifests under `plugins/sonjoo/`.

Run the [client verification steps](site/src/content/docs/ai/agent-skills.md#verify-the-package-in-a-client)
after changing the package, installation steps, or audit workflow.
