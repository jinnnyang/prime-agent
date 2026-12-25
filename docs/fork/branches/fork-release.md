# fork-release

## Status
Active; extracted from `upstream/main` `1e2bfc6b2` by folding the former `publish-fork-releases` and `update-from-fork` work into one release-and-update branch.

## Purpose
Let the fork build and publish its own stable and nightly releases with accurate notes, assets, and pinned toolchain, and install/update Prime Agent from those fork release assets while preserving the recorded install source.

## Related issues
- #4: toolchain lock
- #38: stable release notes from CHANGELOG
- #90: nightly release body and beta install route
- #35, #37, #39: release bot permissions and runner capacity (repository configuration)
- #6: TS reference documentation; #8: e2e deadline flakes
- #17: record install source in marker and follow it on update
- #41: PowerShell update fallback when Git is outside trusted roots
- #131: Windows update fails on PowerShell temp-script handle
- #10: coreutils binary-mode checksum rows

## Behavior contract
- Stable releases publish the folded `CHANGELOG.md` section plus the install/update footer instead of an empty body.
- The rolling nightly release lists pending `.changes` bullets and the beta install route.
- Release packaging compares tar listings in POSIX form and uses portable checksum handling and runner labels.
- The repository pins Rust 1.98.1 so local and CI clippy use one toolchain, and CI resolves the TS reference locally before upstream.
- Fork workflow triggers avoid running upstream-only automation on every branch.
- `install.sh` and `install.ps1` download releases from the fork GitHub release page and verify SHA256SUMS, including coreutils binary-mode rows.
- The install marker records the effective source (`base`, plus optional `allow-http`/`prefix`) and `prime-agent update` follows that recorded base; environment overrides still win.
- Release assets serve installer pairs so updates follow the same channel as installation.
- Windows update falls back to system PowerShell when no trusted Git Bash exists and hands the ps1 installer a read-only script handle.
- Existing installs update from fork stable/nightly release metadata instead of upstream cloud storage.

## Replaced upstream behavior
- Stable release bodies came from hand-written text or were empty.
- The nightly release had a fixed four-line notice and no install command.
- CI used an unpinned contributor toolchain and downloaded the TS reference from the fork repository.
- Downloading installers and updates from the upstream R2 or upstream GitHub route.
- Updating without a recorded install base and failing on Windows when Git is outside trusted roots.

## Implementation boundaries
- Code areas: `crates/pa-cli/tests/interactive_daemon_e2e.rs`, `crates/pa-telemetry/src/sinks/file.rs`, `crates/pa-tui/src/input.rs`, `docs/toolchain-pin-rationale.md`, `rust-toolchain.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.github/workflows/codebase-health.yml`, `.github/workflows/contribution-gate.yml`, `.github/workflows/daily-stats.yml`, `.github/workflows/discussion-slack.yml`, `Makefile`, `scripts/release/release_notes.py`, `scripts/release/test_release_notes.py`, `scripts/release/test_release_publication.py`, `install-rust.sh`, `install.ps1`, `crates/pa-cli/src/installer_update.rs`, `crates/pa-cli/tests/installer_update_e2e.rs`, `crates/pa-cli/tests/installer_platform_map.rs`, `crates/pa-cli/tests/release_workflow.rs`, `crates/pa-core/src/update/installer.rs`, `crates/pa-core/src/update/release.rs`, `crates/pa-telemetry/src/platform.rs`, `scripts/release/test_channel_install.py`, `scripts/release/test_windows_channel_fallback.ps1`
- Settings or user-facing controls: release notes format and install footer; nightly beta install route; Rust toolchain selection; CI trigger scope; install source marker; update channel and base resolution; Windows PowerShell update path
- What must not be reintroduced: release version bumps; folding released `.changes` fragments into `CHANGELOG.md`; dependency or security bumps as part of a feature branch; upstream-only download base; unrecorded install source; Git-Bash-only Windows updates; mutable script handles for ps1 execution

## Verification
- Automated tests: `scripts/release/test_release_notes.py`, `scripts/release/test_release_publication.py`, `crates/pa-cli/tests/release_workflow.rs`, installer platform map tests, channel install scripts, `installer_update_e2e`, Windows channel fallback script, CI gate tests and fmt/clippy.
- Manual checks: Dispatch a dry-run nightly note render and inspect stable/nightly body output; confirm installer pair assets are referenced. Install from a fork release, inspect `.prime-agent-install`, then run `prime-agent update` and confirm the same base; test update on Windows without trusted Git Bash.
- Docker checks: Run `cargo fmt --all --check`, targeted release/installer tests, and the full workspace suite in the pinned Docker image.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: first in the recommended order so later branches use the pinned toolchain. Publication and install/update share the `release.yml` asset routes and the installer contracts, so they stay in one branch rather than rebasing a consumption branch on top of a publication branch.

## Rebase notes
- Upstream touchpoints: `.github/workflows/*`, `Makefile`, `rust-toolchain.toml`, `scripts/release/*`, `install-rust.sh`, `install.ps1`, update installer/release modules, CLI installer update, release asset publication.
- Known conflict areas: Release workflow YAML, Makefile targets, release publication tests, installer scripts, and the update funnel tests.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

### Publication

- `86c0f7660` ci: trigger only on main
- `502ef6be0` fix(ci): clear the three gates that were red on main (#3)
- `fbc8604d2` ci: resolve the TS reference locally first, then upstream (#5)
- `b5ed34bc6` fix(release): compare the tar listing in POSIX form so packaging works on Windows
- `5e5340452` fix(release): portable sums-row awk and the retired macos-14 runner label
- `28daeabd6` feat(release): publish the folded CHANGELOG section as the stable release notes (#40)
- `903e3d216` test(release): pin the nightly release body's sections and beta install route
- `b0fba8d4d` feat(release): render the rolling nightly body from the pending changes

### Install and update

- `69498543c` feat(install): download releases from a GitHub release page (#1)
- `e93ef6df2` fix(install): accept coreutils binary-mode SHA256SUMS rows (#10)
- `bb10b60c8` feat(install): record the install source in the marker; updates follow it (#17, PR 1) (#18)
- `62b93c23c` feat(release): serve the installer pairs as release assets; updates follow them (#19)
- `b2fb68132` fix(update): fall back to the system PowerShell when no trusted Git Bash exists (#43)
- `019794c20` fix(update): hand the ps1 installer a read-only script handle (#132)

The old nightly-body commit `49b07f841` was empty after the earlier release-body commits and was not carried.
