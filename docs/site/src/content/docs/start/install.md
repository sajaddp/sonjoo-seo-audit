---
title: Install Sonjoo
description: Install the Sonjoo dashboard on macOS, Windows, or Linux, or build the CLI and local MCP server from source.
---

The Sonjoo dashboard runs locally and opens in your browser. When a [GitHub Release](https://github.com/sajaddp/sonjoo-seo-audit/releases) is available, choose the installer for your platform. Installed packages run without Rust or Cargo.

- **macOS on Apple silicon.** Open the DMG, drag **Sonjoo** into **Applications**, and double-click it. The DMG is distributed without Apple notarization. If macOS blocks the download, [build the app from the release source](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#build-the-macos-app-and-dmg-from-source).
- **Windows x64.** Open the MSI, finish the setup, and choose **Sonjoo** from the Start menu.
- **Linux x64.** On Ubuntu 22.04, 24.04, or 26.04, or on Debian 12, open the DEB with your package installer. You can also run `sudo apt install ./sonjoo-vX.Y.Z-x86_64-unknown-linux-gnu.deb` with the downloaded filename. Open **Sonjoo** from the application menu.

For a portable CLI package, check its SHA-256 using `SHA256SUMS` from the same release and extract the executable. You can also verify the checksum of any installer before opening it.

## Build and verify the CLI

The executable includes the CLI, local dashboard, and [stdio MCP server](../../ai/mcp/). Building requires Git, Rust, and a C compiler. Access to a private checkout requires GitHub authentication. On Windows, install Rust's MSVC toolchain prerequisites and use PowerShell. [Rust installation guide](https://rustup.rs/) · [Windows MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html)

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
