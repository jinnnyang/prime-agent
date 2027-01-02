# Rebuild `main` (cutover plan)

Rebuild the fork's `main` from `upstream-main` (`ed568f8de`) plus the nine capability branches, then switch the default branch. Written 2026-12-30; branch tips verified against the remote on that date.

Rebase update (2026-12-30, later the same day): upstream gained 7 commits (`06a1ec582`..`ed568f8de`). All nine branches were rebased onto `ed568f8de`, gates rerun per branch (fmt, workspace clippy, crate lib tests, checker), and force-pushed with lease. Rebase notes:

- One real content conflict: `preserve-session-history` vs upstream `#4747` in `crates/pa-daemon/src/supervisor/sessions.rs` (the branch rewrote `list_saved_sessions` with streaming + visibility filtering; upstream rewrote it again with the catalog-index sidecar). Resolution: keep the upstream catalog-index architecture, graft the branch's `saved_session_is_visible` filter and its marker back in.
- `remove-mandatory-login` needed `Duration` re-imported in `crates/pa-tui/src/session_ui/model_picker.rs`: the branch deleted the import together with the mandatory-login tests, but upstream added new tests that use it. Local `use std::time::Duration;` in the test.
- After rebasing, the per-branch diffs change shape, so file-level `@fork-change` markers were (re)added at the top of files whose hunks lost marker coverage (fork-release 14 files, self-hosted-catalog 4, native-windows-runtime 77 incl. `vendor/crossterm`, preserve-session-history 1).
- Known pre-existing local test failures on the new base (verified consistent across all nine branches, so not rebase regressions): `supervisor`/`supervisor_roster`/`supervisor_roster_seed` (17, spawn real worker subprocesses), plus flaky singletons `daemon_client::socket_close_reports_daemon_closing_reason`, `model_catalog::reload_updates_live_rlm_find_models_registry`, `kernel::manager::requests::detach_tests::a_stale_retirement_never_touches_the_replacement_cell` (each passes in isolation).

Rebase update (2027-01-01): upstream gained 9 commits (`40033cd5f`..`f6c49cf45`). All nine branches were rebased onto `f6c49cf45`, gates rerun per branch (fmt, workspace clippy, crate lib tests, checker), and force-pushed with lease. `web-protocol` (not in the rebuild set) was rebased and pushed too. Rebase notes:

- `web-protocol` vs upstream `#4763` (`command_type_names!` macro consolidation) conflicted in `crates/pa-daemon/src/protocol.rs`: the branch's new commands were merged into the macro list and `factory_activity`/`worker_idle_passivation` appended to `KNOWN_COMMAND_TYPES` through the macro const.
- Review caught a non-textual clash left by the auto-merge: upstream `#4763` added a loop to `unknown_type_keeps_the_ts_error_string` asserting malformed `factory_activity`/`worker_idle_passivation` report `Unknown`, contradicting the branch semantic (they are registered and report `Invalid`). The loop was removed (the branch's `malformed_factory_activity_and_idle_passivation_are_invalid` covers it), the duplicated `worker_idle_passivation` fixture dropped, and the stale `protocol.rs` comment fixed. `cargo test -p pa-daemon --test command_breadth` passes 3/3.
- `preserve-session-history` conflict in `crates/pa-daemon/src/acp/sessions.rs` (branch busy refusal + upstream `.to_string()`) and `crates/pa-daemon/src/session_store/tests.rs` (both sides' new tests kept). Its test `a_saved_session_listing_hides_unnamed_empty_sessions` was missing the `include_passive_children` / `root_session_file` fields since an earlier rebase (the lib-test build failed); filled in.
- `remove-mandatory-login` conflict in `crates/pa-tui/src/session_ui/model_picker.rs`: branch deletion of `apply_prime_inference_default_model` + added `fetch_models_for_provider` kept, upstream `sync_context_window` grafted back.
- `native-windows-runtime` clippy failure on non-Windows: two `unused_mut` (`system_prompt.rs`, `tests/prompt_guards.rs`; the `mut` is only used under `#[cfg(windows)]`) got `#[cfg_attr(not(windows), allow(unused_mut))]`.
- Known pre-existing local test failures on the new base: same classes as before (`supervisor`/`supervisor_roster*` environment failures; the macOS-only flake `socket_close_reports_daemon_closing_reason` reproduced on clean `f6c49cf45` 20/40 — `EINVAL` from `UnixStream::set_read_timeout`, not a rebase regression; plus `model_catalog` / `detach_tests` / `session_custom` singletons).

Rebase update (2027-01-02): upstream gained 13 commits (`f6c49cf45`..`2a0963719`, mostly module splits, inline-test extraction, and helper unification). All ten branches were rebased onto `2a0963719` and force-pushed with lease. Rebase notes:

- Five branches replayed clean (`docker-support`, `self-hosted-catalog`, `remove-mandatory-login`, `isolate-kernel-venv`, `support-android-termux`). Five conflicted because upstream split the modules they touched: `web-protocol` (`worker/connection.rs` → `worker/connection/attach.rs`, `kernel/manager` → `state.rs`, `agent_engine/lifecycle.rs` → `lifecycle/commands.rs`, `worker.rs` → `worker/wiring.rs`, inline ipython tests → `tools/ipython/tests.rs`), `fork-release` (upstream extracted `installer.rs` tests vs the fork's `installer/` directory module — the fork layout and its `tests.rs` were kept; `pa-tui/input` tests → `input/tests.rs`), `native-windows-runtime` (`session_ui/prompt.rs` → `prompt/draft.rs`, `repl.py` → `repl/snapshot.py`), `preserve-session-history` (`worker.rs` → `worker/refinement.rs`, `turn.rs` → `turn/engine.rs`), `redteam-posture` (`models/resolver` / `provider_failover` tests → `tests.rs`, `supervisor/worker_lifecycle.rs` → `worker_lifecycle/launch.rs`).
- `fork-release` carried a pre-existing Windows-only compile error (`installer/tests.rs`: `the_power_shell_leg_runs_a_script_the_funnel_wrote` called the old 3-arg `installer_child`); fixed to match its sibling test (4 args + `.expect`). The Windows target check cannot run on this Mac (no `x86_64-w64-mingw32-gcc` for `cc-rs`).
- Upstream `2a0963719` itself fails `cargo clippy --workspace --all-targets -- -D warnings` on an unused import in `crates/pa-perf/src/bench/runner/scenarios.rs` (`IDLE_WINDOW`, from upstream `#4774`); the gate ran `--exclude pa-perf` plus a separate `pa-perf` clippy (same single error on every branch).
- Audit fixes folded in: `preserve-session-history` marker `symbols=` → `drive_engine_events` and branch doc paths; `native-windows-runtime` dropped a stray `prompt.rs` marker left by conflict resolution.
- Same local test failure classes as before; four one-off failures in the full-suite runs (`skill_probe_*` ×2 on `isolate-kernel-venv`, `kill_cancels_a_mid_provider_wait_turn_and_surfaces_the_aborted_row` on `remove-mandatory-login`, `the_create_config_key_override_never_store_swaps` on `support-android-termux`) all pass in isolation.

Cutover (2027-01-02, later the same day): `main` was rebuilt and pushed; the default-branch flip is pending (see below). The rebuild cherry-picked the capability branches in the merge order above onto `2a0963719` — all except `redteam-posture` — producing a linear `upstream + 14 commits` tip (`5d687d11b3`):

- Merged: preserve-session-history, isolate-kernel-venv, native-windows-runtime (2 commits), support-android-termux, remove-mandatory-login, self-hosted-catalog, docker-support, fork-release, web-protocol (5 commits). AGENTS.md branch-rule sections unioned; the fork-release x docker-support conflicts (ci.yml verify steps, Makefile `.PHONY`/docker-gates, `installer_platform_map.rs` test blocks, `install-rust.sh` ownership marker) were combined on both sides.
- **Redteam policy change:** `redteam-posture` no longer merges into `main` at all. It keeps following `upstream-main` per rebase round and is built locally only (binaries are produced from local builds, never published from the fork repo). The weekly automation, once built, must exclude it from the rebuild set.
- Gates on the rebuilt `main`: fmt clean; workspace clippy clean (`--exclude pa-perf`, upstream `#4774` baseline); annotation check (relaxed-slug variant accepting the nine capability slugs) clean — 358 markers cover 657 changed Rust hunks; `cargo test --workspace --no-fail-fast` 7033 passed / 64 failed. The 64 failures match the bare-upstream baseline on this Mac (spawn-real-worker supervisor/daemon e2e classes; live e2e reading the stale machine kernel-venv rlm) except: `skill_probe_*` x2 (load flakes, pass isolated) and three branch-inherited failures that fail identically on their owning branches — `a_saved_session_listing_hides_unnamed_empty_sessions` (preserve) and `fresh_home_runs_the_full_sign_in_flow_to_completion` / `esc_on_the_welcome_block_leaves_onboarding_open_for_the_next_launch` (remove-login's provider-first onboarding vs its own and upstream's TUI e2e). Zero merge-introduced failures; the three are branch debt to fix on `main` as follow-ups.
- Function smokes: docker launcher contract 12/12; `cargo build --release --workspace` 12m41s; catalog bundling works. Two packaging steps cannot run on this Mac: `test_catalog_assets.py` invokes `gcc -Wl,--build-id` (GNU-ld only flag; upstream CI is Linux), and `assemble_artifacts.py` needs `cargo-about` (installed by the CI action).
- Destructive steps: `main` pushed as a new branch (the remote had no `main`; old tip `859afe59a` is kept locally as `pre-cutover-main` for rollback). Default-branch flip `upstream-main` → `main` done by the owner in the GitHub web UI (the local `gh` token is the `mistfolio` account without admin on `jinnnyang/prime-agent`, so it could not PATCH).
- Cleanup: the remote now holds only `main`, `redteam-posture`, `refactor/plan-docs`, `upstream-main`; local branches are the same set plus `pre-cutover-main`. The stale local capability branches and all `rb-*` copies were deleted.

## Current state (verified)

Branch tips below were the pre-cutover values of 2027-01-02; the capability branches were deleted after the cutover (their content lives on `main` as the cherry-picked commits above).

| Ref | Tip | Note |
| --- | --- | --- |
| `upstream-main` | `2a0963719` | upstream mirror and rebase base; the default branch is `main` since 2027-01-02 |
| `main` | `5d687d11b3` | rebuilt 2027-01-02: upstream + the nine non-redteam capabilities incl. web-protocol (linear, no merge commits); `pre-cutover-main` keeps `859afe59a` |
| `fork-release` | `1dad259e6c` | rebased onto `2a0963719`; kept fork `installer/` directory module (upstream split `installer.rs` tests) |
| `docker-support` | `cbe691d9a1` | rebased onto `2a0963719` |
| `self-hosted-catalog` | `6ef7d4da09` | rebased onto `2a0963719` |
| `remove-mandatory-login` | `8489330942` | rebased onto `2a0963719` |
| `isolate-kernel-venv` | `f521e55762` | rebased onto `2a0963719` |
| `native-windows-runtime` | `90c9e675f4` | rebased onto `2a0963719` (two commits replayed; marker fix in commit 2) |
| `preserve-session-history` | `3d31647aac` | rebased onto `2a0963719`; conflict resolutions in `worker/refinement.rs` and `worker/turn/engine.rs` |
| `support-android-termux` | `a3bd93b161` | rebased onto `2a0963719` |
| `redteam-posture` | `d625490d8a` | rebased onto `2a0963719`; tests moved into `tests.rs`, conflict in `worker_lifecycle/launch.rs` |
| `refactor/plan-docs` | `9c4bef4849` + this update | this document |
| `integration` | (deleted) | stale sync-upstream-8 rebuild leftover at `c5aac15cb`, deleted |
| releases/tags | `nightly`, `v0.12.0`-`v0.12.4`, `v0.12.5-beta.*` | owned by the old fork-release automation, all pointing into old main history |

## Merge order

Each capability branch is a single squashed commit (native-windows-runtime: two) based on `1e2bfc6b2`. Merge them one at a time into a fresh `main` starting at `1e2bfc6b2`, smallest/most foundational first:

1. `preserve-session-history` (21 files)
2. `isolate-kernel-venv` (12)
3. `native-windows-runtime` (106)
4. `support-android-termux` (5)
5. `remove-mandatory-login` (12)
6. `self-hosted-catalog` (8)
7. `docker-support` (14)
8. `fork-release` (35)
9. `redteam-posture` (41)

Rationale: runtime/platform branches land before installer and release automation; the redteam posture touches the prompt layer that `fork-release` also touches, so it merges last against the most complete tree. A dry-run simulation (`git merge-tree --write-tree` chain, 2026-12-30) produced exactly nine conflicted files across four merge steps:

| Step | Conflicted files |
| --- | --- |
| 2 isolate-kernel-venv | `AGENTS.md` |
| 4 support-android-termux | `AGENTS.md` |
| 5 remove-mandatory-login | `AGENTS.md` |
| 8 fork-release | `.github/workflows/ci.yml`, `Makefile`, `crates/pa-cli/tests/installer_platform_map.rs`, `install-rust.sh` |
| 9 redteam-posture | `crates/pa-core/src/prompts/layers.rs`, `crates/pa-core/src/prompts/system_prompt.rs`, `crates/pa-core/tests/prompt_guards.rs` |

All nine are text/policy conflicts (rule lists, README/Makefile wiring, prompt-layer co-edits). Resolution rules: keep both sides' `@fork-change` markers, union the AGENTS.md rule sections, union the Makefile/CI wiring of both features, and in the prompt layer keep the redteam posture as the single source of truth (it owns that layer; `fork-release`'s changes there are the `--system-prompt` removal, which the posture branch already contains).

## Per-step gate (run after every merge)

1. Resolve conflicts (rules above).
2. `cargo fmt --all` then `cargo fmt --all --check`.
3. `cargo clippy --workspace --all-targets -- -D warnings`.
4. `cargo test -p <crates the branch touched>`.
5. `python3 scripts/fork/check_branch_annotations.py --branch <branch-just-merged> --base 1e2bfc6b2` — every merged branch's markers must still cover their hunks on the composed tree.

## Final verification (after merge 9)

- `cargo test --workspace`. Known pre-existing local failures (also present on bare `1e2bfc6b2`, spawn real worker subprocesses): `supervisor::*` (7), `supervisor_roster`/`model_catalog` (8), `model_catalog::reload_updates` (flaky, passes isolated). No new failures allowed.
- `python3 scripts/fork/check_branch_annotations.py --branch redteam-posture` style check per capability against the composed tree.
- Function smokes: `target/debug/prime-agent eval --smoke --repeats 1` (redteam), `scripts/docker/test_docker_launcher.py` (docker), installer dry-run (fork-release), catalog self-check (self-hosted-catalog).
- `cargo build --release` once for the installer smoke.

## Destructive steps (need explicit go)

1. Record the old `main` tip `859afe59a` in this document (rollback anchor), then push the rebuilt branch as `main` with `--force-with-lease=main:859afe59a`.
2. Flip the GitHub default branch `upstream-main` -> `main` (`gh repo edit --default-branch main`).
3. Keep `old-main` and rename the old tip history if needed. (The stale `integration` branch was already deleted.)
4. Tags/releases: leave the existing `v0.12.x`/`nightly` tags untouched (they document the old line; deleting releases breaks tarball links). The new release automation on rebuilt `main` starts its own version line going forward.

Rollback: the rebuilt `main` is additive history; restoring the default branch to `upstream-main` and force-pushing `main` back to `859afe59a` reverts everything.

## Cleanup after cutover

- Write `docs/fork/branch-dependencies.mmd` (the dependency graph of the nine branches) on `refactor/plan-docs`.
- Re-verify: clone the repo fresh, `cargo build`, run one command to confirm the composed binary works from a clean checkout.
