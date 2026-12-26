# preserve-session-history

## Status
Implemented on `preserve-session-history` (branched from `upstream/main` `1e2bfc6b2`).

## Purpose
Keep session transcripts intact across missing directories, write failures, ACP reloads, and UI session close.

## Related issues
- #61: session lease append target when directory is missing
- #64: persist_entry errors dropped
- #74: ACP session/load full history and busy refusal
- #75: refinement writes dropped by session fence
- #77: TUI busy state across turn_end/agent_end
- #79: persist failure log test
- #80: normalize `..` in missing session path
- #87, #145: flush held bash cards on session close
- #135: hide unnamed empty sessions
- #88: closed by using the daemon's `pa-daemon:` stderr line format for both `persist_entry_logged` and the dropped-refinement warning, matching the rest of pa-daemon

## Behavior contract
- Session row write failures go through `persist_entry_logged`; refinement writes refused by the origin session fence log a warning; both write `pa-daemon:` lines to worker stderr and their tests assert the emitted line.
- A missing session path is canonicalized through its nearest existing ancestor, and `..` in a missing tail is normalized (lexical parent cancellation), so lease ownership matches the append target.
- ACP `session/load` replays the full display transcript across compactions and refuses load while the worker is busy.
- Saved-session listing hides unnamed metadata-only session files unless explicitly opened or named.
- Closing a session flushes held bash cards, and the busy state remains until the run ends.

## Replaced upstream behavior
- Silently dropping `persist_entry` errors with `let _ =` at production call sites (the goal-update helper, refinement rows, custom messages, compaction rows).
- ACP load replaying only the compacted model view and accepting busy sessions.
- Listing metadata-only unnamed sessions as startup noise; clearing close state without flushing held bash cards.

## Implementation boundaries
- Code areas: `crates/pa-daemon/src/lease.rs`, `crates/pa-daemon/src/session_store/write.rs`, `crates/pa-daemon/src/session_store/tests.rs`, `crates/pa-daemon/src/worker/refinement.rs`, `crates/pa-daemon/src/worker/turn/engine.rs`, `crates/pa-daemon/src/worker/summary.rs`, `crates/pa-daemon/src/worker/tests/refinement_row_tests.rs`, `crates/pa-daemon/src/acp/sessions.rs`, `crates/pa-daemon/src/supervisor/sessions.rs`, `crates/pa-cli/tests/acp_mode_e2e.rs`, `crates/pa-tui/src/session_ui/apply.rs`, `crates/pa-tui/src/session_ui/lifecycle.rs`, `crates/pa-tui/tests/turn_busy_state_headless.rs`
- Settings or user-facing controls: session persistence logging; ACP session load behavior; saved-session listing; TUI session close and busy-state behavior
- What must not be reintroduced: silent persistence loss; partial ACP reload; unnamed empty sessions in the saved list; dropped held bash cards on close

## Verification
- Automated tests: Session lease/append tests, `persist_entry_logged` line assertion, ACP full-history and busy-refusal tests, supervisor session-list tests, TUI close/busy headless tests.
- Manual checks: Close a session with a held bash card and confirm it appears in the transcript; inspect ACP load after compaction; check unnamed empty files stay on disk but are hidden.
- Docker checks: Run targeted `pa-daemon`, `pa-cli`, and `pa-tui` tests and the full workspace suite in Docker.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: optional: `native-windows-runtime` for shared `acp_mode_e2e` sandbox changes
- Merge order: after `native-windows-runtime` to minimize ACP test conflicts; otherwise independent.

## Rebase notes
- Upstream touchpoints: Daemon lease and session store, ACP sessions, worker persistence, supervisor saved-session projection, TUI session apply/lifecycle.
- Known conflict areas: `persist_entry_logged` call sites and upstream's `persist_and_emit_goal_update` helper; ACP `cleanup_failed_pending_load` and `saved_session_row`'s newer `&models` argument; upstream's one-writer run state (`end_run`) replacing the fork's `run_open` flag.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `5bdb05390` fix(pa-daemon): keep session messages when the sessions directory did not exist at lease time (#63)
- `7d91260a3` fix(pa-daemon): log session rows that fail to persist instead of dropping them (#67)
- `9d16c2d8c` test(session-store): assert the logged line when a row write fails (#79)
- `94020b63a` fix(lease): normalize .. in the missing tail of a session path (#80)
- `245dc5b5e` fix(daemon): log refinement writes dropped by the origin session fence (#75)
- `7df592bc9` fix(acp): replay full history and refuse session/load while busy (#74)
- `7413906a1` fix(sessions): hide unnamed sessions with no messages (#144)
- `163df8555` fix(tui): flush held bash cards when the session closes (#145)
- `3f2031dee` test(tui): pin the busy state across turn_end and agent_end (#77)

Extraction notes: upstream already carries `canonical_session_path`'s existing-ancestor loop (#63) — the branch keeps upstream's spelling and adds only #80's `..` cancellation. The goal-update persistence goes through upstream's `persist_and_emit_goal_update` helper, now routed through `persist_entry_logged`. The fork's `emit_refinement_row` wrapper was not carried (upstream callers use `emit_refinement_row_for_generation` directly).
