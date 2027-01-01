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

## Current state (verified)

| Ref | Tip | Note |
| --- | --- | --- |
| `upstream-main` | `f6c49cf45` | default branch, merge base for everything (updated 2027-01-01 from `ed568f8de`: upstream gained 9 commits) |
| `main` | `859afe59a` | old main (sync-upstream-8 era); `old-main` (`44ebccc28`) is an older snapshot |
| `fork-release` | `63792689be` | rebased onto `f6c49cf45` |
| `docker-support` | `8007adf524` | rebased onto `f6c49cf45` |
| `self-hosted-catalog` | `8203e33eb7` | rebased onto `f6c49cf45` |
| `remove-mandatory-login` | `1339e0a68e` | rebased onto `f6c49cf45` (conflict in `model_picker.rs`, `sync_context_window` grafted back) |
| `isolate-kernel-venv` | `86dd53ed8d` | rebased onto `f6c49cf45` |
| `native-windows-runtime` | `6a35842b49` | rebased onto `f6c49cf45` (two commits replayed) |
| `preserve-session-history` | `894086f8d1` | rebased onto `f6c49cf45`; conflicts in `acp/sessions.rs` (busy refusal + upstream `.to_string()`) and `session_store/tests.rs` (both sides' tests kept) |
| `support-android-termux` | `43008df691` | rebased onto `f6c49cf45` |
| `redteam-posture` | `d1b19e5482` | rebased onto `f6c49cf45` |
| `refactor/plan-docs` | `7d0624feb2` + this update | this document |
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
