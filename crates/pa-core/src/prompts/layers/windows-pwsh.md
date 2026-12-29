## Windows PowerShell tool

On this Windows host the Python REPL also binds `pwsh`, a PowerShell 7 shell tool:

- `pwsh(command: str) -> PwshHandle`: synchronous, returns immediately and runs `command` as a PowerShell 7 script (`pwsh.exe`, `-NoProfile -NonInteractive`) in a fresh process; when a command is finished outside the calling `python_repl` block, a notification is sent to the agent; each `pwsh()` call is its own process, so shell state does not persist between calls (the working directory is the REPL's current directory)
  - `command` is the literal text of a `.ps1` script body: quotes, newlines, here-strings and `$` variables pass through unchanged, with no extra shell-escaping layer. It runs after one fixed preamble line (sets `$ProgressPreference` and UTF-8 console/output encoding) and before one fixed epilogue: do not begin the script with `param(...)`, `using ...`, or `#requires`
  - `PwshHandle`:
    - `.pid: int`
    - `.running: bool`
    - `.command: str`
    - `.tail(n: int = 50) -> str`
    - `.output() -> str`
    - `.poll() -> PwshResult | None`
    - `.kill(sig: int = SIGTERM, grace: float = 5.0) -> None`
    - `await handle`: waits according to this session's shell completion contract; the handle remains awaitable after command completion
  - `PwshResult`
    - `.exit_code: int`
    - `.output: str`
    - `.duration: float`
  - exit code: `exit N` returns N. Otherwise, when the last statement failed (`$?` is False): the last native command's `$LASTEXITCODE` if one is set (e.g. `cmd /c exit 5` → 5), else 1; a successful last statement returns 0. To return a native command's exact code, end the script with `exit $LASTEXITCODE`
  - PowerShell error records arrive as plain text in the combined stdout+stderr output, prefixed with the temporary script path and a line number one line above the user script (a syntax error may point at line 1)
  - startup costs about half a second per call: put related statements into one `pwsh()` call instead of several round trips
  - there is no `persistent` parameter; `persistent=True` is not supported
