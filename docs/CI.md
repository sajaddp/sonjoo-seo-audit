# GitHub Actions validation and releases

**Sonjoo CI** is the aggregate check to require for review-ready pull requests and merge groups. Its job validates both the classification and every selected job result. Required workflow entry points have no file-path trigger filter. Unknown paths, ambiguous commits, and workflow changes select comprehensive validation for the applicable lifecycle stage. [Required checks and skipped workflows](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)

Draft pull requests select relevant Markdown, Rust, Lean, and site checks. Their results appear as **Sonjoo draft feedback**. `ready_for_review` runs the full change-dependent selection. Changing the PR base revalidates the merge tree. A confirmed title or description edit allocates zero validation runners and uses a separate concurrency group and distinct check names. Unknown edits take the normal validation path. Draft and comprehensive runs cancel superseded runs within their own stage. Every main push covers its own range and merge queues cover each candidate group. [Pull request and merge-group events](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows) [Concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)

## Check inventory

| Check | Classification and lifecycle |
| --- | --- |
| Change classification and self-tests | Essential for substantive runs. Read the full Git range and check both the PR changes and GitHub's tested merge tree. Route registry and contract inputs to the generated docs and route the runs-and-findings page to its executable examples. |
| Lean memory proof | Changes to `src/resource.rs`, `src/resource/` or `proofs/` require the proof and generated Rust comparison. Comprehensive fallback runs include Lean. Run **Lean memory proof** manually from Actions when needed. |
| Markdown links and documentation assertions | Essential for affected documentation in draft, pre-merge, and full validation. Release notes, the scoring evidence matrix and benchmark CSVs select this route. The published methodology also selects site checks. The custom extraction and troubleshooting guides select Rust checks because Rust tests include their text. |
| Skill copies, Rust formatting, Clippy, and Cargo targets | Essential fast development and comprehensive checks. When selected, **Rust checks**, **Dashboard and browser checks**, and **Rule validation** start in parallel after change classification. |
| Crawl benchmark smoke and fixture oracle | The native 100-page smoke test exercises the Python fixture oracle in the same invocation. |
| Default and complete rule validation | When complete validation is selected, the rule target runs once with `--include-ignored` to cover the ordinary and opt-in tests. Other Rust targets still run, and unknown Cargo layouts fall back to `--all-targets`. |
| Rule and benchmark verifier self-tests | Essential. They check the evidence and comparison tools independently of the outputs of a current run. |
| Chromium installation | Browser and rule verifiers use the full Chromium executable installed by Playwright. |
| Board and HTTP entry checks | Essential for affected runtime changes. The CLI entry matrix checks MIME, status, retry and refusal behavior. The Playwright workflow checks dashboard interactions, authenticated APIs, reports, profiles, and exports. |
| Rust Chromium integration and cleanup | Essential for browser-scoped comprehensive validation. Browser transport/process checks cover behavior the dashboard suite does not assert. The same browser selection exercises cleanup after signals. The optional hundred-page browser stress test stays with scalability verification. |
| Chromium rule oracle, completeness verifier, and raw evidence artifact | Essential for selected rule changes and full release validation. The gate requires complete coverage and the successful Cargo invocation. Failed validation can still upload its evidence. |
| CLI, HTTP API, Rust and AI examples | Essential for affected examples. The Rust embedding example compiles a separate consumer. The other examples and Linux MCP checks reuse the Rust job's CLI. When Rust tests are unselected, the job builds the CLI once for the selected examples and SDK checks. |
| Linux, macOS and Windows MCP SDKs | Development runs use the Linux test CLI and standalone builds on Apple silicon and Windows. Tagged runs use the packaged CLI on Apple silicon and keep the Windows SDK check separate from MSI testing. |
| Site build and browser tests | Essential for affected docs and generated content. Retain the site assertions and browser navigation, mobile and accessibility checks. |
| Release target compiler and platform package builds | Version tags and manual package runs use the pinned Rust compiler, locked dependencies, Ubuntu 22.04 build target, macOS DMG, and Windows static-CRT MSI. |
| Package assembly, checksum receipt, and gate | macOS and Windows test their native executables during the build. Assembly checks the package hashes and matches the final MCPB payloads to those tested binaries and tool catalogs. Ubuntu 22.04 x64 executes the final MCPB. Other Linux jobs download their target package and checksum receipt. Immutable artifact IDs bind the receipts and final bundle to the current validation run. |
| Portable archive and installer smokes | All five targets run on native hardware. macOS verifies the portable CLI and DMG. Windows verifies MSI install, launcher and removal. Both Linux architectures run in stock Ubuntu 22.04, 24.04, 26.04 and Debian 12 containers. Each checks both CLI launches, dashboard, desktop metadata and package removal. Identical portable and installed CLIs in one container share a static audit and MCP check. Debian ARM64 also tests Chromium. |
| Release publication | Essential on a version tag. The tag and package version must agree. Publish only after comprehensive CI and package gates succeed, the exact bundle passes SHA-256 verification, and the live tag still points to the validated commit. A manual rehearsal stops after package verification. |
| Pages build, deploy, and public verification | Relevant site-input pushes to `main` and explicit rehearsals deploy. The selector checks the complete range. A serialized queue retains earlier pending deployments. Static tests verify the deployment artifact and the live step checks HTTP, canonical links, sitemap, discovery and search. Deploy keeps its own narrowly scoped permissions. |
| Crawl Benchmark Lab | Essential manual workload. The selectable baseline, scale, Chromium and recovery profiles are independent of fast fixture verification, and raw artifacts are preserved. |

GitHub-managed Dependabot updates and dependency graph workflows retain their repository configuration.

Standalone Rust integration test edits select Rust checks. The browser, benchmark and rule targets keep their additional suites. Browser fixtures and log verification scripts select Rust and browser checks. A mixed change uses the union of all affected checks.

## Build reuse and caching

The dashboard and reports groups run on separate Linux runners with independent servers and audit databases. Both groups must pass. Run `python3 scripts/verify_workflows.py --playwright` locally for both groups or add `--browser-group dashboard` or `--browser-group reports` to run one. The dashboard job builds the CLI and runs the shared API and CLI scenarios once, along with log integration and Chromium cleanup checks. The reports job gets its CLI from the browser transport tests and creates its own audits. The dashboard npm cache key covers both the Playwright and Audit Studio lockfiles.

The Linux jobs share a Rust dependency cache keyed by runner, toolchain and Cargo inputs. The Rust job can save that cache on pushes to `main`. Linux validation builds omit debug symbols and keep debug assertions enabled. Their cache excludes installed Cargo tools. The standalone MCP jobs omit symbols only for Sonjoo so they can reuse existing dependency builds. Each browser and rule job installs Chromium independently. The Linux MCP checks cache npm and Python dependencies separately.

Independent runners compile the local targets they need. This can lower wall time while adding compilation and browser setup time across runners, especially on cold caches. Passing build artifacts between jobs would add a dependency on the producer and transfer overhead. macOS packaging uses the exact release CLI for its SDK checks. Separate target triples, required OS images and build profiles keep their own binaries. Package jobs cache dependency sources. macOS also caches compiled dependencies per target. Manual package runs on `main` can refresh those release caches. The release executable is always built from the checked-out source. The macOS DMG Python dependencies require hashes. [Cargo target selection](https://doc.rust-lang.org/cargo/commands/cargo-test.html#target-selection) [Cache restrictions](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache) [Playwright Chromium installation](https://playwright.dev/docs/browsers#chromium-new-headless-mode)

## Release validation and runner recovery

Pull requests, merge groups and pushes to `main` run development checks only. These can compile test binaries and check MCPB inputs and checksums locally. Even changes to packaging scripts or workflows leave installer builds and package smoke tests to **Sonjoo release packages**.

| Event | Development checks | Build and test all five platforms | Publish |
| --- | --- | --- | --- |
| Pull request, merge group or push to `main` | Selected by changes and draft status | No | No |
| Manual **Run workflow** in **Sonjoo release packages** | Version check only | Yes | No |
| Push a matching `vX.Y.Z` tag | Full | Yes | After both pass |

A tag starts validation and packaging in parallel after the version check. Package assembly runs the MCPB input and checksum self-tests once on tags. Development runs check them during classification. Publishing uses the verified bundle from that run. See [release preparation](RELEASING.md#prepare-a-release).

**Retry unavailable hosted runners** retries failed jobs at most twice when GitHub explicitly reports that a hosted runner could not acquire a job. It accepts only the resulting aggregate gate failures alongside those unassigned jobs. Test failures, manual cancellations, fork PRs and superseded PR heads do not qualify. The workflow loads its policy from the default branch and reads only GitHub metadata.

The crawl benchmark publishes workload measurements with its own scope and limitations. [Run isolated Linux measurements](CRAWL_BENCHMARK.md#isolated-linux-measurements)

## Measuring workflow cost

Use the GitHub Jobs API to sum `completed_at - started_at` for jobs that received runners. This gives active runner time before billing multipliers or rounding. The active critical path is the longest duration along selected job dependencies. Wall time runs from the workflow's `run_started_at` through the final job completion and includes queue and orchestration delays. Compare like change selections and account for runner placement and cache conditions.
