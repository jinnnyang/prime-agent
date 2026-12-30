# web-protocol

## Status
Active on `web-protocol` from `upstream-main` (`ed568f8de`), opened 2026-12-30 for the pa-web frontend protocol work.

## Purpose
Make the daemon's stable frontend contract cover the commands a web client needs, and add the protocol commands a web frontend needs that the daemon does not have yet.

## Related issues
- None (fork-local).

## Behavior contract
- `docs/frontend-contract.md` lists every existing daemon command a web frontend relies on (session read/tree/fork/export, prompt queue, compact/refine, model/thinking, bash and persistent shells, cron/heartbeat/goal, skills resources, session naming/search, saved-session management, MCP read, RLM subagents), plus the outbound frames `session_list_item`, `session_list_progress`, and `side_question_event`, plus the `session_event` types `goal_update`, `session_info_changed`, `service_tier_changed`, `thinking_level_changed`, `rlm_child_update`, `rlm_progress_note`, `rlm_subagent`, and `ipython_sent_agent_message`.
- Provider auth commands let a web client list providers, start and complete a login, log out, and set an API key without the CLI.
- Entry-level payload fetch returns an entry's elided image or thinking content when the client opts into `elide_snapshot_images`.
- Additive protocol changes keep `DAEMON_PROTOCOL_VERSION = 7` and bump `DAEMON_SCHEMA_REVISION` and `DAEMON_SCHEMA_ID`.
- Internal worker-plane commands are not part of the frontend contract.

## Replaced upstream behavior
- None. The contract only documents existing commands and adds additive commands.

## Implementation boundaries
- Code areas: `docs/frontend-contract.md`, `crates/pa-types/src/daemon/*`, `crates/pa-daemon/src/*` handlers for any new command
- Settings or user-facing controls: none
- What must not be reintroduced: worker-plane commands in the frontend contract; a protocol version bump for additive changes

## Verification
- Automated tests: daemon protocol tests for new commands; `cargo test -p pa-types -p pa-daemon`
- Manual checks: `python3 scripts/fork/check_branch_annotations.py`
- Docker checks: none

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: last (independent)

## Rebase notes
- Upstream touchpoints: `docs/frontend-contract.md`, `crates/pa-types/src/daemon/command.rs`, `crates/pa-types/src/daemon/outbound.rs`, `crates/pa-types/src/daemon/mod.rs`, `crates/pa-daemon/src/server.rs`, `crates/pa-daemon/src/worker/commands.rs`
- Known conflict areas: `DAEMON_SCHEMA_REVISION` / `DAEMON_SCHEMA_ID` constants; the contract doc tables
- Last reviewed upstream commit: `ed568f8de`
