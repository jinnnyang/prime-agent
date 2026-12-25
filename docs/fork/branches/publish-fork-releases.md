# publish-fork-releases

## Status
Planned; extract from `upstream/main` `1e2bfc6b2` as the first integration branch.

## Purpose
Let the fork build and publish its own stable and nightly releases with accurate notes, assets, and pinned toolchain.

## Related issues
- #4: toolchain lock
- #38: stable release notes from CHANGELOG
- #90: nightly release body and beta install route
- #35, #37, #39: release bot permissions and runner capacity (repository configuration)
- #6: TS reference documentation; #8: e2e deadline flakes

## Behavior contract
- Stable releases publish the folded `CHANGELOG.md` section plus the install/update footer instead of an empty body.
- The rolling nightly release lists pending `.changes` bullets and the beta install route.
- Release packaging compares tar listings in POSIX form and uses portable checksum handling and runner labels.
- The repository pins Rust 1.98.1 so local and CI clippy use one toolchain, and CI resolves the TS reference locally before upstream.
- Fork workflow triggers avoid running upstream-only automation on every branch.

## Replaced upstream behavior
- Stable release bodies came from hand-written text or were empty.
- The nightly release had a fixed four-line notice and no install command.
- CI used an unpinned contributor toolchain and downloaded the TS reference from the fork repository.

## Implementation boundaries
- Code areas: `crates/pa-cli/tests/interactive_daemon_e2e.rs`, `crates/pa-telemetry/src/sinks/file.rs`, `crates/pa-tui/src/input.rs`, `docs/toolchain-pin-rationale.md`, `rust-toolchain.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.github/workflows/codebase-health.yml`, `.github/workflows/contribution-gate.yml`, `.github/workflows/daily-stats.yml`, `.github/workflows/discussion-slack.yml`, `Makefile`, `scripts/release/release_notes.py`, `scripts/release/test_release_notes.py`, `scripts/release/test_release_publication.py`
- Settings or user-facing controls: release notes format and install footer; nightly beta install route; Rust toolchain selection; CI trigger scope
- What must not be reintroduced: release version bumps; folding released `.changes` fragments into `CHANGELOG.md`; dependency or security bumps as part of a feature branch

## Verification
- Automated tests: `scripts/release/test_release_notes.py`, `scripts/release/test_release_publication.py`, `crates/pa-cli/tests/release_workflow.rs`, CI gate tests and fmt/clippy.
- Manual checks: Dispatch a dry-run nightly note render and inspect stable/nightly body output; confirm installer pair assets are referenced.
- Docker checks: Run `cargo fmt --all --check`, targeted release-script tests, and the full workspace suite in the pinned Docker image.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: first in the recommended order so later branches use the pinned toolchain; shared `release.yml` hunks with `update-from-fork` land here first, then `update-from-fork` rebases on top.

## Rebase notes
- Upstream touchpoints: `.github/workflows/*`, `Makefile`, `rust-toolchain.toml`, `scripts/release/*`.
- Known conflict areas: Release workflow YAML, Makefile targets, and release publication tests are edited by both this branch and `update-from-fork`.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `5369766e0` ci: trigger only on main
- `27ca64aaa` fix(ci): clear the three gates that were red on main (#3)
- `477d9ac64` ci: resolve the TS reference locally first, then upstream (#5)
- `7aa7f9197` fix(release): compare the tar listing in POSIX form so packaging works on Windows
- `73cdb918b` fix(release): portable sums-row awk and the retired macos-14 runner label
- `e8d1680f4` feat(release): publish the folded CHANGELOG section as the stable release notes (#40)
- `9bbd247f7` test(release): pin the nightly release body's sections and beta install route
- `d88ee1a83` feat(release): render the rolling nightly body from the pending changes
- `49b07f841` feat(release): give the rolling nightly release the pending changes and the beta install route (#90)
