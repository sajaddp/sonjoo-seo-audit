# Development

The Rust service embeds the dashboard files from `ui/`. Edit them directly
and restart `cargo run --locked -- serve` to try changes.

Run the Rust checks:

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

For the browser integration checks, install Python 3, Node.js, and Chromium.
Install the browser test dependencies and point the tests to your Chromium
executable. These dependencies are only used for tests.

```sh
npm ci --prefix tests/browser
cargo build --locked
export CHROMIUM_PATH=/path/to/chromium
SEO_AUDIT_CHROMIUM="$CHROMIUM_PATH" cargo test --locked --test browser_live -- --ignored
python3 scripts/verify_entry_responses.py
python3 scripts/verify_workflows.py --playwright
```

The workflow runner starts a local fixture and a temporary dashboard. It
exercises saved reports, downloads, and HTTP access controls. The Playwright check repeats an audit and verifies
history and report filtering at a narrow viewport.

The dashboard binds to loopback. It uses a per-launch session cookie. For
local API clients, the token in `serve.json` can be sent as
`X-SEO-Audit-Token`. Set `SEO_AUDIT_HOME` to isolate application state.
