---
title: Install Sonjoo from source
description: Build the Sonjoo CLI, local dashboard and MCP server from a checkout, verify your installation, and enable Chromium measurements.
---

Install Sonjoo from a repository checkout with Cargo. The executable includes the CLI, local dashboard, and [stdio MCP server](../../ai/mcp/). You need Git, a stable Rust toolchain, and a C compiler for the build. Access to a private repository requires an authorized GitHub account and Git authentication. Install Chromium if you want to measure rendered pages or lab performance. [Rust installation guide](https://rustup.rs/)

On Windows, install Rust's MSVC toolchain prerequisites and use PowerShell to run the commands below. [MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html)

## Build and verify the CLI

~~~sh
git clone https://github.com/sajaddp/sonjoo-seo-audit.git
cd sonjoo-seo-audit
cargo install --locked --path .
~~~

### Check your installation

<!-- docs-test:installation -->
~~~sh
sonjoo --version
sonjoo --help
sonjoo self doctor
~~~

`sonjoo self doctor` reports the engine version, history database location, embedded dashboard, and whether Sonjoo found Chromium.

If your shell cannot find `sonjoo`, add Cargo's binary directory to `PATH`. The default is `$HOME/.cargo/bin` on macOS and Linux and `%USERPROFILE%\.cargo\bin` on Windows. If you use `CARGO_INSTALL_ROOT`, look for `bin` under that directory.

## Enable browser measurements

If Chromium is installed and Doctor cannot find it, set `SONJOO_CHROMIUM` to the full path of the executable before starting Sonjoo. In PowerShell, set it with `$env:SONJOO_CHROMIUM = 'C:\path\to\chrome.exe'`. Run Doctor again to check the path.

Run an audit with `--render` or enable **Render with Chromium** in the dashboard when you need rendered content and lab measurements. See [what an unmeasured rule means](../../guides/reports-and-coverage/#why-was-a-rule-not-measured).

## Open the dashboard

~~~sh
sonjoo serve --no-open --port 7360
~~~

Open `http://127.0.0.1:7360/` on the same machine. Keep the terminal process running while you use the dashboard. For command-line use, continue to [Run your first audit](../first-audit/).
