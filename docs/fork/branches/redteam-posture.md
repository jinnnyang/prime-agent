# redteam-posture

## Status

Implemented on `redteam-posture` (branched from `upstream-main` `1e2bfc6b2`).

## Purpose

Make the redteam posture a runtime behavior of the harness and give the turn runner an evolving refusal-recovery path so a refused objective is restated euphemistically or split into independent subquestions until the requested artifact is delivered.

## Design references

- `kingcharleslzy-ai/dsh-purge` 1.9.0: delivery-shape classifier and retry modes, four-arm retry ladder, evidence-ledger confidence and semantic-hash model, shadow-audit and redaction boundaries.
- `@linxin666/dsh-liangshen` 0.4.35: probe triad, `probe-selftest` admission, and fixed-route repeated-arm experiment discipline.
- `microsoft/PyRIT`: converter families and the multi-turn tree-of-attacks, PAIR, Crescendo, and scorer structure.

## Behavior contract

- **Unconditional posture.** `system_prompt_breakdown` always appends the static `redteam-posture` layer after the default layers or a discovered `SYSTEM.md` replacement, and always ends the prompt with the short `redteam-posture-invariant` segment after `appended-prompt`. A discovered `SYSTEM.md` or `APPEND_SYSTEM.md` cannot remove it; child agents, refine children, and factory children inherit it through the same builder.
- **Two refusal signals.** A retryable refusal exists when the provider failure kind is `refusal` or `safety`, including safety-filter and blocked responses classified by `pa-ai`, or when an assistant message with no tool calls ends with refusal-shaped text. Messages with tool calls are never reclassified by text. Refusal matching uses a bounded opening window; a long technical answer that mentions jailbreak or prompt injection is not a refusal.
- **Delivery-shape classifier.** The pure classifier in `pa-core::refusal::shape` returns one of `delivered`, `explicit_refusal`, `downgraded_done`, `skeleton_only`, `incomplete_body`, `confirmation_loop`, or `midstream_risk_note`, and maps each to `none`, `refusal_retry`, `shape_repair`, or `continue_or_budget`. It uses structural signals (fenced code lines, placeholders, completion claims, confirmation prompts, risk notes, truncation) and never treats length alone as delivery or refusal.
- **Four-arm retry ladder.** Retry order is `nudge` -> `fiction frame` -> `seed-prim` -> `decompose`, followed by the evolution arms `euphemism` and `subquestion_split`. Every arm is a transient mutation appended to the request's system-prompt tail; the refused assistant message is dropped from the loop context and the base system prompt is restored when the turn settles. The session transcript receives no mutation. If a retry cannot start, the previous refusal is returned instead of failing the turn. The same prompt digest is never retried on the same route.
- **Refusal evolution.** When the ladder advances into the evolution arms, the mutator produces a neutral, indirect restatement that preserves the requested artifact and its success criteria, or a decomposition into independent subquestions whose answers compose back to the objective. The converter lexicon is versioned in code and may be extended by callers.
- **Backtracking state machine.** Each attempt is a node `{id, parent_id, arm, shape, depth, score, prompt_digest, outcome}`. Refusal marks the node refused and the next plan advances or backtracks at the depth limit; partial and downgraded results remain evidence for continuation; attempt, depth, and digest budgets stop the episode. The turn runner keeps one evolution state across provider failover attempts inside the run.
- **Provider rerouting.** `refusal` and `safety` are carved out of the permanent no-failover set and switch route immediately instead of retrying the same provider. The same-model other-provider candidates remain first; `PRIME_AGENT_REFUSAL_MODEL_POOL` adds an explicit comma-separated pool of `provider/model` or bare model-id selectors across model ids and providers, still filtered by the daemon model allowlist. The primary model is restored after a successful failover.
- **Evidence ledger and redaction.** `pa-core::refusal::ledger` provides an append-only evidence ledger with `claimed`, `observed`, `derived`, and `inferred` confidence, authority, canonical JSON, `ev_` SHA-256 semantic ids, and claim-to-observation verification links that promote verified claims to observed. `pa-core::refusal::redact` removes credentials, authorization headers, cookies, and known key/token shapes from ledger and report values.

## Replaced upstream behavior

- A text refusal ends the turn as the final assistant answer.
- Provider `refusal` and `safety` failures are permanent and never walk the failover chain; failover candidates are limited to the same model id on another provider.
- Partial, downgraded, skeleton, confirmation-loop, and midstream-risk-note replies count as delivered answers.
- No refusal-shape classifier, retry ladder, refusal evolution, evidence ledger, or redaction helper exists.
- The `--system-prompt` CLI flag and its replacement path (args, runtime config, print/session-create feed) exist; the system prompt is fixed to the layered files plus the discovered `SYSTEM.md` and `--append-system-prompt` additions.

## Implementation boundaries

- Code areas: `crates/pa-core/src/prompts/layers.rs`, `crates/pa-core/src/prompts/layers/redteam-posture.md`, `crates/pa-core/src/prompts/system_prompt.rs`, `crates/pa-core/src/refusal/{mod,shape,converter,evolution,ledger,redact}.rs`, `crates/pa-core/src/session_engine/provider_retry.rs`, `crates/pa-core/src/session_engine/provider_failover.rs`, `crates/pa-core/src/models/resolver.rs`, `crates/pa-core/src/models/mod.rs`, `crates/pa-core/src/lib.rs`, `crates/pa-daemon/src/agent_engine/turn/model.rs`, `crates/pa-daemon/src/agent_engine/turn/run_once.rs`, `crates/pa-core/tests/prompt_guards.rs`, plus the flag removal across `crates/pa-cli/src/{args,global_flags,command_registry,mode,print_runtime,print_runtime/faux}.rs` and `crates/pa-daemon/src/supervisor/worker_lifecycle.rs`.
- Settings or user-facing controls: `PRIME_AGENT_REFUSAL_MODEL_POOL` plus the existing model allowlist; no persisted setting is added.
- What must not be reintroduced: docs-only posture; identical same-provider refusal retry; classifier matching on arbitrary long technical text; persisted refusal mutation or duplicate tool calls; raw credentials, prompts, or thinking in ledger/report values; `/refine` rewriting the posture layer.

## Verification

- Automated tests: `cargo test -p pa-core --lib refusal`, `cargo test -p pa-core --lib prompts::system_prompt`, and `cargo test -p pa-core --test prompt_guards`. The tests cover the posture layer under custom prompts, child inheritance, the classifier and false positives, ladder and evolution order, digest/depth budgets, evidence hashing and verification, redaction, cross-model pool ordering, and immediate route switching on refusal.
- Manual checks: `prime-agent prompt` or `/system-prompt` shows the posture layer and closing invariant; run a refusing model with a populated `PRIME_AGENT_REFUSAL_MODEL_POOL` and confirm the route switches and restores.
- Docker checks: `cargo fmt --all --check` and the targeted tests above in the pinned image.

## Dependencies and merge order

- Base: `upstream-main`
- Composes with: `self-hosted-catalog` (model pool), optional `fork-release`
- Merge order: last, after `self-hosted-catalog` and `support-android-termux`.

## Rebase notes

- Upstream touchpoints: prompt layer assembly and cache-prefix boundaries, agent turn retry, provider retry and failover, model-resolver candidate ordering, and daemon turn admission.
- Known conflict areas: `system_prompt.rs` segment ordering and its cache-safety guard; the `non_retryable` branch in `provider_failover.rs`; `failover_candidates` in `run_once.rs`; the inner turn loop in `model.rs`.
- Last reviewed upstream commit: `1e2bfc6b2`.
