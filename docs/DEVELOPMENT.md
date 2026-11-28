# Sonjoo development

Sonjoo embeds the dashboard files from `ui/`. Edit them directly and restart
`cargo run --locked -- serve` to try changes.

The dashboard and offline HTML report share the palette in
`ui/theme.tailwind.css`. After changing the palette or Tailwind classes in
the HTML templates, regenerate `ui/theme.css` from the repository root
and include the generated file with the change. Rust embeds it at compile time.

```sh
npx --yes @tailwindcss/cli@4.3.5 -i ui/theme.tailwind.css -o ui/theme.css --minify
```

Run the Rust checks:

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

For the browser integration checks, install Python 3 and Node.js. Use the
Chromium build installed by Playwright to match CI.

```sh
npm ci --prefix tests/browser
(cd tests/browser && npx playwright install chromium)
cargo build --locked
export CHROMIUM_PATH="$(cd tests/browser && node --input-type=module -e 'import { chromium } from "playwright"; console.log(chromium.executablePath())')"
SONJOO_CHROMIUM="$CHROMIUM_PATH" cargo test --locked --test browser_live -- --ignored
python3 scripts/verify_entry_responses.py
python3 scripts/verify_workflows.py --playwright
```

The workflow runner starts a local fixture and a temporary dashboard. It
exercises saved reports, downloads, and HTTP access controls. The Playwright
check repeats an audit and verifies history and filtering at a narrow viewport.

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

Run the [client verification steps](AGENT_SKILLS.md#verify-the-package-in-a-client)
after changing the package, installation steps, or audit workflow.
