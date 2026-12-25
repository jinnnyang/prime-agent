# docker-support

## Status
Implemented on `docker-support` (branched from `upstream/main` `1e2bfc6b2`); commit `64ea2c803 feat(docker): run prime-agent in sandboxed containers`. No core crate or product-code changes.

## Purpose
Run `prime-agent` inside a long-running Docker sandbox container whose daemon, worker, kernel, sessions, and background subagents stay in that container, while host shells keep a short native `prime-agent` command across Windows PowerShell/cmd, WSL, macOS, and Linux. The container is the filesystem and permission boundary; the host startup scripts hide only Docker invocation details, not the expected Linux-container difference.

## Related issues
- No dedicated tracked issue or historical commits; the branch replaces the previously untracked local `Dockerfile` and `.dockerignore`, which were only a temporary dev/test environment.

## Behavior contract
- `docker build -t prime-agent-docker:latest .` builds a payload in a `rust:1.98.1-bookworm` builder and a runtime image on `node:22-bookworm-slim` (Node and npm come from the base image). The payload under `/opt/prime-agent/` is the release binary plus `prime-agent-runtime`, `skills`, `LICENSE`, `README.md`, generated `models.bundled.json` and `mcp-services.bundled.json`, and a generated `package.json` version manifest. Runtime dependencies are bash, ca-certificates, curl, git, python3, python3-venv, xdg-utils, and `uv`; default user is `prime`, workdir is `/workspace`, entrypoint is `/opt/prime-agent/prime-agent`.
- `ARG CATALOG_MODE=network` generates the live catalog at build time; `CATALOG_MODE=fixture` builds offline with the fixture catalog.
- POSIX launcher `scripts/docker/prime-agent-docker` and PowerShell launcher `scripts/docker/prime-agent-docker.ps1` create one long-running container per workspace (`sleep infinity`), reuse or start it, and `docker exec` the CLI while preserving TTY setup and exit codes. A stopped container is started; an image or state-mount label mismatch fails with a `docker rm -f` recreate instruction.
- The container runs non-root (`--user` uses host `uid:gid` on POSIX and image user `prime` on Windows; `PRIME_AGENT_DOCKER_USER` overrides), with `--init`, `--cap-drop=ALL`, `--security-opt=no-new-privileges`, and a bounded `/tmp` tmpfs (`mode=1777`). The workspace is bind-mounted at the same absolute path on POSIX and at `/workspace` on Windows; `PRIME_AGENT_DOCKER_WORKSPACE_RO=1` makes it read-only. No Docker socket, host home, or other host path is mounted by default.
- Persistence is selected by startup configuration, never created implicitly by the launcher beyond the workspace mount. `PRIME_AGENT_DOCKER_STATE_DIR` bind-mounts a host directory at `/home/prime/.prime/agent` (settings, credentials, sessions, harness state, kernel venv); `PRIME_AGENT_DOCKER_MOUNTS` adds newline-separated Docker `--volume` specs; `PRIME_AGENT_DOCKER_NETWORK` selects a Docker network. State inside the container is lost when that container is removed.
- Environment passthrough forwards proxy/TLS variables and safe Prime Agent configuration (model/provider/base URLs, download/allow-http, telemetry, traces, websearch provider); paths and internal daemon/kernel variables are not forwarded.
- Shell integration files `scripts/docker/shell/prime-agent.bash`, `.zsh`, `.fish`, `.ps1`, and `.cmd` define a `prime-agent` command. Clipboard and image paste, browser launch/OAuth loopback, host commands, Windows semantics inside the Linux container, and a durable in-container `prime-agent update` are intentionally degraded or unsupported and documented in `scripts/docker/README.md`.
- Container labels: `prime-agent.docker.managed=true`, `prime-agent.docker.image`, `prime-agent.docker.workspace`, `prime-agent.docker.state-dir`. Default image is `prime-agent-docker:latest`; default name derives from workspace path, e.g. `prime-agent-sbx-<slug>-<hash>`.
- `scripts/docker/test_docker_launcher.py` drives an offline fake Docker CLI and tests container creation vs reuse/start, sandbox flags, labels, workspace/state/extra mounts, workspace RO, network/env passthrough, image/state mismatch failure, missing workspace/image failure, exit-code forwarding, POSIX syntax, and shell files. It runs via `make docker-gates` and the CI packaging job step.

## Replaced upstream behavior
- Upstream has no tracked container definition, launcher, shell integration, or Docker contract tests. The old local untracked dev/test Dockerfiles only provided an interactive build environment and did not define runtime sandbox behavior. No product crates, wire protocol, daemon protocol, or model behavior change.

## Implementation boundaries
- Code areas: root `Dockerfile`, `.dockerignore`; `scripts/docker/README.md`, `scripts/docker/prime-agent-docker`, `scripts/docker/prime-agent-docker.ps1`, `scripts/docker/shell/prime-agent.*`, `scripts/docker/test_docker_launcher.py`; `Makefile` target `docker-gates`; `.github/workflows/ci.yml` packaging-job test step.
- Settings or user-facing controls: `PRIME_AGENT_DOCKER_IMAGE`, `PRIME_AGENT_DOCKER_NAME`, `PRIME_AGENT_DOCKER_WORKSPACE`, `PRIME_AGENT_DOCKER_WORKSPACE_RO`, `PRIME_AGENT_DOCKER_STATE_DIR`, `PRIME_AGENT_DOCKER_MOUNTS`, `PRIME_AGENT_DOCKER_NETWORK`, `PRIME_AGENT_DOCKER_USER`, `PRIME_AGENT_DOCKER_TMP_SIZE`; build arg `CATALOG_MODE`; labels above; safe pass-through environment list. No new core settings keys or APIs.
- What must not be reintroduced: core Rust/Python/Docker product changes for sandboxing; one-shot containers that discard daemon sessions; implicit host state persistence; default Docker-socket or host-home mounts; requiring a live Docker daemon for CI tests; hiding host path differences (Windows `/workspace` is documented); emulating host PowerShell/cmd inside the Linux container.
- Non-goals: host clipboard forwarding, browser/OAuth loopback relay, host GUI/host command execution, rootless Docker implementation, and Windows-specific runtime semantics inside the container.

## Verification
- Automated tests: `make docker-gates` runs all eight offline launcher contract tests; the test also runs `bash -n` on the launcher and snippets and `zsh -n` where available; `docker build --check .` passes with no warnings; CI runs the Python test in the packaging job.
- Manual checks: build fixture and network images from a clean checkout; run the launcher `--version`/`--help`; source shell snippets and invoke `prime-agent`; verify workspace visibility and `/workspace` on Windows PowerShell; verify state-dir/extra-mount persistence across container removal; verify a changed image/state fails with recreate instructions; confirm expected clipboard/OAuth degradation.
- Docker checks: build the runtime image with `CATALOG_MODE=fixture`, run the launcher against the real Docker daemon, inspect labels/mounts/security options, and confirm a workspace edit and optional state mount survive container removal while unmounted host paths are absent. Record the result on validation.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `publish-fork-releases` for the pinned Rust 1.98.1 toolchain and release payload/catalog conventions; no hard dependency on any feature branch.
- Merge order: after `publish-fork-releases`; early in the rebuilt fork line for repeatable validation. `native-windows-runtime` has no code dependency but may refine the Windows runtime experience later.

## Rebase notes
- Upstream touchpoints: root `Cargo.toml` workspace version for `package.json`; `scripts/release/bundle_catalog.py` CLI/flags and catalog asset names; `prime-agent-runtime/` and `skills/` payload layout; `LICENSE`/`README.md`; pinned Rust toolchain/image; `Makefile` and `.github/workflows/ci.yml` packaging test wiring.
- Known conflict areas: minimal because most files are new root/script files; `Makefile` `.PHONY` and the CI packaging job are the likely small conflicts. Keep `CATALOG_MODE=network` aligned with release catalog generation and keep fixture mode for offline validation. Update the image toolchain when `publish-fork-releases` updates the pinned Rust version.
- Last reviewed upstream commit: `1e2bfc6b2`.
