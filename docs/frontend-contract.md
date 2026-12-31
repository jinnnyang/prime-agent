# Daemon v7 Frontend and Platform Gateway Contract

This document defines the versioned, stable subset of the Prime Agent Daemon v7 wire protocol for frontend clients and platform gateways (`T-0285`).

All command names, outbound frame types, and field names match the Rust source of truth in `crates/pa-types/src/daemon/{mod.rs,command.rs,outbound.rs}` and `crates/pa-daemon/src/`.

## 1. Protocol identity and framing

Constants from `crates/pa-types/src/daemon/mod.rs`:

- `DAEMON_PROTOCOL_NAME`: `"prime-agent.daemon"`
- `DAEMON_PROTOCOL_VERSION`: `7`
- `DAEMON_SCHEMA_REVISION` and `DAEMON_SCHEMA_ID`: defined in `crates/pa-types/src/daemon/mod.rs` (clients compare `schemaId` by exact match during handshake and should read the current constants from `mod.rs` rather than hardcoding a schema hash in documentation).

Every frame is one UTF-8 JSON object terminated by `\n` (JSONL).

### Inbound command wire format (`DaemonCommandWire`)

Clients may send either a bare command object or a `DaemonCommandEnvelope`:

```json
{
  "type": "command",
  "id": "cmd-1",
  "protocol": { "name": "prime-agent.daemon", "version": 7 },
  "clientId": "client-1",
  "command": {
    "type": "prompt",
    "activeSessionId": "sess-1",
    "message": "Summarize the test failures."
  }
}
```

- `DaemonCommand` uses `#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]`.
- Bare commands include `id` directly on the command object.
- Responses correlate by `id` and `command` inside `DaemonResponse`:
  `{ "type": "response", "id"?, "command", "success", "data"?, "error"?, "errorInfo"? }`.

### Outbound frame format (`DaemonOutbound`)

Outbound frames use `#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]`.
On connect, the daemon sends `daemon_hello` containing `socketPath`, `protocol`, `schemaId`, `schemaRevision`, `appVersion`, `runtime`, `clientId`, and `serverCapabilities`.

## 2. Consumer topology: local IPC and intended Platform gateway design

1. **Local desktop apps, TUI, and CLI (implemented):** Connect directly to the local daemon Unix domain socket (or Windows named pipe) using Daemon v7 JSONL. `pa-daemon` serves this local IPC transport directly and does not serve WebSocket or SSE itself.
2. **Web UI and Platform gateway (intended design):** Remote browser or platform clients are intended to connect through a thin authenticated BFF or gateway that terminates user authentication, enforces workspace and tenant authorization, and proxies this same Daemon v7 JSONL subset over WebSocket or SSE rather than inventing a second session protocol.

## 3. Stable frontend command subset

### Sessions and roster

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `list` | — | `id`, `all`, `cwd`, `sessionDir`, `includeClientOwned` | List active daemon sessions. `all: true` also folds saved sessions into the reply, read synchronously (non-streaming); use `list_saved_sessions` to stream pages. |
| `list_saved_sessions` | — | `id`, `activeSessionId`, `cwd`, `sessionDir`, `scope`, `limit`, `cursor`, `includePassiveChildren`, `rootSessionFile` | Page saved session files (streams `session_list_item` + `session_list_progress`; the final `response.data` is `{ sessions, remaining, nextCursor? }`). `includePassiveChildren: false` walks roots only; `rootSessionFile` scopes the walk to one root's passive children. |
| `create` | — | `id`, `sessionPath`, `continueRecent`, `noSession`, `name`, `config`, `telemetryDisabled`, `runtimeMetadata`, `lifecycle`, `env`, `launchEnv` | Create or open a session (`lifecycle`: `"resident"` or `"client_owned"`). The supervisor spreads `config` to the top level on the worker: pass `config.cwd` (and `config.sessionDir`); a missing cwd defaults to `"/"`. |
| `attach` | `activeSessionId` | `id`, `clientId`, `capabilities`, `resumeCursor`, `telemetryDisabled`, `recoveryConfig`, `env`, `launchEnv` | Attach to a session. The reply is a `response` whose `data` is the attach result (see the attach result section below), followed by snapshot frames when the transcript streams chunked. |
| `reattach` | `activeSessionId`, `targetActiveSessionId` | `id`, `clientId`, `capabilities`, `resumeCursor`, `telemetryDisabled`, `recoveryConfig`, `env`, `launchEnv` | Switch attachment to another session atomically; the reply has the attach result shape, with `purpose: "replacement"` on a chunked transcript. |
| `detach` | — | `id`, `activeSessionId` | Detach from the current or named session. |
| `kill` | `activeSessionId` | `id` | Terminate a live session worker. |
| `rename` | `activeSessionId`, `name` | `id`, `renamedBy` | Rename a session. |
| `roster_subscribe` | — | `id` | Subscribe to live `roster_update` pushes. |
| `roster_unsubscribe` | — | `id` | Stop live `roster_update` pushes. |

#### The attach result (`response.data`)

`attach` and `reattach` answer with a `response` whose `data` is the attach result; there is no `session_attached` frame.

- Keys: `protocol`, `activeSessionId`, `snapshot` (`DaemonSessionSnapshot`), `replay` (`DaemonReplayInfo`), `lastEventSequence`, `lastEventCursor`, `client` (`{ id, capabilities }`), and `snapshotStream` (`{ id, messageCount, targetChunkBytes }`) when the transcript streams chunked.
- `state` and `messages` appear at the top level only for a direct worker attach without `slim_attach`. The supervisor always routes attaches under a slim capability set, so through it `state`/`messages` live only inside `snapshot` (`snapshot.summary`, `snapshot.state`, `snapshot.messages`) whatever the client asked for. The client's own list is echoed in `client.capabilities`.
- Client payload elision (snapshots and `get_messages` pages): with `elide_snapshot_images` a `toolResult` image/video payload travels as `data: ""` plus `elidedBytes` (images also keep `widthPx`/`heightPx`); with `elide_snapshot_thinking` an assistant `thinking` block travels as `thinking: ""` plus `elidedBytes`, its `thinkingSignature` kept and redacted blocks left intact. The daemon keeps the raw content: `get_entry_payload` returns it.
- `snapshot`: `activeSessionId`, `summary`, `state`, `messages`, optional `sessionContext`, `sessionTree`, `lastEventSequence`, `lastEventCursor`, `parent`, `children`, and — on a `windowed_snapshot` attach — `historyBeforeEntryId` and `lastUserPromptMs`.
- Under `chunked_snapshot`, `snapshot.messages` is `[]` in the reply and `snapshotStream.id` names the stream: `session_snapshot_begin` (`snapshotId` = `snapshotStream.id`, `purpose` = `attach` | `replacement` | `resync`, the `snapshot` header, `messageCount`, `targetChunkBytes`), then `session_snapshot_chunk` (`snapshotId`, `index`, `messages`) per chunk, then `session_snapshot_end` (`chunkCount`, `lastEventSequence`, `lastEventCursor`); a failure is `session_snapshot_failed` (`error`).
- `replay`: `status` (`"complete"`, `"partial"`, or `"unavailable"`), `fromSequence`, `toSequence`, `fromCursor`, `toCursor`, `reason`.

### Prompts, steering, and queue

`prompt`, `prompt_and_wait`, `steer`, and `follow_up` share `PromptInput` optional fields:
`content`, `images`, `streamingBehavior` (`"steer"` or `"followUp"`), `queueIfBusy`, `expandPromptTemplates`, `source`, `agentMessageId`, `customMessage`, `queueKey`, `prefixMessages`, `admissionId`.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `prompt` | `activeSessionId`, `message` | `id`, `PromptInput` fields | Submit a user prompt (returns on admission). |
| `prompt_and_wait` | `activeSessionId`, `message` | `id`, `PromptInput` fields | Submit a prompt and wait for turn settlement. |
| `steer` | `activeSessionId`, `message` | `id`, `PromptInput` fields, `requireBusy` | Enqueue a steering message for an active run. `requireBusy: true` queues only into a running turn: an idle, paused, or suspended session answers `{ queued: false }` and starts nothing. |
| `follow_up` | `activeSessionId`, `message` | `id`, `PromptInput` fields | Enqueue a follow-up message after the active run settles. |
| `abort` | `activeSessionId` | `id`, `scope` | Abort the active turn or scoped background work. |
| `get_queue` | `activeSessionId` | `id` | Inspect queued steering and follow-up messages. |
| `clear_queue` | `activeSessionId` | `id` | Clear queued steering and follow-up messages. |
| `resume_queue` | `activeSessionId` | `id` | Resume a suspended queue after abort or compaction. |

### Transcript, traces, and subagents

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `get_state` | `activeSessionId` | `id` | Read current session state summary. |
| `get_messages` | `activeSessionId` | `id`, `page`, `historyLeafId`, `capabilities` | Read display transcript. `page` (`TranscriptPage`) is `{"from":"end","before"?,"limit"}` or `{"from":"start","after"?,"until"?,"limit"}`; a paged reply is `{ messages, firstEntryId, lastEntryId, more, historyLeafId }` and a request on another branch fails with `History branch changed`. Without `page` the reply is `{ messages }` for the whole branch. |
| `get_session_messages` | `activeSessionId`, `start`, `limit`, `roles` | `id`, `sessionFile` | Slice persisted branch rows by role glob (`start`, `limit`, `roles`). Rust-native extension (not in the TypeScript daemon): the reply is `{ messages: [{ index, id, message }], total }`; `id` is the row's entry id, and image and thinking payloads are always elided. |
| `get_session_stats` | `activeSessionId` | `id` | Read token usage, cost, and context-window stats. |
| `get_rlm_children` | `activeSessionId` | `id` | List direct RLM child subagents and live activity. |

`get_messages` pages the display transcript: pass the `historyLeafId` from the previous reply back on the next page, and re-anchor (or restart the walk) if the reply fails with `History branch changed`. The reply's `messages` are `AgentMessage` rows without per-row entry ids — take ids from `get_session_messages` (its rows keep `id`). With `capabilities: ["elide_snapshot_images"]` image payloads in the reply are elided; with `capabilities: ["elide_snapshot_thinking"]` assistant thinking text is elided the same way (empty `thinking` plus `elidedBytes`).

### Bash, heartbeats/cron, and controls

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `execute_bash` | `activeSessionId`, `command` | `id`, `excludeFromContext`, `transient`, `runId` | Run an interactive user bash command in the session cwd. |
| `abort_bash` | `activeSessionId` | `id` | Abort the active interactive bash command. |
| `list_kernel_bash` | `activeSessionId` | `id` | List background `bash()` jobs owned by the session's `python_repl` kernel. |
| `tail_kernel_bash` | `activeSessionId`, `activityId` | `id`, `lines` | Tail output of one kernel background bash job. |
| `kill_kernel_bash` | `activeSessionId`, `activityId` | `id` | Terminate one kernel background bash job. |
| `execute_python_cell` | `activeSessionId`, `code` | `id`, `cellId` | Run a user-authored Python cell in the session's shared kernel and answer when it settles. `cellId` is the cancellation key for `stop_python_cell` (generated when omitted and echoed in the reply). The reply is the settled cell details: `status` (`ok` / `error` / `aborted`), `kernelRestarted`, `durationMs`, optional `stdout` / `stderr` / `result` / `error`, `displays` (`[{ mime, data }]` from `emit()`, in order, excluding internal `application/vnd.prime-agent.*` entries), `attachments` (`[{ mimeType, data, path?, bytes }]` with base64 payloads), plus the settled `diffs`, `bashCommands`, `sentAgentMessages`, `transcriptReads`, `inboxMessages`, and `backgroundOutput` fields. |
| `stop_python_cell` | `activeSessionId`, `cellId` | `id` | Cancel an in-flight `execute_python_cell`; reply `{ cellId, stopped }` (`stopped: false` when the cell already settled). |
| `list_python_names` | `activeSessionId` | `id` | List live user-defined kernel variable names without booting an idle kernel. Reply `{ running, names }` (`running: false`, empty `names` when no kernel is running). |
| `list_persistent_shells` | — | `id` | List persistent background shells across sessions. |
| `cron_list` | — | `id`, `activeSessionId`, `includeInactive` | List scheduled cron jobs. |
| `cron_add` | `activeSessionId`, `schedule`, `prompt` | `id`, `promoteOwnedSession` | Create a scheduled cron job. |
| `cron_cancel` | `jobId` | `id`, `activeSessionId` | Cancel a cron job by id. |
| `heartbeats_list` | — | `id`, `activeSessionId` | List recurring heartbeat jobs. |
| `heartbeat_set` | `activeSessionId`, `schedule`, `prompt` | `id`, `deliveryMode`, `promoteOwnedSession` | Configure a session heartbeat. |
| `heartbeat_update` | `activeSessionId`, `action` | `id` | Pause, resume, or update a session heartbeat. |
| `heartbeat_manage` | `activeSessionId`, `jobId`, `action` | `id` | Manage one heartbeat job by id. |
| `set_model` | `activeSessionId`, `provider`, `modelId` | `id` | Switch the session's active model. |
| `set_thinking_level` | `activeSessionId` | `id`, `level` | Set the session's reasoning/thinking level. |
| `compact` | `activeSessionId` | `id`, `customInstructions` | Trigger manual compaction. |
| `refine` | `activeSessionId` | `id`, `instructions`, `rollbackId`, `global` | Trigger continual harness refinement or rollback. |

### Session navigation, management, and exports

Session replacement (`new_session`, `switch_session`, `import_jsonl`) and tree navigation (`get_session_tree`, `fork`, `navigate_tree`) keep the same attachment; the daemon answers with a `session_replaced` frame when the transcript changes.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `get_session_header` | `activeSessionId` | `id` | Read the session file header (id, cwd, name, timestamps). |
| `get_session_context` | `activeSessionId` | `id` | Read the active-branch context (`messages`, `thinkingLevel`, `serviceTier`, `model`). |
| `get_connection_state` | `activeSessionId` | `id` | Read live connection state: streaming/compacting/bash flags, model, thinking level, service tier, queue modes, and other session switches. |
| `get_session_tree` | `activeSessionId` | `id` | Read the session tree (entries and branch layout) for tree navigation. |
| `get_user_messages_for_forking` | `activeSessionId` | `id` | List the user messages on the active branch that can serve as fork points. |
| `fork` | `activeSessionId`, `entryId` | `id`, `position` | Fork the session at `entryId`; `position` selects the fork point beside that entry. |
| `navigate_tree` | `activeSessionId`, `targetId` | `id`, `summarize`, `customInstructions`, `replaceInstructions`, `label` | Move the active branch to `targetId`, optionally with a branch summary (`customInstructions`, `replaceInstructions`, `label`). |
| `new_session` | `activeSessionId` | `id`, `parentSession` | Replace the live session with a new session file, optionally parented to the current one. |
| `switch_session` | `activeSessionId`, `sessionPath` | `id`, `cwdOverride` | Replace the live session with the session at `sessionPath`; `cwdOverride` rebinds the cwd. |
| `import_jsonl` | `activeSessionId`, `inputPath` | `id`, `cwdOverride` | Import the session JSONL file at `inputPath` as a session replacement. |
| `export_html` | `activeSessionId` | `id`, `outputPath` | Export the session as HTML; the reply is `{ path }` only (no HTML body). Without `outputPath` the file is written as the relative name `prime-agent-session-<session-file-stem>.html` against the worker process cwd; `outputPath` is used verbatim (absolute or relative to that cwd). |
| `export_jsonl` | `activeSessionId` | `id`, `outputPath` | Export the session JSONL (the current branch re-chained linearly); the reply is `{ path }` only. A relative `outputPath` resolves against the session cwd; omitted it writes `session-<timestamp>.jsonl` there. |
| `set_session_entry_label` | `activeSessionId`, `entryId` | `id`, `label` | Set or clear the label of a tree entry. |
| `get_last_assistant_text` | `activeSessionId` | `id` | Read the last assistant message text. |
| `wait_for_idle` | `activeSessionId` | `id`, `waitForRlmQuiescence`, `timeoutMs` | Wait until the session settles (idle); `waitForRlmQuiescence` and `timeoutMs` bound the wait. |
| `search_session_content` | `query` | `id`, `sessionDir` | Search saved sessions for user or assistant text containing `query` (case-insensitive). |
| `set_session_name` | `activeSessionId`, `name` | `id`, `workerToken` | Set the session name (the `rename` alias; `workerToken` optional). |
| `rename_saved_session` | `sessionPath`, `name` | `id`, `activeSessionId` | Rename a saved session file. |
| `delete_saved_session` | `sessionPath` | `id`, `activeSessionId` | Delete a saved session. |
| `mark_anthropic_warning_shown` | `activeSessionId` | `id` | Record that the client showed the Anthropic subscription warning (it does not show it again). |

### Skills, tools, context, and RLM subagents

Skill, tool, prompt, and context reads feed the client's detail panels; RLM depth and child controls manage subagent runs reported by `get_rlm_children`.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `get_commands` | `activeSessionId` | `id` | List the session's slash commands (built-in, skill, and prompt-template commands). |
| `get_resource_snapshot` | `activeSessionId` | `id` | Read the session's resolved resource snapshot (skills, prompt templates, and similar). |
| `get_system_prompt` | `activeSessionId` | `id` | Read the composed system prompt. |
| `get_tool_definition` | `activeSessionId`, `name` | `id` | Read one tool's definition by `name`. |
| `get_context_tree` | `activeSessionId` | `id` | Read the context tree (root node, branch totals, usage by model). |
| `get_semantic_edges` | `activeSessionId` | `id` | Read the semantic edges of the context graph. |
| `get_rlm_max_depth_status` | `activeSessionId` | `id` | Read the RLM subagent depth limit and current status. |
| `set_rlm_max_depth` | `activeSessionId`, `maxDepth` | `id`, `global` | Set the RLM subagent depth limit; `global` applies it to the settings. |
| `cancel_rlm_child` | `activeSessionId`, `childId` | `id` | Cancel one live RLM child run by `childId`. |
| `delete_rlm_subagent` | `activeSessionId`, `childId` | `id` | Delete one inactive RLM child by `childId`. |
| `factory_activity` | `activeSessionId`, `action` | `id`, `runId`, `specId`, `timeoutMs` | Bridge the `/factory` view to the session kernel's factory executor (`action` plus optional `runId`, `specId`, `timeoutMs`). |

### Models, thinking, and session settings

Model and thinking switches mirror the `set_model` / `set_thinking_level` contract; the remaining switches change session behavior.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `get_model_catalog` | `activeSessionId` | `id` | Read the model catalog (provider and model rows). |
| `get_available_models` | `activeSessionId` | `id` | Read the models available to the session. |
| `cycle_model` | `activeSessionId` | `id`, `direction` | Cycle the session's model (`direction`). |
| `cycle_thinking_level` | `activeSessionId` | `id` | Cycle the session's thinking level. |
| `set_service_tier` | `activeSessionId` | `id`, `serviceTier` | Set or clear the session's service tier. |
| `set_transport` | `activeSessionId`, `transport` | `id` | Set the session's provider transport. |
| `set_steering_mode` | `activeSessionId`, `mode` | `id` | Set the steering queue mode. |
| `set_follow_up_mode` | `activeSessionId`, `mode` | `id` | Set the follow-up queue mode. |
| `set_auto_compaction` | `activeSessionId`, `enabled` | `id` | Enable or disable auto compaction. |
| `set_auto_retry` | `activeSessionId`, `enabled` | `id` | Enable or disable auto retry. |
| `reload` | `activeSessionId` | `id` | Reload the session's resources and settings. |

### Queue editing, cancellations, and input pauses

Queue edits, scoped cancellations, and input pause leases complement the base prompt/queue commands.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `mutate_queued_message` | `activeSessionId`, `lane`, `index`, `expectedText`, `mutation` | `id` | Edit or remove one queued message (`lane`, `index`, `expectedText`, `mutation`). |
| `abort_and_clear_queue` | `activeSessionId` | `id` | Abort the running turn and clear the queue. |
| `abort_and_send_queued` | `activeSessionId` | `id` | Abort the running turn and deliver the queued steering/follow-up messages. |
| `abort_compaction` | `activeSessionId` | `id` | Abort a running compaction. |
| `abort_branch_summary` | `activeSessionId` | `id` | Abort a running branch summary. |
| `abort_retry` | `activeSessionId` | `id` | Abort the pending auto retry. |
| `retire_continuations` | `activeSessionId` | `id` | Pause the active goal and drop queued goal and autonomous continuations. |
| `cancel_prompt_admission` | `activeSessionId`, `admissionId` | `id`, `cancelOwned` | Cancel a pending prompt admission by `admissionId`. `cancelOwned` also drops a queued client-owned admission and aborts its running turn. The reply is `{ status }` with `cancelled`, `owned`, or `unknown` (a cancelled owned admission still answers `owned`). |
| `append_custom_message` | `activeSessionId`, `message` | `id` | Append a custom message row to the session. |
| `restore_next_turn` | `activeSessionId`, `messages` | `id` | Restore `messages` to deliver on the next turn. |
| `restore_actions` | `activeSessionId`, `snapshot` | `id` | Restore session actions from a `snapshot`. |
| `acquire_session_input_pause` | `activeSessionId`, `leaseKey` | `id` | Acquire a session input pause lease by `leaseKey`. |
| `release_session_input_pause` | `activeSessionId`, `pauseId` | `id` | Release a session input pause by `pauseId`. |

### Side questions and persistent shells

A side question runs a question against the session without a user turn; its answer streams over `side_question_event`.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `start_side_question` | `activeSessionId` | `id`, `sideQuestionId`, `question`, `previousTurns` | Start a side question (`question`, optional `sideQuestionId`, `previousTurns`). |
| `abort_side_question` | `activeSessionId` | `id`, `sideQuestionId` | Abort the running side question; `sideQuestionId` selects one run. |
| `tail_persistent_shell` | `shellId`, `lines` | `id` | Read `lines` of output from persistent shell `shellId`. |
| `kill_persistent_shell` | `shellId` | `id` | Kill persistent shell `shellId`. |
| `execute_bash_and_wait` | `activeSessionId`, `command` | `id` | Run a user bash command in the session cwd and wait for completion. |

### MCP connections

These read and manage the session's MCP connections; `get_mcp_connections` also reports the services and credentials state.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `get_mcp_connections` | `activeSessionId` | `id` | Read MCP connections, services, credentials, and diagnostics. |
| `set_mcp_static_token` | `activeSessionId`, `server`, `token` | `id` | Install a pasted static token for one MCP `server`. |
| `remove_mcp_connection` | `activeSessionId`, `server` | `id` | Remove one MCP connection (`server`): its credential and connection record. |

### Agent messaging

Messages between sessions (agents) and the control of a session's agent-message inbox.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `send_message` | `targetActiveSessionId`, `message` | `id`, `fromActiveSessionId`, `agentOrigin`, `deliveryMode` | Send a message to another session (`targetActiveSessionId`), optionally attributed to `fromActiveSessionId` (`agentOrigin`, `deliveryMode`). `fromActiveSessionId` is not authenticated: the daemon attributes the message to whichever live session the caller names (a gateway must not forward a browser-chosen sender). |
| `agent_messages_status` | — | `id`, `activeSessionId` | Read the agent-message inbox state (all live sessions, or `activeSessionId`). |
| `agent_messages_pause` | — | `id`, `activeSessionId` | Pause agent-message delivery (all live sessions, or `activeSessionId`). |
| `agent_messages_resume` | — | `id`, `activeSessionId` | Resume agent-message delivery (all live sessions, or `activeSessionId`). |
| `agent_messages_clear` | `activeSessionId` | `id` | Clear the agent-message inbox of `activeSessionId`. |

### Provider auth and entry payload

Rust-native web-protocol extensions: provider credential status, API-key writes, logout, and interactive OAuth logins run in the supervisor (credential values stay in the agent-dir `auth.json` and never cross the wire); `get_entry_payload` runs in the session worker.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `auth_providers` | — | `id` | List provider auth rows: `{ providers: [{ id, name, authType, configured, source?, label? }] }` (`authType` is `"oauth"` or `"api_key"`; no credential values). |
| `auth_set_api_key` | `provider`, `apiKey` | `id` | Store an API key credential for `provider`; reply `{ provider, configured: true }`. |
| `auth_logout` | `provider` | `id` | Remove `provider`'s stored credential; reply `{ provider, configured }` (still configured when an env key remains). |
| `auth_login_start` | `provider` | `id` | Start an interactive OAuth login for `anthropic`, `github-copilot`, `openai-codex`, or `xai`; reply `{ loginId, provider }` on the requesting connection, then `auth_login_event` frames on that connection. |
| `auth_login_submit` | `loginId`, `value` | `id` | Answer the login's pending prompt or manual-code input; reply `{ loginId, delivered }`. |
| `auth_login_cancel` | `loginId` | `id` | Cancel a running login; reply `{ loginId }`. |
| `get_entry_payload` | `activeSessionId`, `entryId` | `id` | Fetch one persisted entry's raw message: `{ entryId, message }` — the un-elided payload behind `elide_snapshot_images` (image/video data) and `elide_snapshot_thinking` (assistant thinking text), or any other message content. |

### Worker recovery and direct transport

`retry_worker` is the manual recovery trigger for a stopped or unresponsive worker; `get_direct_worker_transport` mints a ticket for a direct worker connection that bypasses the supervisor route plane.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `retry_worker` | `activeSessionId` | `id` | Reset the worker's stop/recovery flags and relaunch it; a worker owned by another `clientId` answers `Unknown active session`. |
| `get_direct_worker_transport` | `activeSessionId` | `id` | Mint a single-use direct worker transport ticket (`purpose`, `socketPath`, `socketIdentity`, `workerInstanceId`, `activeSessionId`, `grantId`, `token`, `expiresAt`) for a direct worker socket connection (announced by `direct_peer_transport`). |

### Heartbeats and owned sessions

`heartbeat_get` reads one session heartbeat; the owned-session commands manage `client_owned` sessions created with `create`.

| Command `type` | Required fields | Optional fields | Purpose |
|---|---|---|---|
| `heartbeat_get` | `activeSessionId` | `id` | Read the session's heartbeat job. |
| `complete_owned_session` | `activeSessionId` | `id` | Stop the worker of a client-owned session (the owner is matched by the envelope `clientId`); the stop is persisted, so the session does not come back on its own. |
| `promote_owned_session` | `activeSessionId` | `id` | Promote a client-owned session to resident. |

## 4. Stable outbound frame and event subset

### Top-level `DaemonOutbound` frames

| Outbound `type` | Key fields | Meaning |
|---|---|---|
| `daemon_hello` | `socketPath`, `protocol`, `schemaId`, `schemaRevision`, `appVersion`, `runtime`, `supervisorGeneration`, `supervisorPid`, `supervisorOwnerToken`, `supervisorProcessStartId`, `supervisorSocketPath`, `updateResume`, `clientId`, `serverCapabilities` | Handshake sent on socket connect. `updateResume` (`{ updateId?, complete }`) reports whether the update restore pass finished; don't queue attaches until `complete`. |
| `daemon_closing` | `reason` | Daemon is shutting down (`reason: "shutdown"`) or restarting for an update (`reason: "update"`, which also carries `payload: { updateId, resume, estSeconds, sessions }`). |
| `response` | `id`, `command`, `success`, `data`, `error`, `errorInfo` | Command reply. |
| `roster_update` | `changed`, `removed`, `resync` | Live delta for subscribed session rosters. |
| `heartbeats_changed` | — | Heartbeat or cron schedule changed; re-fetch list. |
| `model_catalog_changed` | — | Model catalog refreshed; re-fetch available models. |
| `session_snapshot_begin` | `activeSessionId`, `snapshotId`, `snapshot`, `messageCount`, `targetChunkBytes`, `purpose` | Starts a chunked snapshot: `purpose` is `"attach"`, `"replacement"`, or `"resync"`; `snapshotId` equals the attach result's `snapshotStream.id` and `snapshot` is the snapshot header (`messages: []`). |
| `session_snapshot_chunk` | `activeSessionId`, `snapshotId`, `index`, `messages` | One message chunk of an in-flight snapshot. |
| `session_snapshot_end` | `activeSessionId`, `snapshotId`, `chunkCount`, `lastEventSequence`, `lastEventCursor` | Completes a chunked snapshot and establishes the cursor. |
| `session_snapshot_failed` | `activeSessionId`, `snapshotId`, `error` | Chunked snapshot aborted; retry attach. |
| `session_resynced` | `activeSessionId`, `snapshot`, `meta` | Full `DaemonSessionSnapshot` resync after history rewrite. |
| `session_replaced` | `activeSessionId`, `state`, `messages`, `snapshotFollows`, `meta` | Session transcript replaced (for example after fork/switch). |
| `session_binding` | `previousActiveSessionId`, `activeSessionId`, `sessionId`, `sessionFile` | Worker replacement rebound `activeSessionId`; re-attach to new id. |
| `session_detached` | `activeSessionId` | Client detached from session. |
| `session_closed` | `activeSessionId`, `reason`, `meta` | Session closed. |
| `session_event` | `activeSessionId`, `event`, `meta` | Live session stream event (see inner `event.type` below). |
| `auth_login_event` | `loginId`, `provider`, `kind`, `url`?, `instructions`?, `message`?, `placeholder`?, `allowEmpty`? | One OAuth login's progress, written only to the connection that called `auth_login_start`: `kind` is `auth_url`, `prompt`, `progress`, `complete`, `error`, or `cancelled`. |
| `session_list_item` | `id`, `command`, `activeSessionId`, `session` | One saved-session row streamed before the `list_saved_sessions` response; `session` is the saved-session summary. |
| `session_list_progress` | `id`, `command`, `activeSessionId`, `loaded`, `total` | Progress counter for the streamed saved-session page. |
| `side_question_event` | `activeSessionId`, `event` | Side-question answer update: `event` is `{ id, question, answer, status }` with `status` one of `running`, `complete`, `cancelled`, `error` and an optional `errorMessage`. |

### Inner `session_event.event.type` values

Frontends render streaming chat, reasoning blocks (`content[].type == "thinking"`), `python_repl` cells, bash streams, and subagent updates from `session_event.event`:

- **Turns & messages (text + reasoning):** `agent_start`, `agent_end`, `turn_start`, `turn_end`, `message_start`, `message_update`, `message_end`, `session_action_update`.
- **Tool calls (`python_repl` and built-ins):** `tool_execution_start`, `tool_execution_update`, `tool_execution_end`. Python cell details carry `displays: [{ mime, data }]` for rich `emit()` payloads (non-internal MIME types, in emit order).
- **Interactive bash:** `bash_start`, `bash_output`, `bash_end`.
- **Compaction, retries, and refinement:** `compaction_start`, `compaction_summary_delta`, `compaction_end`, `auto_retry_start`, `auto_retry_end`, `refine_complete`, `refine_failed`.
- **Session info, service tier, and goals:** `session_info_changed` (`{ name }`), `service_tier_changed` (`{ serviceTier }`), `goal_update` (`{ goal }`).
- **RLM subagents and agent messages:** `rlm_child_update` (`{ child }`), `rlm_progress_note` (`{ message, timestamp }`), `ipython_sent_agent_message` (`{ toolCallId, message }`, emitted only when the session kernel itself sends an agent message).
- **Field notes:** `compaction_end` carries `reason`, `result`, `customInstructions`, `aborted`, `errorMessage`, `errorSeverity`, `willRetry`; `rlm_child_update.child` is the child summary and carries `parentId` when the child belongs to a parent; `session_info_changed` is `{ name }`; `service_tier_changed` is `{ serviceTier }`; `goal_update` is `{ goal }`.

### Structured error info (`errorInfo`)

A failed `response` carries `error` (human text) and sometimes `errorInfo`. Known codes:

| `code` | Extra fields | Meaning and expected reaction |
|---|---|---|
| `missing_session_cwd` | `issue` | The session's cwd is missing; ask the user for a folder. |
| `session_import_file_not_found` | `filePath` | `import_jsonl` target does not exist. |
| `session_already_active` | `sessionPath`, `activeSessionId` | That session file is already open; attach to the listed session instead. |
| `session_recovering` | `activeSessionId` | The worker is recovering; retry after it comes back. |
| `update_restarting` | — | An update restart is in progress; mutating commands are refused until the daemon comes back. |
| `supervisor_shutting_down` | — | The daemon is in its terminal stop pass; reconnect to the next daemon. |
| `command_result_uncertain` | `clientId`, `commandId` | The command reached the worker but its reply was lost; do not blindly retry a mutating command. |
| `update_prepare_refused` | `activeUpdateId` | Another update prepare transaction is active. |
| `model_provider_unauthenticated` | `provider` | `set_model` picked a provider with no credential; run the provider's login and retry. |
| `worker_overloaded` | — | The worker hit its in-flight bound and never saw the command; safe to retry. |

Unknown codes fall back to the `error` text.

## 5. Replay cursors and reconnect contract

Every `session_event` carries `meta: DaemonEventMeta`:

- `id`: unique event id
- `protocol`: `{ "name": "prime-agent.daemon", "version": 7 }`
- `activeSessionId`, `sequence` (`u64`), `cursor`: `{ "generation": string, "sequence": u64 }` (`DaemonEventCursor`)
- `emittedAt`: RFC 3339 timestamp
- `replayed`: `true` when emitted from the replay buffer

### Reconnect flow

1. Track the latest `meta.cursor` (`generation`, `sequence`) per attached `activeSessionId` (also initialized from `DaemonSessionSnapshot.lastEventCursor` or `session_snapshot_end.lastEventCursor`).
2. On reconnect, send `attach` with `resumeCursor: { "activeSessionId": "...", "generation": "...", "sequence": 42 }` (`DaemonResumeCursor`).
3. Inspect the attach result's `data.replay` (`DaemonReplayInfo`: `status` is `"complete"`, `"partial"`, or `"unavailable"`, plus `fromSequence`, `toSequence`, `fromCursor`, `toCursor`, `reason`):
   - `"complete"`: keep local transcript state and apply incoming `replayed: true` events in sequence order.
   - `"partial"` or `"unavailable"`: replace local state from `data.snapshot` (or wait for `session_snapshot_begin` through `session_snapshot_end` when `data.snapshotStream` is present).
4. If `session_binding` arrives, update `activeSessionId` from `previousActiveSessionId` to `activeSessionId` and re-attach.

## 6. Compatibility and versioning rules

- Clients must ignore unknown JSON fields and unknown `session_event.event.type` values.
- Additive commands, events, and optional fields keep `DAEMON_PROTOCOL_VERSION = 7` and bump `DAEMON_SCHEMA_REVISION` and `DAEMON_SCHEMA_ID`.
- Removing or changing the semantics of any field in this contract requires bumping `DAEMON_PROTOCOL_VERSION`.
