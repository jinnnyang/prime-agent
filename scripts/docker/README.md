# Docker sandbox

Run Prime Agent inside a long-running Docker container while the host shell keeps the same `prime-agent` command experience. The container is the sandbox: it runs as a non-root user, drops Linux capabilities, and sees only the mounted workspace plus explicit mounts configured when the container is created. The daemon, worker, Python kernel, sessions, and background subagents live inside that container.

This branch does not modify the Rust core for Docker. Clipboard, image paste, host browser launch, and other cross-boundary conveniences may degrade inside the container. The host shell integrations are thin wrappers around Docker.

## Build the image

Build from the repository root:

```bash
docker build -t prime-agent-docker:latest .
```

The default build generates the live bundled catalog over the network. For an offline or repeatable build, use the fixture catalog:

```bash
docker build --build-arg CATALOG_MODE=fixture -t prime-agent-docker:latest .
```

The image contains the release binary at `/opt/prime-agent/prime-agent`, the `prime-agent-runtime` sidecar, `skills`, the bundled catalog assets, Python 3.11, uv, git, Node.js, and npm. It runs as user `prime` by default; the POSIX wrapper maps the host UID/GID unless `PRIME_AGENT_DOCKER_USER` overrides it.

## Shell integration

The wrapper files live in `scripts/docker/`. Each profile snippet defines a `prime-agent` command that forwards its arguments to the Docker launcher.

### Bash (Linux, WSL, macOS)

Add this to `~/.bashrc` (adjust the repository path):

```bash
source /path/to/prime-agent/scripts/docker/shell/prime-agent.bash
```

### Zsh (macOS, Linux, WSL)

Add this to `~/.zshrc`:

```zsh
source /path/to/prime-agent/scripts/docker/shell/prime-agent.zsh
```

### Fish (macOS, Linux, WSL)

Add this to `~/.config/fish/config.fish`:

```fish
source /path/to/prime-agent/scripts/docker/shell/prime-agent.fish
```

### PowerShell (Windows)

Add this to `$PROFILE` (for example, open it with `notepad $PROFILE`):

```powershell
. C:\path\to\prime-agent\scripts\docker\shell\prime-agent.ps1
```

Then start a new PowerShell session or run `. $PROFILE`, and use `prime-agent` as usual.

### cmd.exe (Windows)

Add `C:\path\to\prime-agent\scripts\docker\shell` to `PATH`; `prime-agent.cmd` forwards to the PowerShell launcher. Keep the checkout path stable, or copy the launcher files together if you move them.

## How the launcher works

- The first `prime-agent` call for a workspace checks for an existing container, creates one if needed, and leaves it running with `sleep infinity`.
- Later calls start the existing container if it is stopped, then use `docker exec` to run `/opt/prime-agent/prime-agent` inside it. The daemon and background sessions survive terminal exits for the lifetime of the container.
- Each workspace gets its own container by default. The name is derived from the workspace path, for example `prime-agent-sbx-myproject-1234567890`. Set `PRIME_AGENT_DOCKER_NAME` to choose a name.
- The container keeps the sandbox boundary: no host root, home directory, SSH keys, Docker socket, or extra paths are mounted unless you configure them.
- The launcher refuses to reuse a container that was not created by this launcher, or whose workspace or image-id label does not match the current workspace and image. Recreate such containers as described below.

### Filesystem paths by host

- **Linux, WSL, macOS**: the current workspace is bind-mounted at the same absolute path inside the container. Tool paths look like the host paths.
- **Windows PowerShell**: the current workspace is bind-mounted at `/workspace` inside the Linux container. The agent sees `/workspace/...`, not `C:\...`; this is an expected difference of the Linux sandbox. Use paths relative to the workspace when possible.
- **WSL**: run the Bash/Zsh/fish integration inside WSL, not in Windows PowerShell, when you want POSIX path parity. Make sure WSL integration is enabled for Docker Desktop or Docker Engine is available in the WSL distro. Projects on `/mnt/c/...` work but are slower; projects in the WSL filesystem are faster.

## Persistence and startup configuration

**The launcher does not create host persistence for you.** A container's filesystem persists while that container exists, but state inside it disappears when you remove or replace the container. All host persistence is controlled by the environment variables present when the container is created.

| Environment variable | Default | Purpose |
| --- | --- | --- |
| `PRIME_AGENT_DOCKER_IMAGE` | `prime-agent-docker:latest` | Runtime image to run. |
| `PRIME_AGENT_DOCKER_NAME` | derived from workspace path | Explicit container name. |
| `PRIME_AGENT_DOCKER_WORKSPACE` | current directory | Host directory mounted as the workspace. |
| `PRIME_AGENT_DOCKER_WORKSPACE_RO` | unset | Set to `1` to mount the workspace read-only. |
| `PRIME_AGENT_DOCKER_STATE_DIR` | unset | Host directory bind-mounted at `/home/prime/.prime/agent` for settings, credentials, sessions, harness state, and kernel venv. Created if missing. |
| `PRIME_AGENT_DOCKER_MOUNTS` | empty | Newline-separated Docker `--volume` specs applied at container creation. Blank lines and `#` comments are ignored. |
| `PRIME_AGENT_DOCKER_NETWORK` | Docker default bridge | Optional Docker network name, for example `host` on Linux. |
| `PRIME_AGENT_DOCKER_USER` | POSIX: current `uid:gid`; Windows: image user `prime` | Override the container user. |
| `PRIME_AGENT_DOCKER_TMP_SIZE` | `1g` | Size of the writable `/tmp` tmpfs. |

The following environment variables are forwarded on every command invocation, not when the container is created: proxy variables (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY` and lowercase forms), certificate variables, common non-path Prime Agent settings such as `PRIME_AGENT_MODEL`, `PRIME_AGENT_MODEL_PROVIDER`, `PRIME_AGENT_INFERENCE_API_BASE_URL`, `PRIME_AGENT_INFERENCE_FRONTEND_URL`, `PRIME_AGENT_DOWNLOAD_BASE_URL`, `PRIME_AGENT_ALLOW_HTTP`, telemetry settings, traces settings, `PRIME_AGENT_WEBSEARCH_PROVIDER`, and provider API keys such as `PRIME_API_KEY`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, and `GEMINI_API_KEY`. They are injected with `docker exec`, so they are not stored in the container's configuration and can change between calls. Empty values are not forwarded. Paths and internal daemon/kernel variables are not forwarded.

### Persist configuration and data

Configuration and session data live under `/home/prime/.prime/agent` inside the container. To survive container removal, mount a host directory or Docker volume there with `PRIME_AGENT_DOCKER_STATE_DIR` or `PRIME_AGENT_DOCKER_MOUNTS`.

Bash, WSL, macOS:

```bash
mkdir -p "$HOME/.prime/agent-docker"
export PRIME_AGENT_DOCKER_STATE_DIR="$HOME/.prime/agent-docker"
```

PowerShell:

```powershell
New-Item -ItemType Directory -Force "$HOME\.prime\agent-docker" | Out-Null
$env:PRIME_AGENT_DOCKER_STATE_DIR = "$HOME\.prime\agent-docker"
```

To share the host's native agent state instead, set `PRIME_AGENT_DOCKER_STATE_DIR` to the native agent directory (for example `"$HOME/.prime/agent"` on Linux/WSL/macOS or `"$HOME\.prime\agent"` on PowerShell). The container will then be able to read and write that entire directory, including credentials and sessions; use a dedicated directory if you want tighter separation.

Do not use the same state directory concurrently from two containers or from both a container and a native host daemon. Daemon sockets, session files, and kernel state are not designed for concurrent writers; stop the other daemon and use one container per state directory.

### Persist the workspace

By default the host directory where you run `prime-agent` is mounted read-write at the corresponding path (Linux/WSL/macOS) or at `/workspace` (Windows). That mount is what makes edits survive container removal. Use `PRIME_AGENT_DOCKER_WORKSPACE` to choose a different allowed host directory, and `PRIME_AGENT_DOCKER_WORKSPACE_RO=1` to expose it read-only.

### Persist extra config or data mounts

Use `PRIME_AGENT_DOCKER_MOUNTS` for additional read-only or read-write mounts. Each non-empty line is one Docker `--volume` argument; comments beginning with `#` are skipped.

Bash, WSL, macOS:

```bash
export PRIME_AGENT_DOCKER_MOUNTS=$'/host/config:/config:ro\nprime-agent-state:/home/prime/.prime/agent'
```

PowerShell:

```powershell
$env:PRIME_AGENT_DOCKER_MOUNTS = "/host/config:/config:ro`nprime-agent-state:/home/prime/.prime/agent"
```

On Windows, host paths in mounts include a drive letter, for example `C:\Users\me\config:/config:ro`.

### Recreate a container after changing startup configuration

Mounts, labels, image name, and created container settings are fixed when the container is created. After changing `PRIME_AGENT_DOCKER_STATE_DIR`, `PRIME_AGENT_DOCKER_MOUNTS`, `PRIME_AGENT_DOCKER_IMAGE`, workspace settings, or other creation-time options, remove the old container and let the launcher create a new one. Unpersisted state in the old container is lost.

List the managed containers:

```bash
docker ps -a --filter label=prime-agent.docker.managed=true
```

Remove the one for your workspace:

```bash
docker rm -f prime-agent-sbx-myproject-1234567890
```

`prime-agent shutdown` stops the daemon inside the long-running container, not the container itself. The container stays available for the next command, or you can stop or remove it explicitly with `docker stop` or `docker rm -f`. Run `prime-agent shutdown` before `docker stop` so sessions are saved cleanly; `docker stop` alone sends SIGTERM to the container's init process and the daemon may be killed without saving.

## Sandbox limitations and expected degradation

- **Clipboard and image paste**: the TUI runs inside the container; host clipboard integration and native image paste are not forwarded. Text copy through the terminal works when the terminal supports it; image paste may fail. This is accepted sandbox degradation; host-side clipboard forwarding is not part of this branch.
- **OAuth login**: a loopback OAuth callback inside the container is not reachable from the host browser by default. Use an API-key login where available, or configure `PRIME_AGENT_DOCKER_NETWORK=host` on Linux/WSL with Docker Engine, or arrange explicit port publishing in your Docker launch configuration. Browser launch from `xdg-open` inside the container is not forwarded to the host.
- **Updates**: `prime-agent update` inside the container cannot persist a new image for future containers. Rebuild or pull the image, then remove and recreate the container. The image is the durable update unit.
- **Network**: model calls need outbound network access. Docker's default bridge allows egress; restricting egress requires your Docker network/proxy policy. Set `PRIME_AGENT_DOCKER_NETWORK` to use a configured network.
- **Security**: this is a user-space sandbox, not a hostile-code security guarantee. Keep only intended mounts, never mount `/var/run/docker.sock` or sensitive host directories unless you accept the risk, and prefer rootless Docker or a dedicated VM/network for stronger isolation. The container runs non-root with `--cap-drop=ALL` and `--security-opt=no-new-privileges`; `/tmp` is a bounded tmpfs.
- **Host commands**: commands run in the Linux container, not the host OS. Windows-specific programs, registry access, host GUI apps, and host services are not available inside it.

## Verification

Run the launcher contract tests without needing a Docker daemon:

```bash
make docker-gates
```

For a real image check, build the image and run a quick command through the launcher:

```bash
docker build --build-arg CATALOG_MODE=fixture -t prime-agent-docker:latest .
scripts/docker/prime-agent-docker --version
scripts/docker/prime-agent-docker --help
```

Then verify a workspace edit and, if configured, that `PRIME_AGENT_DOCKER_STATE_DIR` persists a settings/session file across container removal; confirm that an unmounted host path is absent in the container.
