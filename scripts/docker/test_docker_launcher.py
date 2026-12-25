#!/usr/bin/env python3
"""Offline contract tests for the Docker sandbox launcher scripts."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
LAUNCHER = REPO_ROOT / "scripts" / "docker" / "prime-agent-docker"
LAUNCHER_PS1 = REPO_ROOT / "scripts" / "docker" / "prime-agent-docker.ps1"

FAKE_IMAGE_ID = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

FAKE_DOCKER = """#!{python}
import json
import os
import sys
from pathlib import Path

args = sys.argv[1:]
state = Path(os.environ["FAKE_DOCKER_STATE"])
with (state / "calls.jsonl").open("a", encoding="utf-8") as handle:
    handle.write(json.dumps(args) + chr(10))

def read(name, default=""):
    path = state / name
    return path.read_text(encoding="utf-8").strip() if path.exists() else default

def exists():
    return (state / "container_exists").exists()

if not args:
    sys.exit(1)
cmd = args[0]
if cmd == "info":
    sys.exit(int(os.environ.get("FAKE_DOCKER_INFO_EXIT", "0")))
FAKE_IMAGE_ID = {image_id!r}

if cmd == "image":
    if args[1:2] == ["inspect"] and any(".Id" in arg for arg in args[2:]):
        print(read("current_image_id", FAKE_IMAGE_ID))
    sys.exit(0 if os.environ.get("FAKE_DOCKER_IMAGE_EXISTS", "1") == "1" else 1)
if cmd == "inspect":
    if not exists():
        sys.exit(1)
    joined = " ".join(args)
    if ".State.Status" in joined:
        print(read("status", "running"))
    elif "prime-agent.docker.image-id" in joined:
        print(read("image_id", FAKE_IMAGE_ID))
    elif "prime-agent.docker.image" in joined:
        print(read("image", ""))
    elif "prime-agent.docker.state-dir" in joined:
        print(read("state", ""))
    elif "prime-agent.docker.workspace" in joined:
        print(read("workspace", ""))
    elif "prime-agent.docker.managed" in joined:
        print(read("managed", "true"))
    sys.exit(0)
if cmd == "run":
    (state / "container_exists").write_text("1", encoding="utf-8")
    sys.exit(0)
if cmd == "start":
    sys.exit(0)
if cmd == "exec":
    code = int(os.environ.get("FAKE_DOCKER_EXEC_EXIT", "0"))
    if code:
        print("fake docker exec failure", file=sys.stderr)
    sys.exit(code)
sys.exit(0)
"""


class Harness:
    def __init__(self) -> None:
        self._dir = tempfile.TemporaryDirectory()
        self.root = Path(self._dir.name)
        self.workspace = self.root / "project"
        self.workspace.mkdir()
        self.fake_state = self.root / "docker-state"
        self.fake_state.mkdir()
        self.bin_dir = self.root / "bin"
        self.bin_dir.mkdir()
        docker = self.bin_dir / "docker"
        docker.write_text(FAKE_DOCKER.format(python=sys.executable, image_id=FAKE_IMAGE_ID), encoding="utf-8")
        docker.chmod(0o755)
        self.env = os.environ.copy()
        for key in list(self.env):
            if key.startswith("PRIME_AGENT_DOCKER_"):
                self.env.pop(key)
        self.env["PATH"] = f"{self.bin_dir}{os.pathsep}{self.env.get('PATH', '')}"
        self.env["FAKE_DOCKER_STATE"] = str(self.fake_state)

    def close(self) -> None:
        self._dir.cleanup()

    def set_container(
        self,
        status: str = "running",
        image: str = "prime-agent-docker:latest",
        state: str = "",
        workspace: Path | str | None = None,
        managed: str = "true",
        image_id: str | None = None,
    ) -> None:
        (self.fake_state / "container_exists").write_text("1", encoding="utf-8")
        (self.fake_state / "status").write_text(status, encoding="utf-8")
        (self.fake_state / "image").write_text(image, encoding="utf-8")
        (self.fake_state / "state").write_text(state, encoding="utf-8")
        (self.fake_state / "workspace").write_text(str(workspace if workspace is not None else self.workspace.resolve()), encoding="utf-8")
        (self.fake_state / "managed").write_text(managed, encoding="utf-8")
        (self.fake_state / "image_id").write_text(image_id or "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", encoding="utf-8")

    def run(self, args: list[str], extra_env: dict[str, str] | None = None, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
        env = self.env.copy()
        env["PRIME_AGENT_DOCKER_WORKSPACE"] = str(self.workspace)
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            [str(LAUNCHER), *args],
            cwd=str(cwd or self.workspace),
            env=env,
            capture_output=True,
            text=True,
        )

    def calls(self) -> list[list[str]]:
        path = self.fake_state / "calls.jsonl"
        if not path.exists():
            return []
        return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


class PowerShellHarness(Harness):
    """Runs the PowerShell launcher against a fake docker .cmd shim."""

    def __init__(self) -> None:
        self._dir = tempfile.TemporaryDirectory()
        self.root = Path(self._dir.name)
        self.workspace = self.root / "project"
        self.workspace.mkdir()
        self.fake_state = self.root / "docker-state"
        self.fake_state.mkdir()
        self.bin_dir = self.root / "bin"
        self.bin_dir.mkdir()
        fake_script = self.bin_dir / "fake_docker.py"
        fake_script.write_text(FAKE_DOCKER.format(python=sys.executable, image_id=FAKE_IMAGE_ID), encoding="utf-8")
        shim = self.bin_dir / "docker.cmd"
        shim.write_text(
            f'@echo off\n"{sys.executable}" "{fake_script}" %*\n',
            encoding="utf-8",
        )
        self.env = os.environ.copy()
        for key in list(self.env):
            if key.startswith("PRIME_AGENT_DOCKER_"):
                self.env.pop(key)
        self.env["PATH"] = f"{self.bin_dir}{os.pathsep}{self.env.get('PATH', '')}"
        self.env["FAKE_DOCKER_STATE"] = str(self.fake_state)

    def run(self, args: list[str], extra_env: dict[str, str] | None = None, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
        env = self.env.copy()
        env["PRIME_AGENT_DOCKER_WORKSPACE"] = str(self.workspace)
        if extra_env:
            env.update(extra_env)
        command = [
            "powershell",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            str(LAUNCHER_PS1),
            *args,
        ]
        return subprocess.run(
            command,
            cwd=str(cwd or self.workspace),
            env=env,
            capture_output=True,
            text=True,
        )


def values_for(args: list[str], flag: str) -> list[str]:
    return [args[i + 1] for i, value in enumerate(args) if value == flag and i + 1 < len(args)]


def last_exec(calls: list[list[str]]) -> list[str]:
    execs = [call for call in calls if call and call[0] == "exec"]
    assert execs, f"no docker exec call in {calls}"
    return execs[-1]


def test_first_call_creates_container_and_runs_cli() -> None:
    h = Harness()
    try:
        result = h.run(["--help", "hello world"])
        assert result.returncode == 0, result
        calls = h.calls()
        run_calls = [call for call in calls if call and call[0] == "run"]
        assert len(run_calls) == 1, calls
        run = run_calls[0]
        assert "run" in run and "-d" in run
        assert values_for(run, "--entrypoint") == ["/bin/sleep"]
        assert run[-2:] == ["prime-agent-docker:latest", "infinity"]
        assert "--init" in run
        assert "--cap-drop=ALL" in run
        assert "--security-opt=no-new-privileges" in run
        labels = values_for(run, "--label")
        assert "prime-agent.docker.managed=true" in labels
        assert "prime-agent.docker.image=prime-agent-docker:latest" in labels
        assert f"prime-agent.docker.image-id={FAKE_IMAGE_ID}" in labels
        assert f"prime-agent.docker.workspace={h.workspace.resolve()}" in labels
        mounts = values_for(run, "--volume")
        workspace = str(h.workspace.resolve())
        assert f"{workspace}:{workspace}" in mounts
        assert values_for(run, "--workdir") == [workspace]
        assert values_for(run, "--user") and ":" in values_for(run, "--user")[0]
        exec_call = last_exec(calls)
        assert "-i" in exec_call
        assert "-t" not in exec_call
        assert values_for(exec_call, "-w") == [workspace]
        binary_index = exec_call.index("/opt/prime-agent/prime-agent")
        assert exec_call[binary_index + 1 :] == ["--help", "hello world"]
        assert exec_call[binary_index - 1].startswith("prime-agent-sbx-project-")
        print("ok: first call creates long-running container and execs CLI")
    finally:
        h.close()


def test_reuses_running_container() -> None:
    h = Harness()
    try:
        h.set_container("running")
        result = h.run(["--version"])
        assert result.returncode == 0, result
        calls = h.calls()
        assert not [call for call in calls if call and call[0] == "run"], calls
        assert not [call for call in calls if call and call[0] == "start"], calls
        assert last_exec(calls)[-1] == "--version"
        print("ok: running container is reused")
    finally:
        h.close()


def test_exec_forwards_env_from_current_call() -> None:
    h = Harness()
    try:
        h.set_container("running")
        result = h.run(
            ["--version"],
            extra_env={
                "PRIME_AGENT_MODEL": "test-model",
                "HTTP_PROXY": "http://proxy:7897",
                "OPENAI_API_KEY": "sk-test",
            },
        )
        assert result.returncode == 0, result
        calls = h.calls()
        run_calls = [call for call in calls if call and call[0] == "run"]
        assert not run_calls, calls
        exec_call = last_exec(calls)
        env_values = values_for(exec_call, "--env")
        assert "PRIME_AGENT_MODEL=test-model" in env_values
        assert "HTTP_PROXY=http://proxy:7897" in env_values
        assert "OPENAI_API_KEY=sk-test" in env_values
        print("ok: exec forwards env from the current call")
    finally:
        h.close()


def test_empty_env_values_and_mount_whitespace_are_normalized() -> None:
    h = Harness()
    try:
        result = h.run(
            ["--version"],
            extra_env={
                "PRIME_AGENT_MODEL": "",
                "PRIME_AGENT_DOCKER_MOUNTS": "  \r\n# comment\n  /data:/data:ro  \r\ncachevol:/cache\n",
            },
        )
        assert result.returncode == 0, result
        calls = h.calls()
        run = [call for call in calls if call and call[0] == "run"][0]
        mounts = values_for(run, "--volume")
        assert "/data:/data:ro" in mounts
        assert "cachevol:/cache" in mounts
        exec_call = last_exec(calls)
        env_values = values_for(exec_call, "--env")
        assert not [value for value in env_values if value.startswith("PRIME_AGENT_MODEL=")]
        print("ok: empty env values are skipped and mount whitespace is normalized")
    finally:
        h.close()


def test_workspace_and_managed_label_mismatch_requires_recreate() -> None:
    h = Harness()
    try:
        h.set_container(workspace="/different/workspace")
        result = h.run(["status"])
        assert result.returncode != 0
        assert "was created for workspace /different/workspace" in result.stderr
        assert "docker rm -f" in result.stderr
        assert not [call for call in h.calls() if call and call[0] == "exec"]
    finally:
        h.close()

    h2 = Harness()
    try:
        h2.set_container(managed="false")
        result = h2.run(["status"])
        assert result.returncode != 0
        assert "not managed by prime-agent-docker" in result.stderr
        assert not [call for call in h2.calls() if call and call[0] == "exec"]
        print("ok: workspace and managed label mismatches fail loudly")
    finally:
        h2.close()


def test_starts_stopped_container() -> None:
    h = Harness()
    try:
        h.set_container("exited")
        result = h.run(["status"])
        assert result.returncode == 0, result
        calls = h.calls()
        assert not [call for call in calls if call and call[0] == "run"], calls
        starts = [call for call in calls if call and call[0] == "start"]
        assert len(starts) == 1, calls
        assert last_exec(calls)[-1] == "status"
        print("ok: stopped container is started")
    finally:
        h.close()


def test_mount_network_and_env_configuration() -> None:
    h = Harness()
    try:
        state = h.root / "state-dir"
        result = h.run(
            ["prompt"],
            extra_env={
                "PRIME_AGENT_DOCKER_NAME": "prime-agent-test-container",
                "PRIME_AGENT_DOCKER_STATE_DIR": str(state),
                "PRIME_AGENT_DOCKER_WORKSPACE_RO": "1",
                "PRIME_AGENT_DOCKER_MOUNTS": "\n# comment\n/data:/data:ro\ncachevol:/cache\n",
                "PRIME_AGENT_DOCKER_NETWORK": "prime-agent-test-net",
                "PRIME_AGENT_MODEL": "test-model",
            },
        )
        assert result.returncode == 0, result
        calls = h.calls()
        run = [call for call in calls if call and call[0] == "run"][0]
        assert values_for(run, "--name") == ["prime-agent-test-container"]
        workspace = str(h.workspace.resolve())
        mounts = values_for(run, "--volume")
        assert f"{workspace}:{workspace}:ro" in mounts
        assert f"{state.resolve()}:/home/prime/.prime/agent" in mounts
        assert "/data:/data:ro" in mounts
        assert "cachevol:/cache" in mounts
        assert values_for(run, "--network") == ["prime-agent-test-net"]
        assert not [value for value in values_for(run, "--env") if "PRIME_AGENT_MODEL" in value]
        exec_call = last_exec(calls)
        assert "PRIME_AGENT_MODEL=test-model" in values_for(exec_call, "--env")
        print("ok: explicit state, extra mounts, network, read-only workspace, and env pass through")
    finally:
        h.close()


def test_changed_image_or_state_requires_recreate() -> None:
    h = Harness()
    try:
        h.set_container("running", image="old-image:latest")
        result = h.run(["status"])
        assert result.returncode != 0
        assert "was created with image old-image:latest" in result.stderr
        assert "docker rm -f" in result.stderr
        assert not [call for call in h.calls() if call and call[0] == "exec"]

        h2 = Harness()
        try:
            h2.set_container("running", state="/different/state")
            result = h2.run(["status"], extra_env={"PRIME_AGENT_DOCKER_STATE_DIR": str(h2.root / "state")})
            assert result.returncode != 0
            assert "different state mount" in result.stderr
            assert not [call for call in h2.calls() if call and call[0] == "exec"]
        finally:
            h2.close()
        print("ok: image and state changes fail loudly with recreate instructions")
    finally:
        h.close()


def test_changed_image_id_requires_recreate() -> None:
    h = Harness()
    try:
        h.set_container("running", image_id="sha256:different")
        result = h.run(["status"])
        assert result.returncode != 0
        assert "was created with image id sha256:different" in result.stderr
        assert "docker rm -f" in result.stderr
        assert not [call for call in h.calls() if call and call[0] == "exec"]
        print("ok: image id changes fail loudly with recreate instructions")
    finally:
        h.close()


def test_missing_workspace_and_missing_image_fail() -> None:
    h = Harness()
    try:
        result = h.run([], extra_env={"PRIME_AGENT_DOCKER_WORKSPACE": str(h.root / "missing")})
        assert result.returncode != 0
        assert "workspace directory does not exist" in result.stderr

        h2 = Harness()
        try:
            result = h2.run([], extra_env={"FAKE_DOCKER_IMAGE_EXISTS": "0"})
            assert result.returncode != 0
            assert "image not found" in result.stderr
        finally:
            h2.close()
        print("ok: missing workspace and image fail with clear messages")
    finally:
        h.close()


def test_exec_exit_code_is_forwarded() -> None:
    h = Harness()
    try:
        h.set_container("running")
        result = h.run(["fail"], extra_env={"FAKE_DOCKER_EXEC_EXIT": "37"})
        assert result.returncode == 37
        print("ok: docker exec exit code is forwarded")
    finally:
        h.close()


def test_windows_first_call_creates_container_and_runs_cli() -> None:
    h = PowerShellHarness()
    try:
        result = h.run(["--help", "hello world"])
        assert result.returncode == 0, result
        calls = h.calls()
        run_calls = [call for call in calls if call and call[0] == "run"]
        assert len(run_calls) == 1, calls
        run = run_calls[0]
        assert "run" in run and "-d" in run
        assert values_for(run, "--entrypoint") == ["/bin/sleep"]
        assert run[-2:] == ["prime-agent-docker:latest", "infinity"]
        assert "--init" in run
        assert "--cap-drop=ALL" in run
        assert "--security-opt=no-new-privileges" in run
        labels = values_for(run, "--label")
        assert "prime-agent.docker.managed=true" in labels
        assert "prime-agent.docker.image=prime-agent-docker:latest" in labels
        assert f"prime-agent.docker.image-id={FAKE_IMAGE_ID}" in labels
        assert f"prime-agent.docker.workspace={h.workspace.resolve()}" in labels
        mounts = values_for(run, "--volume")
        assert f"{h.workspace.resolve()}:/workspace" in mounts
        assert values_for(run, "--workdir") == ["/workspace"]
        exec_call = last_exec(calls)
        assert "-i" in exec_call
        assert "-t" not in exec_call
        assert values_for(exec_call, "-w") == ["/workspace"]
        binary_index = exec_call.index("/opt/prime-agent/prime-agent")
        assert exec_call[binary_index + 1 :] == ["--help", "hello world"]
        assert exec_call[binary_index - 1].startswith("prime-agent-sbx-project-")
        print("ok: Windows first call creates long-running container and execs CLI")
    finally:
        h.close()


def test_windows_reuses_running_container() -> None:
    h = PowerShellHarness()
    try:
        h.set_container("running")
        result = h.run(["--version"])
        assert result.returncode == 0, result
        calls = h.calls()
        assert not [call for call in calls if call and call[0] == "run"], calls
        assert not [call for call in calls if call and call[0] == "start"], calls
        assert last_exec(calls)[-1] == "--version"
        print("ok: Windows running container is reused")
    finally:
        h.close()


def test_windows_env_pass_through_on_exec() -> None:
    h = PowerShellHarness()
    try:
        h.set_container("running")
        result = h.run(
            ["--version"],
            extra_env={
                "PRIME_AGENT_MODEL": "test-model",
                "HTTP_PROXY": "http://proxy:7897",
                "OPENAI_API_KEY": "sk-test",
            },
        )
        assert result.returncode == 0, result
        calls = h.calls()
        assert not [call for call in calls if call and call[0] == "run"], calls
        exec_call = last_exec(calls)
        env_values = values_for(exec_call, "-e")
        assert "PRIME_AGENT_MODEL=test-model" in env_values
        assert "HTTP_PROXY=http://proxy:7897" in env_values
        assert "OPENAI_API_KEY=sk-test" in env_values
        print("ok: Windows exec forwards env from the current call")
    finally:
        h.close()


def test_windows_image_id_and_workspace_mismatch_requires_recreate() -> None:
    h = PowerShellHarness()
    try:
        h.set_container("running", image_id="sha256:different")
        result = h.run(["status"])
        assert result.returncode != 0
        assert "was created with image id sha256:different" in result.stderr
        assert "docker rm -f" in result.stderr
        assert not [call for call in h.calls() if call and call[0] == "exec"]
    finally:
        h.close()

    h2 = PowerShellHarness()
    try:
        h2.set_container(workspace="C:\\different\\workspace")
        result = h2.run(["status"])
        assert result.returncode != 0
        assert "was created for workspace" in result.stderr
        assert "docker rm -f" in result.stderr
        assert not [call for call in h2.calls() if call and call[0] == "exec"]
        print("ok: Windows image id and workspace mismatches fail loudly")
    finally:
        h2.close()


def test_windows_exec_exit_code_is_forwarded() -> None:
    h = PowerShellHarness()
    try:
        h.set_container("running")
        result = h.run(["fail"], extra_env={"FAKE_DOCKER_EXEC_EXIT": "37"})
        assert result.returncode == 37
        print("ok: Windows docker exec exit code is forwarded")
    finally:
        h.close()


def test_shell_syntax() -> None:
    checks = [
        (["bash", "-n", str(LAUNCHER)], "bash launcher"),
        (["bash", "-n", str(REPO_ROOT / "scripts/docker/shell/prime-agent.bash")], "bash profile snippet"),
    ]
    if subprocess.run(["bash", "-c", "command -v zsh"], capture_output=True).returncode == 0:
        checks.append((["zsh", "-n", str(REPO_ROOT / "scripts/docker/shell/prime-agent.zsh")], "zsh profile snippet"))
    for command, label in checks:
        result = subprocess.run(command, capture_output=True, text=True)
        assert result.returncode == 0, f"{label} syntax failed: {result.stderr}"
    for path in [
        REPO_ROOT / "scripts/docker/prime-agent-docker.ps1",
        REPO_ROOT / "scripts/docker/shell/prime-agent.ps1",
        REPO_ROOT / "scripts/docker/shell/prime-agent.cmd",
        REPO_ROOT / "scripts/docker/shell/prime-agent.fish",
        REPO_ROOT / "scripts/docker/README.md",
    ]:
        assert path.is_file() and path.stat().st_size > 0, path
    print("ok: shell integration files exist and POSIX syntax checks pass")


def main() -> int:
    if sys.platform == "win32":
        tests = [
            test_windows_first_call_creates_container_and_runs_cli,
            test_windows_reuses_running_container,
            test_windows_env_pass_through_on_exec,
            test_windows_image_id_and_workspace_mismatch_requires_recreate,
            test_windows_exec_exit_code_is_forwarded,
        ]
    else:
        tests = [
            test_first_call_creates_container_and_runs_cli,
            test_reuses_running_container,
            test_exec_forwards_env_from_current_call,
            test_empty_env_values_and_mount_whitespace_are_normalized,
            test_workspace_and_managed_label_mismatch_requires_recreate,
            test_starts_stopped_container,
            test_mount_network_and_env_configuration,
            test_changed_image_or_state_requires_recreate,
            test_changed_image_id_requires_recreate,
            test_missing_workspace_and_missing_image_fail,
            test_exec_exit_code_is_forwarded,
            test_shell_syntax,
        ]
    for test in tests:
        test()
    print(f"all {len(tests)} docker launcher contract tests passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
