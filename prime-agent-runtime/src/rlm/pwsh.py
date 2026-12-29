"""Windows PowerShell 7 (`pwsh.exe`) tool: `pwsh(command) -> PwshHandle`.

Same handle contract as bash() (job-contained tree, await/snapshot, activity
registry, completion notices, MIME events), but every call is a fresh pwsh.exe
process that runs `command` as a .ps1 script file.

The script file is written with a UTF-8 BOM, one fixed preamble line (sets
`$ProgressPreference` and UTF-8 console/output encoding, then opens a `try {`
block), the command text verbatim, and a fixed epilogue that captures `$?` /
`$LASTEXITCODE`, deletes the script file in `finally`, and normalizes the exit
code. `-EncodedCommand` is not used: PowerShell 5.1 and 7 both prefix error
records with CLIXML on that path, and the command line is capped at 32,767
characters.
"""

from __future__ import annotations

import os
import tempfile
import time
from typing import Any

from .bash import (
    _BASH_COMMAND_MIME,
    BashHandle,
    BashResult,
    BashSnapshot,
    _capped,
    _install_shutdown_hook,
)

_IS_WINDOWS = os.name == "nt"  # tests patch this on Linux CI

_WINDOWS_ONLY = "pwsh() is only available on Windows hosts; use bash() on POSIX"
_NEEDS_PWSH = (
    "pwsh() needs PowerShell 7 (pwsh.exe). Install it (winget install --id "
    "Microsoft.PowerShell) or set PRIME_AGENT_PWSH to the absolute path of "
    "pwsh.exe. Searched:\n  {paths}"
)

# One preamble line: quiet 5.1's first-use progress records (a CLIXML noise source),
# force UTF-8 for PowerShell's own stdout and for data sent to native children
# (5.1 defaults to the OEM code page; 7.x is already UTF-8; setters throw without a
# console handle, hence try/catch), and open the try block on the same line so the
# user's script still starts on file line 2 (runtime error line numbers shift by 1).
_PREAMBLE_TRY = (
    "$ProgressPreference='SilentlyContinue'; "
    "try{[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)}catch{}; "
    "try{$OutputEncoding=[System.Text.UTF8Encoding]::new($false)}catch{}; try {"
)

# Epilogue: capture $? / $LASTEXITCODE, delete the script file in finally (runs
# on exit/throw/return too), then normalize the process exit code.
_EPILOGUE = (
    "$__prime_agent_ok = $?\r\n"
    "$__prime_agent_last = $LASTEXITCODE\r\n"
    "} finally {\r\n"
    "Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n"
    "}\r\n"
    "if(-not $__prime_agent_ok){if($__prime_agent_last){exit $__prime_agent_last}; exit 1}; exit 0"
)
_UTF8_BOM = b"\xef\xbb\xbf"

_SCRIPT_PREFIX = "prime-agent-pwsh-"
_SWEEP_MAX_AGE_S = 3600
_swept = False


def _pwsh_candidates() -> list[str]:
    candidates = [
        r"C:\Program Files\PowerShell\7\pwsh.exe",
        r"C:\Program Files\PowerShell\7-preview\pwsh.exe",
    ]
    local = os.environ.get("LOCALAPPDATA")
    if local:
        apps = os.path.join(local, "Microsoft", "WindowsApps")
        candidates.append(os.path.join(apps, "pwsh.exe"))
        candidates.append(
            os.path.join(apps, "Microsoft.PowerShell_8wekyb3d8bbwe", "pwsh.exe")
        )
    profile = os.environ.get("USERPROFILE")
    if profile:
        candidates.append(os.path.join(profile, ".dotnet", "tools", "pwsh.exe"))
    return candidates


def _pwsh_exe() -> str:
    # Read per call so env changes made in the REPL apply to later calls.
    override = os.environ.get("PRIME_AGENT_PWSH")
    if override:
        if not os.path.isabs(override):
            raise ValueError("PRIME_AGENT_PWSH must be an absolute path")
        return override
    candidates = _pwsh_candidates()
    for candidate in candidates:
        if os.path.isfile(candidate):
            return candidate
    raise RuntimeError(_NEEDS_PWSH.format(paths="\n  ".join(candidates)))


def _wrapper_script(command: str) -> str:
    return f"{_PREAMBLE_TRY}\r\n{command}\r\n{_EPILOGUE}\r\n"


def _write_script_file(command: str) -> str:
    fd, path = tempfile.mkstemp(prefix=f"{_SCRIPT_PREFIX}{os.getpid()}-", suffix=".ps1")
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(_UTF8_BOM + _wrapper_script(command).encode("utf-8"))
    except BaseException:
        try:
            os.remove(path)
        except OSError:
            pass
        raise
    return path


def _sweep_stale_scripts() -> None:
    """Delete old leftover scripts in the temp directory (sudden power loss).

    Windows-only in practice: called from pwsh() once per process. Only files
    matching `prime-agent-pwsh-*.ps1` and older than `_SWEEP_MAX_AGE_S` are
    removed, so a script another kernel just wrote is never touched.
    """
    global _swept
    _swept = True
    try:
        temp = tempfile.gettempdir()
        now = time.time()
        for name in os.listdir(temp):
            if not (name.startswith(_SCRIPT_PREFIX) and name.endswith(".ps1")):
                continue
            path = os.path.join(temp, name)
            try:
                if now - os.path.getmtime(path) > _SWEEP_MAX_AGE_S:
                    os.remove(path)
            except OSError:
                pass
    except OSError:
        pass


class PwshHandle(BashHandle):
    """BashHandle that runs `command` as a PowerShell 7 script file."""

    _label = "pwsh"

    def __init__(self, command: str) -> None:
        if not _IS_WINDOWS:
            raise RuntimeError(_WINDOWS_ONLY)
        self._script_path: str | None = None
        super().__init__(command)

    def _windows_spawn_argv(self) -> list[str]:
        exe = _pwsh_exe()  # resolve before creating the temp file
        self._script_path = _write_script_file(self.command)
        return [
            exe,
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            self._script_path,
        ]

    def _cleanup_spawn_artifacts(self) -> None:
        path, self._script_path = self._script_path, None
        if path:
            try:
                os.remove(path)
            except OSError:
                pass


PwshResult = BashResult
PwshSnapshot = BashSnapshot


def pwsh(command: str, **unknown: Any) -> PwshHandle:
    """Run `command` as a PowerShell 7 script in a fresh pwsh.exe process.

    Same contract as bash() for the handle: synchronous launch, await for a
    PwshResult (BashResult fields), bounded await degrading to a PwshSnapshot
    (BashSnapshot), completion notice, .kill(), activity registry. `command`
    is the literal text of a .ps1 script body: no extra shell-escaping layer.
    It runs after one fixed preamble line (so `param(...)`, `using ...`, and
    `#requires` cannot start the script) and before one fixed epilogue. No
    state persists between calls; there is no `persistent` parameter.
    """
    if not _IS_WINDOWS:
        raise RuntimeError(_WINDOWS_ONLY)
    if unknown:
        raise TypeError(
            "pwsh() takes only command — not "
            + ", ".join(repr(name) for name in sorted(unknown))
            + ". Each pwsh() call is a fresh pwsh.exe process: no state "
            "persists between calls and persistent=True is not supported."
        )
    if not isinstance(command, str) or not command:
        raise TypeError("command must be a non-empty str")
    global _swept
    if not _swept:
        _sweep_stale_scripts()
    _install_shutdown_hook()
    handle = PwshHandle(command)
    from . import repl

    repl.emit(
        {
            _BASH_COMMAND_MIME: {
                "command": _capped(command),
                "lines": sum(1 for line in command.splitlines() if line.strip()),
            }
        }
    )
    return handle
