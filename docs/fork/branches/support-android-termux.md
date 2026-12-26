# support-android-termux

## Status
Implemented on `support-android-termux` at `4ef8cb4e9`, verified on an aarch64 Android 16 Termux 0.118.3 device (`vivo-v2527a`) on 2026-12-26 against stable 0.10.10; the `prime-agent update` re-install path remains to be verified with the release/update integration selected.

## Purpose
Make Prime Agent installable and runnable on Android aarch64 Termux from fork releases without shipping a separate Android artifact.

## Related issues
- #130: Android/Termux aarch64 artifact and bionic glibc-gate failure

## Behavior contract
- Android aarch64 Termux uses the published `linux-arm64` payload through the Termux glibc runtime; no `aarch64-linux-android` artifact is built or published.
- The installer detects Android/Termux before the glibc `ldd --version` gate, routes aarch64 to `linux-arm64`, and rejects other Android architectures with an explicit message.
- Install and update channels reuse the `linux-arm64` release metadata and checksum verification; the Android-specific step is validating and using the Termux glibc runtime.
- Before staging, the installer requires the `glibc-repo` packages (`glibc`, `glibc-runner`, `gcc-libs-glibc`, `python-glibc`, `python-pip-glibc`), checks `patchelf`, the aarch64 loader, and the glibc Python, and accepts `PRIME_AGENT_TERMUX_GLIBC_DIR` for a non-default runtime prefix.
- The installer wraps its glibc Python in a temporary script that clears `LD_PRELOAD` before installer scripting and pip, because Termux exports a bionic preload that breaks glibc processes.
- The staged binary is relinked with `patchelf --set-interpreter` and `--set-rpath` against that runtime; `LD_PRELOAD` is cleared for the patch and version probes.
- The runtime Python installs `prime-agent-runtime`, the default Python packages, and bundled Python skills with pip (no uv); the launcher reads `.android-termux`, clears `LD_PRELOAD`, and exports `PRIME_AGENT_KERNEL_PYTHON` for child kernel processes.
- The fork README documents the Termux prerequisite commands, the glibc runtime constraint, and the launch command.

## Replaced upstream behavior
- No Android artifact in the release matrix; `linux-arm64` cannot execute on bionic without a glibc runtime.
- The installer previously died at the glibc check because `ldd` is absent on Android.

## Implementation boundaries
- Code areas: `install-rust.sh`, `README.md`, `crates/pa-cli/tests/installer_platform_map.rs`, `.changes/support-android-termux.md`
- Settings or user-facing controls: Termux glibc runtime prerequisite and `PRIME_AGENT_TERMUX_GLIBC_DIR` override; Android aarch64 routing
- What must not be reintroduced: assuming `linux-arm64` glibc binaries run on Android without the glibc runtime; silently skipping the platform check; mixing bionic and glibc runtime assumptions; requiring uv on Android; invoking the glibc Python without clearing the bionic `LD_PRELOAD`

## Verification
- Automated tests: `cargo +1.98.1 test -p pa-cli --test installer_platform_map` passes (23 tests), including Android/Termux routing to `linux-arm64`, the Termux glibc prerequisite gate before the glibc floor, and the wrapper regression test that fails when the glibc Python inherits `LD_PRELOAD`; the fork branch annotation check passes for 6 markers over 11 changed Rust hunks.
- Manual checks: on `vivo-v2527a` (Android 16, aarch64, Termux 0.118.3), the old v0.12.3 install was removed and this branch's installer installed stable 0.10.10 from scratch; verified the patched interpreter/RPATH, `.android-termux` marker, version/bootstrap with the bionic `LD_PRELOAD` set, `prime-agent -p` returning `READY`, a `python_repl` tool call returning `42`, and daemon status/list/shutdown. The device needed `PIP_INDEX_URL=https://pypi.tuna.tsinghua.edu.cn/simple` because direct PyPI is slow there; parsing/install logic also passed the WSL fake Android archive simulation.
- Docker checks: not applicable; Termux device is the required cross-platform verifier.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `fork-release`
- Merge order: after the seven core branches; the installer reuses the release channel contract when `fork-release` is selected.

## Rebase notes
- Upstream touchpoints: `install-rust.sh` platform gate and launcher template, `crates/pa-cli/tests/installer_platform_map.rs`, `README.md`.
- Known conflict areas: `install-rust.sh` platform detection, Android glibc Python wrapper, kernel setup, and post-extract patching; keep the Android branch ahead of the glibc floor and preserve the uv-free Termux path.
- Last reviewed upstream commit: `1e2bfc6b2`.
