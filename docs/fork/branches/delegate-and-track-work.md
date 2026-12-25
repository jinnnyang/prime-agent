# delegate-and-track-work

## Status
Candidate; open issues #96 and #97, not implemented in the current history.

## Purpose
Make the agent verify subagent capability boundaries, delegate independent work, and track external asynchronous jobs with heartbeats.

## Related issues
- #96: track external async jobs with heartbeats
- #97: verify subagent capability boundaries and split independent work

## Behavior contract
- Verify a real child session's tools, visible context, return path, and duration; record the verified boundary rules in local memory.
- When a task has independent parts with clear result formats, launch parallel subagents and keep judgment and integration in the main session.
- When launching a job whose result lives outside the REPL, create a heartbeat in the same step with the exact check command, pass/fail/pending counts, reporting rule, and completion cleanup instruction.
- Document accepted heartbeat schedule syntax (for example cron fields or `@hourly`) and update the interval as progress changes; delete the heartbeat after all jobs finish.
- Do not promise to check a job unless a heartbeat or another tracked mechanism is active; a native external-job watch primitive remains a separate later decision.

## Replaced upstream behavior
- Agent waiting verbally without creating a tracked heartbeat, and doing independent work sequentially.
- No verified record of subagent boundaries or return paths in memory.

## Implementation boundaries
- Code areas: `base system prompt / prompt-layer policy notes (prompt changes must preserve layers)`, `harness memory entries for verified boundaries and workflow rules`, `existing `rlm.spawn`, `agent_message`, and heartbeat APIs and docs`
- Settings or user-facing controls: prompt guidance and memory policy; no new runtime primitive in the first change; delivery modes and cron schedule acceptance must match the harness contract
- What must not be reintroduced: a native "watch external job" API without a separate design decision; editing immutable base prompt files instead of layered prompt/notes; duplicating bash/subagent notice mechanisms

## Verification
- Automated tests: Follow #96 and #97 acceptance scenarios: record one boundary verification, split a multi-part task into parallel subagents with file fan-in, launch an external job with a heartbeat, and confirm cleanup.
- Manual checks: Run a simulated external CI job where the heartbeat checks status and deletes itself after completion; review prompt-layer output.
- Docker checks: Run Docker workspace tests for any harness prompt/state changes; real-job scenario uses the daemon environment.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: after the seven core branches; issues #96 and #97 are one cohesive orchestration-policy candidate.

## Rebase notes
- Upstream touchpoints: Prompt layers, harness memory, heartbeat and subagent docs/tools.
- Known conflict areas: No initial commits yet; derive exact behavior from #96 and #97 before branch creation.
- Last reviewed upstream commit: `1e2bfc6b2`.
