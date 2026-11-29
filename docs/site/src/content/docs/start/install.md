---
title: Install Sonjoo
description: Install the Sonjoo dashboard on macOS, Windows, or Linux, or build the CLI and local MCP server from source.
---

The Sonjoo dashboard runs locally in your browser. Start with the source installation below. Use the platform packages once they are available from GitHub Releases.

## Build and verify the CLI

The executable includes the CLI, local dashboard, and [stdio MCP server](../../ai/mcp/). Install Git, [stable Rust with Cargo](https://rustup.rs/), and the platform C toolchain.

- **macOS.** Run `xcode-select --install` if the Xcode command-line tools are missing.
- **Ubuntu or Debian.** Install the `build-essential` package for the C compiler and linker.
- **Windows.** Install the [Rust MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html), including the Visual C++ build tools and Windows SDK, and run the commands in PowerShell.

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

## Desktop installers and portable CLI packages

Use [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases) to check whether packages are available. The release workflow also builds preview artifacts in Actions for maintainers to test. Installed release packages run without Rust or Cargo.

- **macOS on Apple silicon.** Open the DMG, drag **Sonjoo** into **Applications**, and double-click it. The DMG is distributed without Apple notarization. If macOS blocks the download, [build the app from the release source](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#build-the-macos-app-and-dmg-from-source).
- **Windows x64.** Open the unsigned MSI, finish the setup, and choose **Sonjoo** from the Start menu. The MSI also installs the CLI at `%LOCALAPPDATA%\Programs\Sonjoo\sonjoo.exe`.
- **Linux x64.** On Ubuntu 22.04, 24.04, or 26.04, or on Debian 12, open the DEB with your package installer. You can also run `sudo apt install ./sonjoo-vX.Y.Z-x86_64-unknown-linux-gnu.deb` with the downloaded filename. Open **Sonjoo** from the application menu.

Check the SHA-256 of your installer or portable archive against `SHA256SUMS` from the same release.

On macOS and Linux, extract the verified portable archive and run the executable with `--version`. Add the directory containing the executable to `PATH` for shell use. [Platform checksum commands and release packaging](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#download-and-run)

## Enable browser measurements

A regular audit works without Chromium. For rendered-page checks and lab measurements, install Chromium or Chrome. If Doctor cannot find it, set `SONJOO_CHROMIUM` to the full path of the executable before starting Sonjoo. In PowerShell, set it with `$env:SONJOO_CHROMIUM = 'C:\path\to\chrome.exe'`. Run Doctor again to check the path.

Run an audit with `--render` or enable **Render with Chromium** in the dashboard when you need rendered content and lab measurements. See [what an unmeasured rule means](../../guides/reports-and-coverage/#why-was-a-rule-not-measured).

## Open the dashboard

Run `sonjoo desktop` to open the dashboard in your browser. If your browser does not open, run `sonjoo desktop status` to find its local URL. For a server controlled by the current terminal, run `sonjoo serve --no-open --port 7360` and open `http://127.0.0.1:7360/` on the same machine.

Continue to [Run your first audit](../first-audit/) or [troubleshoot installation and startup](../../resources/troubleshooting/).
