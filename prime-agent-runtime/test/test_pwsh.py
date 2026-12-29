from __future__ import annotations

import asyncio
import os
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from unittest import mock

import rlm.repl
from rlm import bash, pwsh
from rlm import PwshHandle, PwshResult, PwshSnapshot

bash_module = sys.modules["rlm.bash"]
pwsh_module = sys.modules["rlm.pwsh"]
repl_module = sys.modules["rlm.repl"]


def _fake_spawn(argv_log=None, script="import sys; sys.exit(0)", procs=None):
    """Stand-in for _winjob.spawn_in_job: records argv, runs a Python child."""

    def spawn_in_job(job, argv, cwd, env):
        if argv_log is not None:
            argv_log.append(list(argv))
        proc = subprocess.Popen(
            [sys.executable, "-c", script],
            cwd=cwd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
        )
        proc.resume = mock.Mock(return_value=True)
        proc.close = mock.Mock()
        proc.spawn_job = job
        proc.spawn_argv = argv
        if procs is not None:
            procs.append(proc)
        return proc

    return spawn_in_job


def _pwsh_exe_path() -> str:
    return os.path.join(tempfile.gettempdir(), "fake-pwsh.exe")


@contextmanager
def _windows_host(argv_log=None, script="import sys; sys.exit(0)", procs=None):
    """Patch the Windows-only host seams so pwsh() runs on any CI OS."""
    journal = {}

    def record_journal(pid, active):  # never touch the real journal file
        journal.setdefault(pid, []).append(active)
        return True

    with mock.patch.dict(
        os.environ, {"PRIME_AGENT_PWSH": _pwsh_exe_path()}, clear=False
    ), mock.patch.object(pwsh_module, "_IS_WINDOWS", True), mock.patch.object(
        bash_module, "_IS_POSIX", False
    ), mock.patch.object(
        bash_module, "_record_journal", side_effect=record_journal
    ), mock.patch.object(
        bash_module, "_install_shutdown_hook"
    ), mock.patch.object(
        bash_module._winjob, "create_job", return_value=7
    ), mock.patch.object(
        bash_module._winjob, "terminate", return_value=True
    ), mock.patch.object(
        bash_module._winjob, "close"
    ), mock.patch.object(
        bash_module._winjob, "spawn_in_job", _fake_spawn(argv_log, script, procs)
    ), mock.patch.object(
        pwsh_module, "_swept", True
    ):
        yield journal


class PwshResolutionTest(unittest.TestCase):
    def test_pwsh_exe_override_requires_absolute_path(self):
        with mock.patch.dict(os.environ, {"PRIME_AGENT_PWSH": "pwsh.exe"}):
            with self.assertRaisesRegex(ValueError, "absolute path"):
                pwsh_module._pwsh_exe()

    def test_pwsh_exe_candidates_include_store_alias(self):
        with mock.patch.dict(
            os.environ,
            {"LOCALAPPDATA": r"C:\Users\tester\AppData\Local", "USERPROFILE": r"C:\Users\tester"},
            clear=False,
        ):
            os.environ.pop("PRIME_AGENT_PWSH", None)
            candidates = pwsh_module._pwsh_candidates()
        self.assertIn(
            os.path.join(r"C:\Users\tester\AppData\Local", "Microsoft", "WindowsApps", "pwsh.exe"),
            candidates,
        )
        self.assertIn(r"C:\Program Files\PowerShell\7\pwsh.exe", candidates)

    def test_pwsh_exe_teaching_error_lists_searched_paths(self):
        with mock.patch.dict(os.environ, {"PRIME_AGENT_PWSH": ""}):
            os.environ.pop("PRIME_AGENT_PWSH", None)
            with mock.patch.object(pwsh_module.os.path, "isfile", return_value=False):
                with self.assertRaises(RuntimeError) as caught:
                    pwsh_module._pwsh_exe()
        message = str(caught.exception)
        self.assertIn("PowerShell 7", message)
        self.assertIn("winget install --id Microsoft.PowerShell", message)
        self.assertIn("PRIME_AGENT_PWSH", message)


class PwshWrapperTest(unittest.TestCase):
    def test_wrapper_script_shape(self):
        script = pwsh_module._wrapper_script("Write-Output 'hi'")
        lines = script.split("\r\n")
        self.assertTrue(pwsh_module._PREAMBLE_TRY.endswith("try {"))
        self.assertEqual(lines[0], pwsh_module._PREAMBLE_TRY)
        self.assertEqual(lines[1], "Write-Output 'hi'")
        self.assertIn("$__prime_agent_ok = $?", script)
        self.assertIn("$__prime_agent_last = $LASTEXITCODE", script)
        self.assertIn("} finally {", script)
        self.assertIn(
            "Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue",
            script,
        )
        self.assertLess(script.index("$__prime_agent_ok = $?"), script.index("Remove-Item"))
        self.assertTrue(script.rstrip("\r\n").endswith("exit 0"))
        self.assertTrue(script.endswith("exit 0\r\n"))

    def test_write_script_file_has_bom_and_utf8(self):
        path = pwsh_module._write_script_file("Write-Output '你好'")
        try:
            data = Path(path).read_bytes()
            name = os.path.basename(path)
        finally:
            os.remove(path)
        self.assertTrue(data.startswith(b"\xef\xbb\xbf"))
        self.assertIn("Write-Output '你好'".encode("utf-8"), data)
        self.assertTrue(name.startswith("prime-agent-pwsh-"))
        self.assertIn(str(os.getpid()), name)
        self.assertTrue(name.endswith(".ps1"))

    def test_cleanup_spawn_artifacts_is_idempotent(self):
        fd, path = tempfile.mkstemp(prefix="prime-agent-pwsh-", suffix=".ps1")
        os.close(fd)
        handle = PwshHandle.__new__(PwshHandle)
        handle._script_path = path
        handle._cleanup_spawn_artifacts()
        self.assertFalse(os.path.exists(path))
        self.assertIsNone(handle._script_path)
        handle._cleanup_spawn_artifacts()  # already gone: no raise

    def test_sweep_only_old_matching_scripts(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = os.path.join(tmp, "prime-agent-pwsh-1-old.ps1")
            new = os.path.join(tmp, "prime-agent-pwsh-2-new.ps1")
            other = os.path.join(tmp, "other-old.ps1")
            for path in (old, new, other):
                Path(path).write_text("x", encoding="utf-8")
            two_hours_ago = time.time() - 2 * pwsh_module._SWEEP_MAX_AGE_S
            os.utime(old, (two_hours_ago, two_hours_ago))
            os.utime(other, (two_hours_ago, two_hours_ago))
            previous = pwsh_module._swept
            try:
                with mock.patch.object(tempfile, "gettempdir", return_value=tmp):
                    pwsh_module._sweep_stale_scripts()
            finally:
                pwsh_module._swept = previous
            self.assertFalse(os.path.exists(old))
            self.assertTrue(os.path.exists(new))
            self.assertTrue(os.path.exists(other))


class PwshValidationTest(unittest.TestCase):
    def test_rejects_non_windows(self):
        with mock.patch.object(pwsh_module, "_IS_WINDOWS", False):
            with self.assertRaisesRegex(RuntimeError, "only available on Windows"):
                pwsh("Write-Output hi")
            with self.assertRaisesRegex(RuntimeError, "only available on Windows"):
                PwshHandle("Write-Output hi")

    def test_rejects_unknown_arguments(self):
        with mock.patch.object(pwsh_module, "_IS_WINDOWS", True):
            with self.assertRaises(TypeError) as caught:
                pwsh("Write-Output hi", persistent=True)
            self.assertIn("persistent=True is not supported", str(caught.exception))
            with self.assertRaises(TypeError) as caught:
                pwsh("Write-Output hi", timeout=5)
            self.assertIn("timeout", str(caught.exception))

    def test_rejects_bad_command_types(self):
        with mock.patch.object(pwsh_module, "_IS_WINDOWS", True):
            with self.assertRaisesRegex(TypeError, "non-empty str"):
                pwsh("")
            with self.assertRaisesRegex(TypeError, "non-empty str"):
                pwsh(None)  # type: ignore[arg-type]


class PwshHandleTest(unittest.IsolatedAsyncioTestCase):
    async def test_spawns_pwsh_argv_and_cleans_script(self):
        argv_log = []
        paths = []
        real_write = pwsh_module._write_script_file

        def record_write(command):
            path = real_write(command)
            paths.append(path)
            return path

        with _windows_host(argv_log) as journal, mock.patch.object(
            pwsh_module, "_write_script_file", record_write
        ):
            result = await pwsh("Write-Output hi")
        self.assertIsInstance(result, PwshResult)
        self.assertEqual(result.exit_code, 0)
        self.assertEqual(len(argv_log), 1)
        argv = argv_log[0]
        self.assertEqual(argv[:6], [
            _pwsh_exe_path(),
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        self.assertEqual(argv[6], paths[0])
        self.assertFalse(os.path.exists(paths[0]), "temp script must be removed")
        self.assertTrue(journal.get(next(iter(journal))), "journal record written")

    async def test_watch_cleans_up_even_if_reap_raises(self):
        paths = []
        real_write = pwsh_module._write_script_file

        def record_write(command):
            path = real_write(command)
            paths.append(path)
            return path

        with _windows_host(script="import time; time.sleep(0.2)"), mock.patch.object(
            threading, "excepthook"
        ), mock.patch.object(pwsh_module, "_write_script_file", record_write):
            handle = pwsh("Write-Output hi")
            handle._reap_group = mock.Mock(side_effect=RuntimeError("reap failed"))
            deadline = time.monotonic() + 5
            while paths and os.path.exists(paths[0]) and time.monotonic() < deadline:
                await asyncio.sleep(0.05)
        self.assertTrue(paths)
        self.assertFalse(os.path.exists(paths[0]), "_watch finally must clean up")

    async def test_emits_bash_command_mime(self):
        emitted = []
        with _windows_host(), mock.patch.object(
            repl_module, "emit", side_effect=emitted.append
        ):
            await pwsh("Write-Output one\n\nWrite-Output two")
        frames = [frame for frame in emitted if "application/vnd.prime-agent.bash-command+json" in frame]
        self.assertTrue(frames)
        payload = frames[-1]["application/vnd.prime-agent.bash-command+json"]
        self.assertEqual(payload["command"], "Write-Output one\n\nWrite-Output two")
        self.assertEqual(payload["lines"], 2)

    async def test_sweep_runs_once_on_first_call(self):
        def sweep() -> None:
            pwsh_module._swept = True

        with _windows_host(), mock.patch.object(
            pwsh_module, "_sweep_stale_scripts", side_effect=sweep
        ) as sweep_mock, mock.patch.object(pwsh_module, "_swept", False):
            await pwsh("Write-Output one")
            await pwsh("Write-Output two")
        sweep_mock.assert_called_once_with()

    def test_repr_and_snapshot_directive_use_pwsh_label(self):
        handle = PwshHandle.__new__(PwshHandle)
        handle.command = "Write-Output hi"
        handle._pid = 4242
        handle._result = None
        self.assertEqual(
            repr(handle),
            "<PwshHandle pid=4242 running command='Write-Output hi'>",
        )
        snapshot = PwshSnapshot(
            output="",
            duration=1.5,
            result_time=datetime.now(timezone.utc),
            handle=handle,
        )
        self.assertTrue(snapshot.directive().startswith("pwsh: still running after 1.5s"))
        self.assertIn("pid 4242", snapshot.directive())

    def test_public_exports_and_skip_list(self):
        import rlm

        self.assertIs(rlm.pwsh, pwsh)
        self.assertIs(rlm.PwshHandle, PwshHandle)
        self.assertTrue(issubclass(PwshHandle, bash_module.BashHandle))
        self.assertIn("pwsh", repl_module._ALWAYS_SKIP)
        self.assertIn("pwsh", rlm.__all__)


def _real_pwsh_available() -> bool:
    if os.name != "nt":
        return False
    try:
        pwsh_module._pwsh_exe()
    except (RuntimeError, ValueError):
        return False
    return True


@unittest.skipUnless(_real_pwsh_available(), "needs a real Windows pwsh.exe")
class PwshWindowsSmokeTest(unittest.IsolatedAsyncioTestCase):
    async def test_real_pwsh_exit_codes_and_self_delete(self):
        paths = []
        real_write = pwsh_module._write_script_file

        def record_write(command):
            path = real_write(command)
            paths.append(path)
            return path

        with mock.patch.object(pwsh_module, "_write_script_file", record_write):
            ok = await pwsh("Write-Output '你好'")
            self.assertEqual(ok.exit_code, 0)
            self.assertIn("你好", ok.output)

            exited = await pwsh("Write-Output 'x'; exit 7")
            self.assertEqual(exited.exit_code, 7)

            native = await pwsh("cmd /c exit 5")
            self.assertEqual(native.exit_code, 5)

            thrown = await pwsh("throw 'boom'")
            self.assertEqual(thrown.exit_code, 1)
            self.assertIn("boom", thrown.output)

        for path in paths:
            for _ in range(100):
                if not os.path.exists(path):
                    break
                await asyncio.sleep(0.02)
            self.assertFalse(os.path.exists(path), f"script leaked: {path}")


if __name__ == "__main__":
    unittest.main()
