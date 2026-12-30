---
title: Install the Sonjoo dashboard and CLI
description: Install the Sonjoo dashboard on macOS, Windows, or Linux, or build the CLI and local MCP server from source and verify setup.
---

[Download Sonjoo](../../#download-sonjoo) for your computer. The dashboard opens in your default browser and runs on your computer. Portable packages include the CLI and local MCP server. If the latest published version predates portable desktop downloads, follow that release’s instructions.

## Open your download

- <span id="windows"></span>**Windows.** Right-click the ZIP, choose **Extract All**, then open **Sonjoo.exe**. Keep the **resources** folder next to it. Use x64 or ARM64 as shown in **Settings → System → About → System type**. Windows may warn about an unknown publisher.
- <span id="macos"></span>**Mac with Apple silicon.** Double-click the ZIP, then open **Sonjoo.app**. Check **About This Mac** for an Apple M-series chip. See [first-launch alerts](#if-macos-blocks-the-first-launch).
- <span id="linux"></span>**Linux.** Open the AppImage’s **Properties → Permissions**, allow execution, then double-click it. Use x64 for `x86_64` and ARM64 for `aarch64` in `uname -m`. If FUSE is unavailable, run `./filename.AppImage --appimage-extract-and-run` with your filename.

Enter a website address and choose **Run audit**. Opening the app again reuses the dashboard.

### Verify your download

Compare the file’s SHA-256 with its exact entry in **SHA256SUMS** from the same [official release](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest). [Verify the GitHub build origin](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/RELEASING.md#download-and-run) with GitHub CLI if needed. Operating system publisher checks are separate.

### If macOS blocks the first launch

Apple has not notarized Sonjoo. Use the steps below only if the alert is about an unverified developer or Apple being unable to check the app for malicious software. Confirm that you downloaded the ZIP from the [official Sonjoo release on GitHub](https://github.com/sajaddp/sonjoo-seo-audit/releases) and that its SHA-256 matches the entry for the exact filename in `SHA256SUMS` from that release.

1. Move the unzipped **Sonjoo.app** to **Applications**. Open **Applications** in Finder and double-click **Sonjoo** there before opening System Settings.
2. Go to **System Settings → Privacy & Security → Security**. On macOS 11 or 12, go to **System Preferences → Security & Privacy → General**.
3. Find the notice for Sonjoo and choose **Open Anyway** if offered. Select **Open** in the confirmation prompt and authenticate if prompted. [Apple's guide to first-launch alerts](https://support.apple.com/en-us/102445)

For a damaged-app alert, leave that copy closed. Download a fresh ZIP from the official release and verify its checksum. If macOS reports malware or says Sonjoo will damage your computer, stop and leave it blocked. Follow the [private reporting instructions](https://github.com/sajaddp/sonjoo-seo-audit/security/policy) if a verified release file triggers either warning.

## Enable browser measurements

A regular audit works without Chromium. For JavaScript and performance checks, Sonjoo looks for [Google Chrome](https://www.google.com/chrome/), [Microsoft Edge](https://www.microsoft.com/edge/download) or Chromium. Install one and refresh the dashboard. On Linux ARM64 use your distribution’s Chromium package. If Doctor cannot find it, set `SONJOO_CHROMIUM` to the full path of the executable before starting Sonjoo. In PowerShell, set it with `$env:SONJOO_CHROMIUM = 'C:\path\to\chrome.exe'`. Run Doctor again to check the path.

Audits request rendered content and lab measurements by default. If Chromium is unavailable, HTTP checks still run and browser measurements are unavailable. Use `--no-render` or clear **Render with Chromium** for HTTP-only checks. See [what an unmeasured rule means](../../guides/reports-and-coverage/#why-was-a-rule-not-measured).

## Open the dashboard

For terminal commands, replace `sonjoo` with the path to your CLI. From the extracted folder use `.\resources\sonjoo.exe` on Windows or `./Sonjoo.app/Contents/Helpers/sonjoo` on Mac. On Linux use the AppImage itself. Stop the dashboard with `sonjoo desktop stop` before replacing a package. [Terminal updates](../../cli/commands/#update-a-portable-cli)

Run `sonjoo desktop` to open the dashboard in your browser. If your browser does not open, run `sonjoo desktop status` to find its local URL. For a server controlled by the current terminal, run `sonjoo serve --no-open --port 7360` and open `http://127.0.0.1:7360/` on the same machine.

Continue to [Run your first audit](../first-audit/) or [troubleshoot installation and startup](../../resources/troubleshooting/).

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
