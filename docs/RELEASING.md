# Release Sonjoo

The release workflow publishes five portable desktop packages. Each includes the local dashboard, CLI, MCP server and notices. No setup program, Rust installation or administrator account is required to use them.

| Platform | File | Launch | CLI from the download folder |
| --- | --- | --- | --- |
| Windows x64 or ARM64 | `Sonjoo-vX.Y.Z-Windows-{x64,arm64}.zip` | Extract all and open Sonjoo.exe | `.\resources\sonjoo.exe` |
| Apple silicon | `Sonjoo-vX.Y.Z-macOS-arm64.zip` | Unzip and open Sonjoo.app | `./Sonjoo.app/Contents/Helpers/sonjoo` |
| Linux x64 or ARM64 | `Sonjoo-vX.Y.Z-Linux-{x64,arm64}.AppImage` | Allow execution and open the file | `./Sonjoo-vX.Y.Z-Linux-x64.AppImage` (use your filename) |

Each native smoke test opens the launcher twice, checks dashboard reuse, HTML, JavaScript, authenticated API, shutdown, CLI version, a local audit and MCP. The workflow also tests rendering with Edge on Windows ARM64, Chrome on macOS and Chromium on Debian 12 ARM64. The Mac app uses ad hoc signing without Apple notarization. The Windows launchers have no publisher certificate.

## MCP bundle

The package workflow uses Python 3.13 to build `sonjoo-vX.Y.Z.mcpb` once from the Apple silicon, Linux x64 and Windows x64 portable packages. On ARM64 Windows or Linux, configure your MCP client to run the matching portable CLI with `mcp` over stdio. It reads the version from `Cargo.toml` and the tools from `assets/mcp/tools.json`. Both the bundle and its `.mcpb.sha256` file appear in `SHA256SUMS`.

The workflow validates the manifest and icon with the MCPB CLI. The macOS and Windows build runners test the native server over stdio. Assembly checks the final MCPB commands, permissions, executable hashes, versions and tool catalogs against those results. Ubuntu 22.04 x64 runs the server directly from the final MCPB. Manual runs leave the verified files in `sonjoo-release-bundle`. The existing tag workflow attaches them to the GitHub Release. MCP Registry submission remains separate.

## Prepare a release

1. Update the package version in `Cargo.toml`, run `cargo check` to refresh the workspace entry in `Cargo.lock`, and review both files. Run `python3 scripts/package_release.py version --tag vX.Y.Z` with the intended tag and check that `docs/releases/vX.Y.Z.md` matches it.
2. Check **Sonjoo CI**. Pull requests and pushes to `main` do not build packages. To test packaging before a release, open **Actions → Sonjoo release packages → Run workflow**, select the branch and run it. This builds and verifies the full package set without publishing.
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

Publishing requires both jobs to succeed. The publisher downloads the immutable bundle by artifact ID from the same run, checks every packaged file against `SHA256SUMS`, and confirms the live tag still resolves to the validated commit. The publisher uses GitHub artifact attestations to attest each package and `SHA256SUMS` before publication. This uses the workflow identity and requires no Apple or Windows certificate. If attestation fails, do not publish an unsigned replacement. Use a new version to ship changed binaries. If asset upload fails, inspect any draft GitHub created before retrying publication for that tag.

For a published tag, verify the downloaded checksum file with a current GitHub CLI before testing a portable upgrade. Set `version` to the release version without the leading `v`.

~~~sh
gh attestation verify SHA256SUMS --hostname github.com --repo sajaddp/sonjoo-seo-audit \
  --signer-workflow sajaddp/sonjoo-seo-audit/.github/workflows/release.yml \
  --source-ref "refs/tags/v$version" --deny-self-hosted-runners
~~~

## Download and run

Download the portable package and `SHA256SUMS` from the same [GitHub Release](https://github.com/sajaddp/sonjoo-seo-audit/releases). Compare the download's hash with the line for its exact filename.

- macOS or Linux with `shasum` use `shasum -a 256 filename`.
- Linux with GNU coreutils can use `sha256sum filename`.
- Windows PowerShell uses `Get-FileHash -Algorithm SHA256 filename`.

Verify each package with the same `gh attestation verify` command above, substituting its filename for `SHA256SUMS`. This confirms the GitHub build origin. Windows or macOS may still warn about the publisher.

See the [launch guide](https://sajaddehshiri.ir/sonjoo-seo-audit/start/install/). Before replacing a package, run the CLI from the table above with `desktop stop`. Replace the whole app, extracted directory or AppImage. Audit history lives separately.

## Build a portable package locally

Use the matching native host with Python 3.13, the pinned Rust toolchain and the platform build tools (MSVC developer shell with Windows SDK, Xcode command-line tools or Linux squashfs-tools). Linux packaging downloads the pinned AppImage runtime and verifies its SHA-256 before use. Linux smoke tests also need desktop-file-utils.

~~~sh
target=$(rustc -vV | sed -n 's/^host: //p')
version=$(python3 scripts/package_release.py version)
SONJOO_RELEASE_TARGET="$target" cargo build --release --locked --target "$target" --bin sonjoo
cargo metadata --format-version 1 --locked --filter-platform "$target" > target/metadata.json
python3 scripts/package_release.py package --target "$target" --binary "target/$target/release/sonjoo" \
  --cargo-metadata target/metadata.json --output target/packages
~~~

On Windows, use the MSVC build steps in the [package workflow](../.github/workflows/release-packages.yml) for the static runtime and executable extension.
