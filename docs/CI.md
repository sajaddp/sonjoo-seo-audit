# GitHub Actions validation and releases

**Sonjoo CI** is the aggregate check to require for review-ready pull requests and merge groups. Its job validates both the classification and every selected job result. Required workflow entry points have no file-path trigger filter. Unknown paths, ambiguous commits, and workflow changes select comprehensive validation for the applicable lifecycle stage. [Required checks and skipped workflows](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)

Draft pull requests select relevant Markdown, Rust, and site checks. Their results appear as **Sonjoo draft feedback**. `ready_for_review` runs the full change-dependent selection. Changing the PR base revalidates the merge tree. A confirmed title or description edit allocates zero validation runners and uses a separate concurrency group and distinct check names. Unknown edits take the normal validation path. Draft and comprehensive runs cancel superseded runs within their own stage. Every main push covers its own range and merge queues cover each candidate group. [Pull request and merge-group events](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows) [Concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)

## Check inventory

| Check | Classification and lifecycle |
| --- | --- |
| Change classification and self-tests | Essential for substantive runs. Read the full Git range and check both the PR changes and GitHub's tested merge tree. Route registry and contract inputs to the generated docs and route the runs-and-findings page to its executable examples. |
| Markdown links and documentation assertions | Essential for affected documentation in draft, pre-merge, and full validation. Benchmark evidence-only changes select this route. |
| Skill copies, Rust formatting, Clippy, and Cargo targets | Essential fast development and comprehensive checks. When selected, **Rust checks**, **Dashboard and browser checks**, and **Rule validation** start in parallel after change classification. |
| Crawl benchmark smoke and fixture oracle | The native 100-page smoke test exercises the Python fixture oracle in the same invocation. |
| Default and complete rule validation | When complete validation is selected, the rule target runs once with `--include-ignored` to cover the ordinary and opt-in tests. Other Rust targets still run, and unknown Cargo layouts fall back to `--all-targets`. |
| Rule and benchmark verifier self-tests | Essential. They check the evidence and comparison tools independently of the outputs of a current run. |
| Chromium installation | Browser and rule verifiers use the full Chromium executable installed by Playwright. |
| Board and HTTP entry checks | Essential for affected runtime changes. The CLI entry matrix checks MIME, status, retry and refusal behavior. The Playwright workflow checks dashboard interactions, authenticated APIs, reports, profiles, and exports. |
| Rust Chromium integration and cleanup | Essential for browser-scoped comprehensive validation. Browser transport/process checks cover behavior the dashboard suite does not assert. The same browser selection exercises cleanup after signals. The optional hundred-page browser stress test stays with scalability verification. |
| Chromium rule oracle, completeness verifier, and raw evidence artifact | Essential for selected rule changes and full release validation. The gate requires complete coverage and the successful Cargo invocation. Failed validation can still upload its evidence. |
| CLI, HTTP API, Rust and AI examples | Essential for affected examples. The Rust embedding example compiles a separate consumer. The other examples and Linux MCP checks reuse the Rust job's CLI. When Rust tests are unselected, the job builds the CLI once for the selected examples and SDK checks. |
| Linux, macOS and Windows MCP SDKs | Essential across platforms. macOS packaging uses its already-built release executable for the same SDK checks. Standalone macOS MCP builds remain when packaging is unselected, and Windows-latest verification remains distinct from the Windows Server 2022 MSI check. |
| Site build and browser tests | Essential for affected docs and generated content. Retain the site assertions and browser navigation, mobile and accessibility checks. |
| Release target compiler and platform package builds | Essential for affected packaging changes and releases. Keep the pinned Rust compiler, locked dependencies, Ubuntu 22.04 build target, macOS DMG, and Windows static-CRT MSI. |
| Package assembly, checksum receipt, and gate | Essential. Each smoke receives only its target package and a small shared checksum receipt. Immutable artifact IDs bind the receipts and final bundle to the current validation run. |
| Portable archive and installer smokes | All six are distinct. macOS verifies the portable CLI and DMG. Windows verifies MSI install, launcher and removal. Four Linux containers independently verify runtime, desktop metadata and install/remove behavior on Ubuntu 22.04, 24.04, 26.04, and Debian 12. |
| Release publication | Essential on a version tag. The tag and package version must agree. Publish only after comprehensive CI and package gates succeed, the exact bundle passes SHA-256 verification, and the live tag still points to the validated commit. A manual rehearsal stops after package verification. |
| Pages build, deploy, and public verification | Relevant site-input pushes to `main` and explicit rehearsals deploy. The selector checks the complete range. A serialized queue retains earlier pending deployments. Static tests verify the deployment artifact and the live step checks HTTP, canonical links, sitemap, discovery and search. Deploy keeps its own narrowly scoped permissions. |
| Crawl Benchmark Lab | Essential manual workload. The selectable baseline, scale, Chromium and recovery profiles are independent of fast fixture verification, and raw artifacts are preserved. |

GitHub-managed Dependabot updates and dependency graph workflows retain their repository configuration.

## Build reuse and caching

Cargo integration tests build the CLI used by the Python harnesses in the same job. The three Linux jobs restore the same Rust dependency cache, keyed by runner, toolchain and Cargo inputs. The Rust job can save that cache on pushes to `main`. Both Chromium jobs use the browser lockfile for npm caching and install Playwright's full Chromium independently. The Linux MCP checks use their own npm lockfile and Python requirements for caching.

Independent runners compile the local targets they need. This can lower wall time while adding compilation and browser setup time across runners, especially on cold caches. Passing build artifacts between jobs would add a dependency on the producer and transfer overhead. macOS packaging uses the exact release CLI for its SDK checks. Separate target triples, required OS images and build profiles keep their own binaries. Package caches store Cargo dependency sources, and the release compiler rebuilds the executable. Release source cache writes are limited to their designated events. The macOS DMG Python dependencies require hashes. [Cargo target selection](https://doc.rust-lang.org/cargo/commands/cargo-test.html#target-selection) [Cache restrictions](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache) [Playwright Chromium installation](https://playwright.dev/docs/browsers#chromium-new-headless-mode)

A PR run, main push, merge group and release tag each validates the tree selected by its event. Some may have identical content. Their successful results are not used to authorize a different commit, replace same-run release verification, or assume branch protection rules. The crawl benchmark publishes workload measurements with its own scope and limitations. [Current benchmark results](benchmark-results/current.md)

## Measuring workflow cost

Use the GitHub Jobs API to sum `completed_at - started_at` for jobs that received runners. This gives active runner time before billing multipliers or rounding. The active critical path is the longest duration along selected job dependencies. Wall time runs from the workflow's `run_started_at` through the final job completion and includes queue and orchestration delays. Compare like change selections and account for runner placement and cache conditions.
