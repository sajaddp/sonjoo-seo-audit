# Release Sonjoo

The [release workflow](../.github/workflows/release.yml) builds with a pinned Rust toolchain and `Cargo.lock`. Each installer and portable CLI archive is named with the Cargo version and target triple.

| Platform | Desktop installer | Portable CLI | Release check |
| --- | --- | --- | --- |
| macOS on Apple silicon | `aarch64-apple-darwin.dmg` | `aarch64-apple-darwin.tar.gz` | Install and launch the Finder app on macOS 15 |
| Ubuntu and Debian on x64 | `x86_64-unknown-linux-gnu.deb` | `x86_64-unknown-linux-gnu.tar.gz` | Install, run, and remove Sonjoo on Ubuntu 22.04, 24.04, 26.04, and Debian 12 |
| Windows on x64 | `x86_64-pc-windows-msvc.msi` | `x86_64-pc-windows-msvc.zip` | Install from MSI, run the Start menu launcher, and uninstall on Windows Server 2022 |

The workflow checks `SHA256SUMS` against the final files. The portable checks exercise the embedded version, dashboard HTML and JavaScript, and authenticated API on a system-only `PATH`. The installer checks also exercise the installed binaries and launcher integration.

## Prepare a release

1. Update the package version in `Cargo.toml`, run `cargo check` to refresh the workspace entry in `Cargo.lock`, and review both files.
2. Open a PR and verify **Sonjoo release packages**. After the workflow reaches `main`, you can run it manually from Actions to download the `sonjoo-release-bundle` artifact for a trial run.
3. Configure the Windows signing environment before pushing a release tag.
4. After the release commit reaches `main`, create and push its version tag from that commit.

```sh
git switch main
git pull --ff-only
version=$(python3 scripts/package_release.py version)
git tag -a "v$version" -m "Sonjoo $version"
git push origin "v$version"
```

The tag must match the Cargo version. A matching tag push publishes a GitHub Release only after every package check passes. Manual runs and PRs produce workflow artifacts with unsigned Windows executables and MSI and can run in a private repository before the signing environment is configured. Use a new version to ship changed binaries. If asset upload fails, inspect any draft GitHub created before retrying publication for that tag.

### Windows signing for tagged releases

Create an Azure Artifact Signing **Public Trust** certificate profile and an Entra application. Assign **Artifact Signing Certificate Profile Signer** at the certificate profile scope. Configure the application to trust the GitHub OIDC subject `repo:sajaddp/sonjoo-seo-audit:environment:windows-release-signing` with audience `api://AzureADTokenExchange`. [Microsoft OIDC setup](https://github.com/Azure/artifact-signing-action/blob/main/docs/OIDC.md)

In GitHub, create the `windows-release-signing` environment and restrict deployments to release tags matching `v*`. Add the environment secrets `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, and `AZURE_SUBSCRIPTION_ID`. Add the environment variables `ARTIFACT_SIGNING_ENDPOINT`, `ARTIFACT_SIGNING_ACCOUNT`, and `ARTIFACT_SIGNING_PROFILE` from the signing account. Protect release tags so only release maintainers can create or update them.

On a tag push, the workflow signs and timestamps both executables before packaging, signs the final MSI, then verifies the installer and executable signatures before publication. SmartScreen can still show a reputation warning for a new direct download. [Microsoft SmartScreen guidance](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)

## Download and run

Download the platform installer and `SHA256SUMS` from the same [GitHub Release](https://github.com/sajaddp/sonjoo-seo-audit/releases). Compare the installer's hash with the line for its exact filename.

- macOS or Linux with `shasum` use `shasum -a 256 filename`.
- Linux with GNU coreutils can use `sha256sum filename`.
- Windows PowerShell uses `Get-FileHash -Algorithm SHA256 filename`.

### Install the dashboard

- **macOS.** Open the DMG, drag **Sonjoo** into **Applications**, and double-click it there. The bundled app uses an ad hoc signature. Apple notarization is unavailable for this release configuration, so Gatekeeper may block an internet download. You can [build the app from source](#build-the-macos-app-and-dmg-from-source) and use your local DMG.
- **Windows.** Open the MSI and choose **Sonjoo** from the Start menu after setup. Remove it from **Settings → Apps → Installed apps**.
- **Linux.** On Ubuntu 22.04, 24.04, or 26.04, or on Debian 12, open the DEB with your package installer or run `sudo apt install ./sonjoo-vX.Y.Z-x86_64-unknown-linux-gnu.deb` with the downloaded filename. Open **Sonjoo** from the application menu. To uninstall, run `sudo apt remove sonjoo`.

The launcher opens the local dashboard in your default browser. The dashboard process uses the CLI's audit history.

### Stop the dashboard before upgrading or uninstalling

Stop the background process before replacing or removing the installed app. After an upgrade, the launcher starts the new version.

- **macOS.** Run `/Applications/Sonjoo.app/Contents/Helpers/sonjoo desktop stop`.
- **Windows.** Run `& "$env:LOCALAPPDATA\Programs\Sonjoo\sonjoo.exe" desktop stop` in PowerShell.
- **Ubuntu or Debian.** Run `sonjoo desktop stop`.

### Use the portable CLI

Verify the portable archive with the same `SHA256SUMS` and extract it to a new directory. From there, run `./sonjoo desktop` on macOS or Linux, or `.\sonjoo.exe desktop` in PowerShell. Run the executable with `--version` to confirm the release version.

### Build the macOS app and DMG from source

On Apple silicon, install Git, [Rustup](https://rustup.rs/), Python 3.11 or newer, and the Xcode command-line tools. Run the commands from the repository root at the release tag you want to build.

```sh
toolchain=1.100.1
target=aarch64-apple-darwin
rustup toolchain install "$toolchain" --profile minimal --target "$target"
export CARGO_TARGET_DIR=target
version=$(python3 scripts/package_release.py version)
binary="target/$target/release/sonjoo"
output=target/release-packages

rustup run "$toolchain" cargo build --locked --release --target "$target" --bin sonjoo
rustup run "$toolchain" cargo metadata --locked --format-version 1 --filter-platform "$target" > target/cargo-metadata-macos.json
archive=$(python3 scripts/package_release.py package --target "$target" \
  --binary "$binary" --cargo-metadata target/cargo-metadata-macos.json --output "$output")
python3 scripts/package_macos.py build --version "$version" \
  --binary "$binary" --cli-archive "$archive" --output-dir "$output"
python3 scripts/package_macos.py verify \
  --dmg "$output/sonjoo-v$version-$target.dmg" --version "$version"
```

Open the DMG under `target/release-packages` and drag Sonjoo to Applications. The local build requires no paid Apple Developer account.
