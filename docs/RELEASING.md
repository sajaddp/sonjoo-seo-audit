# Release Sonjoo

The [release workflow](../.github/workflows/release.yml) builds with a pinned Rust toolchain and `Cargo.lock`. Each installer and portable CLI archive is named with the Cargo version and target triple.

| Platform | Desktop installer | Portable CLI | Release check |
| --- | --- | --- | --- |
| macOS on Apple silicon | `aarch64-apple-darwin.dmg` | `aarch64-apple-darwin.tar.gz` | Install and launch the Finder app on macOS 15 |
| Ubuntu and Debian on x64 | `x86_64-unknown-linux-gnu.deb` | `x86_64-unknown-linux-gnu.tar.gz` | Install, run, and remove Sonjoo on Ubuntu 22.04, 24.04, 26.04, and Debian 12 |
| Ubuntu and Debian on ARM64 | `aarch64-unknown-linux-gnu.deb` | `aarch64-unknown-linux-gnu.tar.gz` | Install, upgrade, run and remove on native ARM64 with Ubuntu 22.04, 24.04, 26.04 and Debian 12 |
| Windows on x64 | `x86_64-pc-windows-msvc.msi` (unsigned) | Included in the MSI | Install from MSI, run the Start menu launcher, and uninstall on Windows Server 2022 |
| Windows 11 on ARM64 | `aarch64-pc-windows-msvc.msi` (unsigned) | Included in the MSI | Install, upgrade, run the Start menu launcher and uninstall on Windows 11 ARM64 |

Choose `aarch64` for ARM64 and `x86_64` for x64 PCs. The Mac app uses ad hoc signing and has no Apple notarization. The Windows MSI installs per user and includes the MSVC runtime statically. Stop the app before changing versions. Linux packages require glibc 2.35 or newer.

Each new target runs a local audit and checks the stdio MCP server. The Linux and Windows ARM64 installer tests use a lower package version of the candidate as an upgrade fixture. These checks exercise package replacement without depending on an earlier public release. The workflow also checks rendering with Chromium-based Microsoft Edge on Windows ARM64, Chrome on macOS and with Chromium on Debian 12 ARM64. For rendering, install a compatible browser and set `SONJOO_CHROMIUM` to its executable if `sonjoo self doctor` cannot find it. Static audits work without a browser.

The workflow checks `SHA256SUMS` against the final files. The portable checks exercise the embedded version, dashboard HTML and JavaScript, and authenticated API on a system-only `PATH`. The installer checks also exercise the installed binaries and launcher integration.

## MCP bundle

The package workflow uses Python 3.13 to build `sonjoo-vX.Y.Z.mcpb` once from the Apple silicon and Linux x64 archives and the Windows x64 CLI and notices staged for the MSI. On ARM64 Windows or Linux, configure your MCP client to run the matching installed CLI with `mcp` over stdio. It reads the version from `Cargo.toml` and the tools from `assets/mcp/tools.json`. Both the bundle and its `.mcpb.sha256` file appear in `SHA256SUMS`.

The workflow validates the manifest and icon with the MCPB CLI. The macOS and Windows build runners test the native server over stdio. Assembly checks the final MCPB commands, permissions, executable hashes, versions and tool catalogs against those results. Ubuntu 22.04 x64 runs the server directly from the final MCPB. Manual runs leave the verified files in `sonjoo-release-bundle`. The existing tag workflow attaches them to the GitHub Release. MCP Registry submission remains separate.

## Prepare a release

1. Update the package version in `Cargo.toml`, run `cargo check` to refresh the workspace entry in `Cargo.lock`, and review both files. Run `python3 scripts/package_release.py version --tag vX.Y.Z` with the intended tag and check that `docs/releases/vX.Y.Z.md` matches it.
2. Check **Sonjoo CI**. Pull requests and pushes to `main` do not build installers. To test packaging before a release, open **Actions → Sonjoo release packages → Run workflow**, select the branch and run it. This builds and verifies the full package set without publishing.
3. After the release commit reaches `main`, create and push its version tag from that commit.

```sh
git switch main
git pull --ff-only
version=$(python3 scripts/package_release.py version)
git tag -a "v$version" -m "Sonjoo $version"
git push origin "v$version"
```

The tag must match the Cargo version. To supply release notes, include `docs/releases/vX.Y.Z.md` in the tagged commit. If the file is absent or empty, GitHub generates the notes.

To flag withdrawn builds in CLI checks, add a separate line such as `<!-- sonjoo-withdrawn: 1.2.3, 1.2.4 -->` to the latest stable release notes. Use exact versions without a leading `v` and carry the list into subsequent releases. Omit the line if there are no withdrawals. Publish a safe replacement as the latest stable release before listing a withdrawn build. The CLI never infers a withdrawal from a missing tag.

The documentation deployment reads the latest published tag and uploaded assets from GitHub after publication. Keep the local download snapshot in `docs/site/src/lib/release.json` tied to a published release.

Once the version check passes, GitHub runs all development checks and builds and tests the packages in parallel. Each tag builds its own bundle, independently of any run on `main` or manual rehearsal.

Publishing requires both jobs to succeed. The publisher downloads the immutable bundle by artifact ID from the same run, checks every packaged file against `SHA256SUMS`, and confirms the live tag still resolves to the validated commit. The publisher uses GitHub artifact attestations to sign `SHA256SUMS` before publication. This uses the workflow identity and requires no Apple or Windows certificate. If attestation fails, do not publish an unsigned replacement. Use a new version to ship changed binaries. If asset upload fails, inspect any draft GitHub created before retrying publication for that tag.

For a published tag, verify the downloaded checksum file with a current GitHub CLI before testing a portable upgrade. Set `version` to the release version without the leading `v`.

~~~sh
gh attestation verify SHA256SUMS --hostname github.com --repo sajaddp/sonjoo-seo-audit \
  --signer-workflow sajaddp/sonjoo-seo-audit/.github/workflows/release.yml \
  --source-ref "refs/tags/v$version" --deny-self-hosted-runners
~~~

## Download and run

Download the platform installer and `SHA256SUMS` from the same [GitHub Release](https://github.com/sajaddp/sonjoo-seo-audit/releases). Compare the installer's hash with the line for its exact filename.

- macOS or Linux with `shasum` use `shasum -a 256 filename`.
- Linux with GNU coreutils can use `sha256sum filename`.
- Windows PowerShell uses `Get-FileHash -Algorithm SHA256 filename`.

### Install the dashboard

- **macOS on Apple silicon.** Open the DMG, drag **Sonjoo** into **Applications**, and double-click it there. The DMG includes **Installation Help** for first-launch warnings and the portable CLI. See the [macOS installation guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/#if-macos-blocks-the-first-launch) if Gatekeeper blocks the app.
- **Windows.** Open the unsigned MSI and choose **Sonjoo** from the Start menu after setup. Windows may display an unknown publisher warning. Remove Sonjoo from **Settings → Apps → Installed apps**. [Microsoft SmartScreen guidance](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
- **Linux.** On Ubuntu 22.04, 24.04, or 26.04, or on Debian 12, open the DEB with your package installer or run `sudo apt install ./sonjoo-vX.Y.Z-x86_64-unknown-linux-gnu.deb` with the downloaded filename. Open **Sonjoo** from the application menu. To uninstall, run `sudo apt remove sonjoo`.

The launcher opens the local dashboard in your default browser. The dashboard process uses the CLI's audit history.

### Stop the dashboard before upgrading or uninstalling

Stop the background process before replacing or removing the installed app. After an upgrade, the launcher starts the new version.

- **macOS.** Run `/Applications/Sonjoo.app/Contents/Helpers/sonjoo desktop stop`.
- **Windows.** Run `& "$env:LOCALAPPDATA\Programs\Sonjoo\sonjoo.exe" desktop stop` in PowerShell.
- **Ubuntu or Debian.** Run `sonjoo desktop stop`.

### Use the portable CLI

On macOS or Linux, verify the portable archive with the same `SHA256SUMS` and extract it to a new directory. From there, run `./sonjoo desktop`. Run the executable with `--version` to confirm the release version.

### Use the installed Windows CLI

The MSI installs the CLI at `%LOCALAPPDATA%\Programs\Sonjoo\sonjoo.exe`. In PowerShell, check it with `& "$env:LOCALAPPDATA\Programs\Sonjoo\sonjoo.exe" --version`.

### Build the macOS app and DMG from source

Use Terminal on a Mac with Apple silicon to build the disk image. The release workflow builds and verifies the package on macOS 15. Install Git, [Rustup](https://rustup.rs/), Python 3.11 or newer, and the Xcode command-line tools. Run the commands from the repository root at the release tag you want to build.

```sh
target=aarch64-apple-darwin
rustup toolchain install
rustup target add "$target"
export CARGO_TARGET_DIR=target
version=$(python3 scripts/package_release.py version)
binary="target/$target/release/sonjoo"
output=target/release-packages
python3 -m venv target/dmg-tooling
target/dmg-tooling/bin/python -m pip install --require-hashes --only-binary=:all: \
  -r scripts/packaging/macos/requirements.txt

cargo build --locked --release --target "$target" --bin sonjoo
cargo metadata --locked --format-version 1 --filter-platform "$target" > target/cargo-metadata-macos.json
archive=$(python3 scripts/package_release.py package --target "$target" \
  --binary "$binary" --cargo-metadata target/cargo-metadata-macos.json --output "$output")
target/dmg-tooling/bin/python scripts/package_macos.py build --target "$target" --version "$version" \
  --binary "$binary" --cli-archive "$archive" --output-dir "$output"
python3 scripts/package_macos.py verify --target "$target" \
  --dmg "$output/sonjoo-v$version-$target.dmg" --version "$version"
```

Open the DMG under `target/release-packages` and drag Sonjoo to Applications. The local build requires no paid Apple Developer account.
