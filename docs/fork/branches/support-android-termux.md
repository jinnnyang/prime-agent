# support-android-termux

## Status
Candidate; open issue #130, not implemented in the current history.

## Purpose
Make Prime Agent installable and runnable on Android aarch64 Termux from fork releases.

## Related issues
- #130: Android/Termux aarch64 artifact and bionic glibc-gate failure

## Behavior contract
- Publish an Android/Termux aarch64 artifact or explicitly define the supported installation route; the artifact must use an interpreter and libraries executable on bionic rather than a glibc-only ELF.
- The installer detects Android/bionic before the glibc `ldd --version` gate, then either selects the Android path or reports the exact unsupported-platform reason.
- Install and update channels carry the Android artifact in their release metadata and checksum verification.
- Document the Termux gating command and any required runtime package constraints in the fork install docs.

## Replaced upstream behavior
- No Android artifact in the release matrix; `linux-arm64` cannot execute on bionic.
- The installer dies at the glibc check because `ldd` is absent on Android.

## Implementation boundaries
- Code areas: `install-rust.sh`, `release packaging and manifest scripts`, `fork release workflow matrix`, `update/install documentation`
- Settings or user-facing controls: Android/Termux target support and installer platform detection; release artifact naming and checksum metadata
- What must not be reintroduced: assuming `linux-arm64` glibc binaries run on Android; silently skipping the platform check; mixing bionic and glibc runtime assumptions

## Verification
- Automated tests: Execute the published artifact on an aarch64 Termux environment; confirm the installer reaches the right branch before any glibc probe and verifies checksums.
- Manual checks: Run on Termux (F-Droid) with a fresh home; check both direct release install and update path; record the visible platform error if a target is intentionally unsupported.
- Docker checks: Docker can run packaging/unit checks; Termux device is the required cross-platform verifier.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `publish-fork-releases` and `update-from-fork`
- Merge order: after the seven core branches, once release matrix and installer contracts exist.

## Rebase notes
- Upstream touchpoints: Installer platform gate, release artifact matrix, manifest/checksum metadata, install docs.
- Known conflict areas: Requires a clear scope decision from #130 before coding; do not assume a glibc wrapper is the intended solution.
- Last reviewed upstream commit: `1e2bfc6b2`.
