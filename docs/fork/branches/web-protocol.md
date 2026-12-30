# web-protocol

## Status
Implemented on `web-protocol` from `upstream-main` (`ed568f8de`), opened 2026-12-30 for the pa-web frontend protocol work; commits `594d4248c` (branch rules), `c4836ca2f` (contract extension), `198fbdca7` (provider-auth commands and `get_entry_payload`, schema revision 32), `87f2c5895` (`elide_snapshot_thinking` and the omitted command types, schema revision 33).

## Purpose
Make the daemon's stable frontend contract cover the commands a web client needs, and add the protocol commands a web frontend needs that the daemon does not have yet.

## Related issues
- None (fork-local).

## Behavior contract
- `docs/frontend-contract.md` lists every existing daemon command a web frontend relies on (session read/tree/fork/export, prompt queue, compact/refine, model/thinking, bash and persistent shells, cron/heartbeat/goal, skills resources, session naming/search, saved-session management, MCP read, RLM subagents), plus the outbound frames `session_list_item`, `session_list_progress`, `side_question_event`, and `auth_login_event`, plus the `session_event` types `goal_update`, `session_info_changed`, `service_tier_changed`, `rlm_child_update`, `rlm_progress_note`, and `ipython_sent_agent_message`.
- Provider auth commands let a web client list providers (`auth_providers`), start and complete a login (`auth_login_start`, `auth_login_submit`, `auth_login_cancel`, with `auth_login_event` frames on the requesting connection), log out (`auth_logout`), and set an API key (`auth_set_api_key`) without the CLI; credential values stay in the agent-dir `auth.json` and never cross the wire.
- Entry-level payload fetch (`get_entry_payload`) returns one entry's raw, un-elided message: the payloads `elide_snapshot_images` (tool-result images and videos) and `elide_snapshot_thinking` (assistant thinking text, with `thinkingSignature` kept and redacted blocks left intact) drop from snapshots and `get_messages` pages; `get_session_messages` always elides both.
- Additive protocol changes keep `DAEMON_PROTOCOL_VERSION = 7` and bump `DAEMON_SCHEMA_REVISION` and `DAEMON_SCHEMA_ID` (current: revision 33, `protocol-7-schema-33-c79f053cae91`); the new commands are gated by the schema revision alone, while the `elide_snapshot_thinking` client capability name also joins `serverCapabilities`.
- Internal worker-plane commands are not part of the frontend contract.

## Replaced upstream behavior
- None. The contract only documents existing commands and adds additive commands.

## Implementation boundaries
- Code areas: `docs/frontend-contract.md`, `crates/pa-types/src/daemon/{mod,command,outbound,plane}.rs`, `crates/pa-daemon/src/provider_auth.rs`, `crates/pa-daemon/src/snapshot_stream.rs`, `crates/pa-daemon/src/supervisor.rs`, `crates/pa-daemon/src/supervisor/clients.rs`, `crates/pa-daemon/src/protocol.rs`, `crates/pa-daemon/src/worker/commands.rs`, `crates/pa-daemon/src/worker/connection.rs`, `crates/pa-daemon/src/session_store.rs`, `crates/pa-daemon/src/session_store/view.rs`, and the tests `crates/pa-daemon/tests/provider_auth_e2e.rs`, `crates/pa-daemon/tests/command_breadth.rs`, `crates/pa-daemon/tests/supervisor_e2e/lifecycle.rs`, `crates/pa-daemon/src/worker/tests/windowed_attach_tests.rs`; plus `.changes/web-protocol.md`.
- Provider auth runs in the supervisor (control plane; shared `auth.json`), `get_entry_payload` runs in the session worker.
- Settings or user-facing controls: none
- What must not be reintroduced: worker-plane commands in the frontend contract; a protocol version bump for additive changes

## Verification
- Automated tests: `cargo test -p pa-types`; `cargo test -p pa-daemon --lib snapshot_stream`; `cargo test -p pa-daemon --lib provider_auth`; `cargo test -p pa-daemon --lib get_entry_payload`; `cargo test -p pa-daemon --test command_breadth`; `cargo test -p pa-daemon --test provider_auth_e2e`; `cargo test -p pa-daemon --test supervisor_e2e attach`; `cargo clippy --workspace --all-targets -- -D warnings`; `make deny`.
- Manual checks: `python3 scripts/fork/check_branch_annotations.py` (from `refactor/plan-docs`) -> ok (38 markers, 42 changed Rust hunks covered).
- Known environment note: the `supervisor_e2e` lifecycle test fails on macOS (it expects a `proc:` process start id; macOS yields `ps:`), on `upstream-main` `ed568f8de` as well as on this branch.
- Docker checks: none

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: last (independent)

## Rebase notes
- Upstream touchpoints: `docs/frontend-contract.md`, `crates/pa-types/src/daemon/command.rs`, `crates/pa-types/src/daemon/outbound.rs`, `crates/pa-types/src/daemon/plane.rs`, `crates/pa-types/src/daemon/mod.rs`, `crates/pa-daemon/src/protocol.rs`, `crates/pa-daemon/src/snapshot_stream.rs`, `crates/pa-daemon/src/supervisor.rs`, `crates/pa-daemon/src/supervisor/clients.rs`, `crates/pa-daemon/src/worker/commands.rs`, `crates/pa-daemon/src/worker/connection.rs`, `crates/pa-daemon/src/session_store.rs`, `crates/pa-daemon/src/session_store/view.rs`
- Known conflict areas: `DAEMON_SCHEMA_REVISION` / `DAEMON_SCHEMA_ID` constants; the contract doc tables; `KNOWN_COMMAND_TYPES`, `command_type_name`, `command_active_session_id`; `Worker::dispatch`'s hydrate match
- Last reviewed upstream commit: `ed568f8de`

## Initial source commits

- `594d4248c` docs(fork): add web-protocol branch rules
- `c4836ca2f` docs(daemon): extend the frontend contract to the web client command set
- `198fbdca7` feat(daemon): add provider-auth commands and get_entry_payload
- `87f2c5895` feat(daemon): add elide_snapshot_thinking and register the omitted command types
