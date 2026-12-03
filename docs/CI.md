# GitHub Actions validation and releases

**Sonjoo CI** is the aggregate check to require for review-ready pull requests and merge groups. Its job validates both the classification and every selected job result. Required workflow entry points have no file-path trigger filter. Unknown paths, ambiguous commits, and workflow changes select comprehensive validation for the applicable lifecycle stage. [Required checks and skipped workflows](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)

Draft pull requests select relevant Markdown, Rust, and site checks. Their results appear as **Sonjoo draft feedback**. `ready_for_review` runs the full change-dependent selection. Changing the PR base revalidates the merge tree. A confirmed title or description edit allocates zero validation runners and uses a separate concurrency group and distinct check names. Unknown edits take the normal validation path. Draft and comprehensive runs cancel superseded runs within their own stage. Every main push covers its own range and merge queues cover each candidate group. [Pull request and merge-group events](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows) [Concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)

## Check inventory

| Check | Classification and lifecycle |
| --- | --- |
| Change classification and self-tests | Essential for substantive runs. Read the full Git range and check both the PR changes and GitHub's tested merge tree. Route registry and contract inputs to the generated docs and route the runs-and-findings page to its executable examples. |
| Markdown links and documentation assertions | Essential for affected documentation in draft, pre-merge, and full validation. Benchmark evidence-only changes select this route. |
| Skill copies, Rust formatting, Clippy, and Cargo targets | Essential fast development and comprehensive checks. Linux compiles, tests, and runs dependent runtime checks in one workspace. |
| Crawl benchmark smoke and fixture oracle | The separate smoke invocation repeated the native test. Enable the fixture oracle on the same invocation, retaining the native 100-page assertion and Python oracle. |
| Default and complete rule validation | Ordinary rule-target tests were repeated when both suites ran. The fast Cargo invocation hands off the exact `rule_validation` target only when complete validation is selected. The unchanged `--include-ignored` invocation runs the ordinary and opt-in tests together. Other Rust targets still run, and unknown Cargo layouts fall back to `--all-targets`. |
| Rule and benchmark verifier self-tests | Essential. They check the evidence and comparison tools independently of the outputs of a current run. |
| Chromium installation | Full Chromium is essential for the explicit executable paths used by the browser and rule verifiers. The separate headless shell download was redundant. |
| Board and HTTP entry checks | Essential for affected runtime changes. The CLI entry matrix checks MIME, status, retry and refusal behavior. The Playwright workflow checks dashboard interactions, authenticated APIs, reports, profiles, and exports. |
| Rust Chromium integration and cleanup | Essential for browser-scoped comprehensive validation. Browser transport/process checks cover behavior the dashboard suite does not assert. The signal cleanup harness now runs on the browser route that already selected it. The optional hundred-page browser stress test stays with scalability verification. |
| Chromium rule oracle, completeness verifier, and raw evidence artifact | Essential for selected rule changes and full release validation. The gate requires complete coverage and the successful Cargo invocation. Failed validation can still upload its evidence. |
| CLI, HTTP API, Rust and AI examples | Essential for affected examples. The Rust embedding example compiles a separate consumer. Other checks reuse the CLI Cargo built for the selected integration tests. A standalone example or MCP run still builds its CLI. |
| Linux, macOS and Windows MCP SDKs | Essential across platforms. macOS packaging uses its already-built release executable for the same SDK checks. Standalone macOS MCP builds remain when packaging is unselected, and Windows-latest verification remains distinct from the Windows Server 2022 MSI check. |
| Site build and browser tests | Essential for affected docs and generated content. Retain the site assertions and browser navigation, mobile and accessibility checks. |
| Release target compiler and platform package builds | Essential for affected packaging changes and releases. Keep the pinned Rust compiler, locked dependencies, Ubuntu 22.04 build target, macOS DMG, and Windows static-CRT MSI. |
| Package assembly, checksum receipt, and gate | Essential. Each smoke receives only its target package and a small shared checksum receipt. Immutable artifact IDs bind the receipts and final bundle to the current validation run. |
| Portable archive and installer smokes | All six are distinct. macOS verifies the portable CLI and DMG. Windows verifies MSI install, launcher and removal. Four Linux containers independently verify runtime, desktop metadata and install/remove behavior on Ubuntu 22.04, 24.04, 26.04, and Debian 12. |
| Release publication | Essential on a version tag. The tag and package version must agree. Publish only after comprehensive CI and package gates succeed, the exact bundle passes SHA-256 verification, and the live tag still points to the validated commit. A manual rehearsal stops after package verification. |
| Pages build, deploy, and public verification | Relevant site-input pushes to `main` and explicit rehearsals deploy. Previous unrelated pushes rebuilt and redeployed the site unnecessarily. The selector checks the complete range. A serialized queue retains earlier pending deployments. Static tests verify the deployment artifact and the live step checks HTTP, canonical links, sitemap, discovery and search. Deploy keeps its own narrowly scoped permissions. |
| Crawl Benchmark Lab | Essential manual workload. The selectable baseline, scale, Chromium and recovery profiles are independent of fast fixture verification, and raw artifacts are preserved. |

GitHub-managed Dependabot updates and dependency graph workflows retain their repository configuration.

## Build reuse and caching

Cargo integration tests build the CLI used by Python harnesses. The Linux job reuses those debug outputs on the same image and toolchain. macOS packaging uses the exact release CLI for its SDK checks. Separate target triples, required OS images and build profiles keep their own binaries. Package caches store Cargo dependency sources, and the release compiler rebuilds the executable. Rust cache keys include the runner, toolchain and lockfiles. PR builds can restore the appropriate published cache. Release source and Linux development cache writes are limited to their designated main or tag events. npm uses its lockfiles, the MCP Python requirements pin direct versions, and the macOS DMG Python dependencies require hashes. Caches are keyed to their respective inputs. [Cargo target selection](https://doc.rust-lang.org/cargo/commands/cargo-test.html#target-selection) [Cache restrictions](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache) [Playwright Chromium installation](https://playwright.dev/docs/browsers#chromium-new-headless-mode)

A PR run, main push, merge group and release tag each validates the tree selected by its event. Some may have identical content. Their successful results are not used to authorize a different commit, replace same-run release verification, or assume branch protection rules. The prior independent scalability audit and release verdict still apply. [Final scalability audit](benchmark-results/final-independent-audit.md)

## Measuring workflow cost

Use the GitHub Jobs API to sum `completed_at - started_at` for jobs that received runners. This is active runner time before billing multipliers or rounding. The active critical path sums the longest path through the job dependencies using those job durations. Wall time runs from `run_started_at` through the final job completion and includes queue and orchestration delays. The baseline and candidate below exercised the complete change selection.

| Hosted run | Runner jobs | Active runner time | Active critical path | Wall time |
| --- | ---: | ---: | ---: | ---: |
| [Baseline 54bd2de](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47096613168) | 18 | 30m 52s | 9m 02s | 9m 54s |
| [Canceled baseline edit pair](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47096537318) | 10 | 3m 00s | — | 47s |
| [Second baseline ce33c14](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47052730478) | 18 | 34m 05s | 7m 38s | 8m 06s |
| [Optimized 813f5b8](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47100032137) | 16 | 28m 57s | 8m 34s | 8m 41s |
| [Optimized description edit on the same head](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47100178271) | 0 | 0s | — | — |

Against the first successful baseline, the full run used 6.2% less active runner time and finished 12.3% sooner. The second successful baseline finished 35 seconds sooner than the candidate. Job placement, cache hits, and runner availability differed between runs. The measured wall-time change is inconclusive across these observations. The same-head description edit used zero runner time, emitted no `Sonjoo CI` result, and left the full run active.

The full run retained all six installer smoke jobs, the package and required aggregate gates, and all three MCP platforms. The independent audit checked both runs' rule artifacts with the original verifier. All 398 rule contracts and 2,495 case definitions, outcomes, scores, weights, and diagnostics matched. The Linux and macOS portable archives and the Linux DEB also matched the baseline checksums. The DMG and MSI are checked against the manifest in their own run, with native install verification.

GitHub accepted the updated Pages workflow on a non-main manual dispatch and skipped all deployment jobs. The workflow retains its main-only guard. Production Pages deployment and tag publication take place on their original lifecycle events. The release guard was exercised locally with matching and moved tags, missing artifact IDs, and corrupt bundles. [Pages branch guard run](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47100217506) [PR verification and evidence](https://github.com/sajaddp/sonjoo-seo-audit/pull/32)
