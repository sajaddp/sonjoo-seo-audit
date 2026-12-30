---
title: Install the Sonjoo dashboard and CLI
description: Install the Sonjoo dashboard on macOS, Windows, or Linux, or build the CLI and local MCP server from source and verify setup.
---

The Sonjoo dashboard runs locally in your browser. Download the package for your platform from the [latest stable release](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest). Desktop installers include the Sonjoo CLI and the local MCP server.

Run `sonjoo --version` to check your build. Building from `main` may include features that have not shipped yet.

## Build and verify the CLI

The executable includes the CLI, local dashboard, and [stdio MCP server](../../ai/mcp/). Install Git, [Rustup](https://rustup.rs/), and the platform C toolchain. Rustup selects Rust 1.101.0 from `rust-toolchain.toml` when you run Cargo in the checkout.

- **macOS on Apple silicon.** Run `xcode-select --install` if the Xcode command-line tools are missing.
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

`sonjoo self doctor` reports the engine version, history database location, embedded dashboard, Chromium availability and [optional agent skill compatibility](../../ai/agent-skills/#check-compatibility). It shows the last known stable version offline. Run [`sonjoo self update --check`](../../cli/commands/#check-for-cli-updates) to refresh the result without installing anything.

If your shell cannot find `sonjoo`, add Cargo's binary directory to `PATH`. The default is `$HOME/.cargo/bin` on macOS and Linux and `%USERPROFILE%\.cargo\bin` on Windows. If you use `CARGO_INSTALL_ROOT`, look for `bin` under that directory.

## Desktop installers and portable CLI packages

Download the installer or portable CLI for your platform from [GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases). Release packages run without Rust or Cargo. Check the SHA-256 of your download against `SHA256SUMS` from the same release before installing or running it.

Choose the file for your processor. The filename contains `aarch64` for ARM64 (including Apple silicon) or `x86_64` for x64 PCs. On Linux, check with `uname -m`. Only use packages listed for your version.

- <span id="macos"></span>**macOS on Apple silicon.** Check **About This Mac** for an Apple M-series chip. Open the DMG and drag **Sonjoo** into **Applications**. Open **Applications** in Finder and double-click **Sonjoo** there. Use `/Applications/Sonjoo.app/Contents/Helpers/sonjoo --version` to check the CLI inside the installed app. See [what to do if macOS blocks the first launch](#if-macos-blocks-the-first-launch).
- <span id="windows"></span>**Windows x64 or Windows 11 ARM64.** Check **Settings → System → About → System type**. Open the unsigned MSI, finish the setup, and choose **Sonjoo** from the Start menu. The MSI also installs the CLI at `%LOCALAPPDATA%\Programs\Sonjoo\sonjoo.exe`.
- <span id="linux"></span>**Linux x64 or ARM64.** On Ubuntu 22.04, 24.04, or 26.04, or on Debian 12, open the DEB with your package installer. You can also run `sudo apt install ./sonjoo-vX.Y.Z-x86_64-unknown-linux-gnu.deb` with the downloaded filename. Open **Sonjoo** from the application menu.

On macOS and Linux, extract the verified portable archive and run the executable with `--version`. Add the directory containing the executable to `PATH` for shell use. Keep the extracted folder intact for [direct terminal updates](../../cli/commands/#update-a-portable-cli). [Platform checksum commands and release packaging](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#download-and-run)

### If macOS blocks the first launch

Apple has not notarized Sonjoo. Use the steps below only if the alert is about an unverified developer or Apple being unable to check the app for malicious software. Confirm that you downloaded the DMG from the [official Sonjoo release on GitHub](https://github.com/sajaddp/sonjoo-seo-audit/releases) and that its SHA-256 matches the entry for the exact filename in `SHA256SUMS` from that release.

1. Drag **Sonjoo** from the DMG into **Applications**. Open **Applications** in Finder and double-click **Sonjoo** there before opening System Settings.
2. Go to **System Settings → Privacy & Security → Security**. On macOS 11 or 12, go to **System Preferences → Security & Privacy → General**.
3. Find the notice for Sonjoo and choose **Open Anyway** if offered. Select **Open** in the confirmation prompt and authenticate if prompted. [Apple's guide to first-launch alerts](https://support.apple.com/en-us/102445)

For a damaged-app alert, leave that copy closed. Download a fresh DMG from the official release and verify its checksum. If macOS reports malware or says Sonjoo will damage your computer, stop and leave it blocked. Follow the [private reporting instructions](https://github.com/sajaddp/sonjoo-seo-audit/security/policy) if a verified release file triggers either warning.

If **Open Anyway** is unavailable for an unverified developer or notarization alert, or you prefer the CLI, download the matching macOS `.tar.gz` from GitHub Releases and verify its checksum. Extract it and run `./sonjoo audit https://example.com/ --no-save` from the extracted folder if macOS allows the executable to run. Replace the example URL with a site you have permission to audit. Use `./sonjoo desktop` to open the dashboard from Terminal. You can also [build the Mac app and DMG from the release source](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#build-the-macos-app-and-dmg-from-source).

## Enable browser measurements

A regular audit works without Chromium. For rendered-page checks and lab measurements, install Chromium or Chrome. If Doctor cannot find it, set `SONJOO_CHROMIUM` to the full path of the executable before starting Sonjoo. In PowerShell, set it with `$env:SONJOO_CHROMIUM = 'C:\path\to\chrome.exe'`. Run Doctor again to check the path.

Audits request rendered content and lab measurements by default. If Chromium is unavailable, HTTP checks still run and browser measurements are unavailable. Use `--no-render` or clear **Render with Chromium** for HTTP-only checks. See [what an unmeasured rule means](../../guides/reports-and-coverage/#why-was-a-rule-not-measured).

## Open the dashboard

Run `sonjoo desktop` to open the dashboard in your browser. If your browser does not open, run `sonjoo desktop status` to find its local URL. For a server controlled by the current terminal, run `sonjoo serve --no-open --port 7360` and open `http://127.0.0.1:7360/` on the same machine.

Continue to [Run your first audit](../first-audit/) or [troubleshoot installation and startup](../../resources/troubleshooting/).
