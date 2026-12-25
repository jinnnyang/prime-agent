# update-from-fork

## Status
Planned; extract from `upstream/main` `1e2bfc6b2`.

## Purpose
Install and update Prime Agent from this fork's release assets while preserving the recorded install source.

## Related issues
- #17: record install source in marker and follow it on update
- #41: PowerShell update fallback when Git is outside trusted roots
- #131: Windows update fails on PowerShell temp-script handle
- #10: coreutils binary-mode checksum rows

## Behavior contract
- `install.sh` and `install.ps1` download releases from the fork GitHub release page and verify SHA256SUMS, including coreutils binary-mode rows.
- The install marker records the effective source marker (`base`, plus optional `allow-http`/`prefix`) and `prime-agent update` follows that recorded base; environment overrides still win.
- Release assets serve installer pairs so updates follow the same channel as installation.
- Windows update falls back to system PowerShell when no trusted Git Bash exists and hands the ps1 installer a read-only script handle.
- Existing installs update from fork stable/nightly release metadata instead of upstream cloud storage.

## Replaced upstream behavior
- Downloading installers and updates from the upstream R2 or upstream GitHub route.
- Updating without a recorded install base and failing on Windows when Git is outside trusted roots.

## Implementation boundaries
- Code areas: `install-rust.sh`, `install.ps1`, `crates/pa-cli/src/installer_update.rs`, `crates/pa-cli/tests/installer_update_e2e.rs`, `crates/pa-cli/tests/installer_platform_map.rs`, `crates/pa-cli/tests/release_workflow.rs`, `crates/pa-core/src/update/installer.rs`, `crates/pa-core/src/update/release.rs`, `crates/pa-telemetry/src/platform.rs`, `scripts/release/test_channel_install.py`, `scripts/release/test_windows_channel_fallback.ps1`
- Settings or user-facing controls: install source marker; update channel and base resolution; Windows PowerShell update path
- What must not be reintroduced: upstream-only download base; unrecorded install source; Git-Bash-only Windows updates; mutable script handles for ps1 execution

## Verification
- Automated tests: Installer platform map tests, channel install scripts, `installer_update_e2e`, `release_workflow`, and Windows channel fallback script.
- Manual checks: Install from fork release, inspect `.prime-agent-install`, then run `prime-agent update` and confirm the same base; test update on Windows without trusted Git Bash.
- Docker checks: Run targeted installer/update tests and the full workspace suite in Docker; also verify Windows install/update scripts where available.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `publish-fork-releases` for release asset publication and workflow contract
- Merge order: after `publish-fork-releases`; recommended last because it rebases on the shared release workflow.

## Rebase notes
- Upstream touchpoints: `install-rust.sh`, `install.ps1`, update installer/release modules, CLI installer update, release asset publication.
- Known conflict areas: `.github/workflows/release.yml`, `scripts/release/test_release_publication.py`, and release workflow tests overlap with `publish-fork-releases`; rebase and keep publication in the release branch and client consumption here unless a hunk is atomically shared.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `dd58ac8e9` feat(install): download releases from a GitHub release page (#1)
- `fcd15c2dc` fix(install): accept coreutils binary-mode SHA256SUMS rows (#10)
- `520652019` feat(install): record the install source in the marker; updates follow it (#17, PR 1) (#18)
- `cbba25cda` feat(release): serve the installer pairs as release assets; updates follow them (#19)
- `e310d3038` fix(update): fall back to the system PowerShell when no trusted Git Bash exists (#43)
- `19144cd1e` fix(update): hand the ps1 installer a read-only script handle (#132)
