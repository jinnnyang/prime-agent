# native-windows-runtime

## Status
Implemented on `native-windows-runtime` (branched from `upstream/main` `1e2bfc6b2`); commit `8c6a8da44 fix(windows): native Windows runtime parity`.

## Purpose
Make the native Windows runtime match Unix behavior for clipboard, ACP process handles, and test parity.

## Related issues
- #15: Windows dev-box test failures
- #21: clipboard mojibake
- #58: ACP daemon holds stdio pipes
- #60, #65: ACP e2e sandbox and absolute cwd
- #93, #133, #140: clipboard BOM and image paste
- #98: LF line endings
- #30, #57, #68: remaining Windows test/dev-box debt tracked during verification

## Behavior contract
- Clipboard copy strips BOM and edge zero-width characters before writing; clip.exe receives a BOM-marked UTF-16LE payload where used, and Set-Clipboard writes BOM-free.
- Clipboard image paste reads native Windows clipboard images.
- A daemon spawned for ACP mode on Windows does not inherit the client stdout/stderr pipes and cannot block EOF.
- Windows tests ungate only platform-appropriate cases: Unix-only window/settings/refine/package tests are gated, ledger JSON fixtures use `serde_json`, and ACP e2e uses absolute cwd and a sandboxed agent dir.
- `.gitattributes` pins LF line endings, and Windows packaging uses POSIX tar listing rules.

## Replaced upstream behavior
- Unix-only assumptions in Windows test fixtures and e2e working directories.
- Windows clipboard encoding that produced mojibake or injected BOM markers.
- ACP daemon inheriting parent stdio handles on Windows.

## Implementation boundaries
- Code areas: `crates/pa-tui/src/clipboard.rs`, `crates/pa-tui/src/clipboard_image.rs`, `crates/pa-tui/src/session_ui/prompt.rs`, `crates/pa-cli/src/print_runtime.rs`, `crates/pa-cli/tests/acp_mode_e2e.rs`, `crates/pa-core/src/platform/process.rs`, `crates/pa-core/src/agent_traces/tests.rs`, `crates/pa-core/src/auth/resolve_config_value.rs`, `crates/pa-core/src/kernel/orphan_journal.rs`, `crates/pa-core/src/packages/tests.rs`, `crates/pa-core/src/session/manager/tests.rs`, `crates/pa-core/src/session/window.rs`, `crates/pa-core/src/session/window_cache.rs`, `crates/pa-core/src/session_engine/goal_driver/tests.rs`, `crates/pa-core/src/session_engine/refine.rs`, `crates/pa-core/src/tools/path_utils.rs`, `crates/pa-tui/src/autocomplete/file_index.rs`, `crates/pa-tui/src/incident_notices.rs`, `crates/pa-tui/src/session_open_error.rs`, `crates/pa-types/src/platform/file_id.rs`, `crates/pa-types/src/platform/mod.rs`, `crates/pa-types/src/platform/windows_pipe.rs`, `.gitattributes`
- Settings or user-facing controls: Windows clipboard copy and image paste; ACP daemon handle inheritance on Windows; Windows test fixtures and gates; no kernel uv or PowerShell update logic here
- What must not be reintroduced: clipboard encoding regressions; ACP inherited stdio pipes; Unix-only tests silently skipped or failing on Windows; CRLF churn from vendored files

## Verification
- Automated tests: Clipboard unit tests, `a_spawned_child_does_not_hold_the_parent_stdout_pipe` regression, `acp_mode_e2e` sandbox/cwd tests, Windows test-gated `pa-daemon`/`pa-core` suites, line-ending check.
- Manual checks: On a Windows dev box verify copying non-ASCII and leading BOM text, pasting an image, and running ACP mode without hanging; check `git ls-files --eol` reports LF.
- Docker checks: Run targeted `pa-tui`/`pa-cli`/`pa-core` tests and the full workspace suite in Docker; keep source files LF.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `isolate-kernel-venv` for the updated venv layout used by ACP kernel tests
- Merge order: after `isolate-kernel-venv`; before `preserve-session-history` because both touch `acp_mode_e2e.rs`.

## Rebase notes
- Upstream touchpoints: Windows clipboard, process handle inheritance, Windows test gates, ACP e2e, line-ending policy.
- Known conflict areas: Clipboard backends, process spawn code, platform modules, and ACP e2e tests. Recheck `71a9d658f` package-test `cfg(unix)` hunk on the clean base and carry it here only if upstream still lacks it.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `6dea1167d` fix(tests): make the Windows dev box as green as Linux CI (#15) (#16)
- `1b691d092` fix(tui): hand clip.exe a BOM-marked UTF-16LE copy payload (#22)
- `99c302458` fix(tui): never copy a leading BOM to the clipboard (#93)
- `a2363015d` fix(tui): strip every leading BOM from a copy, not just the first
- `a66dd3b12` fix(tui): write the Windows clipboard BOM-free through Set-Clipboard (#134)
- `2aa3f529d` fix(tui): read clipboard images on native Windows (#142)
- `20a6bc834` fix(acp): keep the started daemon from holding the client's stdio pipes on Windows (#59)
- `547bd2ff2` test(pa-cli): run the acp_mode_e2e daemon against a sandboxed agent dir (#62)
- `15030e577` test(pa-cli): use an absolute cwd in the acp_cwd_mismatch test (#66)
- `195b3c9c0` fix(refine): gate seed_store_memory test helper on unix
- `f5526fc60` fix(pa-core): gate unix-only settings test import
- `a5432c99e` test(daemon): gate unix-only windowed tests on Windows (#147)
- `e0658d6e9` test(daemon): build ledger fixtures with serde_json (#148)
- `b1d088fda` chore: pin LF line endings with .gitattributes (#98)
