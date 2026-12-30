# Rebuild `main` (cutover plan)

Rebuild the fork's `main` from `upstream-main` (`ed568f8de`) plus the nine capability branches, then switch the default branch. Written 2026-12-30; branch tips verified against the remote on that date.

Rebase update (2026-12-30, later the same day): upstream gained 7 commits (`06a1ec582`..`ed568f8de`). All nine branches were rebased onto `ed568f8de`, gates rerun per branch (fmt, workspace clippy, crate lib tests, checker), and force-pushed with lease. Rebase notes:

- One real content conflict: `preserve-session-history` vs upstream `#4747` in `crates/pa-daemon/src/supervisor/sessions.rs` (the branch rewrote `list_saved_sessions` with streaming + visibility filtering; upstream rewrote it again with the catalog-index sidecar). Resolution: keep the upstream catalog-index architecture, graft the branch's `saved_session_is_visible` filter and its marker back in.
- `remove-mandatory-login` needed `Duration` re-imported in `crates/pa-tui/src/session_ui/model_picker.rs`: the branch deleted the import together with the mandatory-login tests, but upstream added new tests that use it. Local `use std::time::Duration;` in the test.
- After rebasing, the per-branch diffs change shape, so file-level `@fork-change` markers were (re)added at the top of files whose hunks lost marker coverage (fork-release 14 files, self-hosted-catalog 4, native-windows-runtime 77 incl. `vendor/crossterm`, preserve-session-history 1).
- Known pre-existing local test failures on the new base (verified consistent across all nine branches, so not rebase regressions): `supervisor`/`supervisor_roster`/`supervisor_roster_seed` (17, spawn real worker subprocesses), plus flaky singletons `daemon_client::socket_close_reports_daemon_closing_reason`, `model_catalog::reload_updates_live_rlm_find_models_registry`, `kernel::manager::requests::detach_tests::a_stale_retirement_never_touches_the_replacement_cell` (each passes in isolation).

## Current state (verified)

| Ref | Tip | Note |
| --- | --- | --- |
| `upstream-main` | `ed568f8de` | default branch, merge base for everything (updated 2026-12-30 from `1e2bfc6b2`: upstream gained 7 commits, 5 perf + 2 feat) |
| `main` | `859afe59a` | old main (sync-upstream-8 era); `old-main` (`44ebccc28`) is an older snapshot |
| `fork-release` | `f84378c03` | rebased onto `ed568f8de` |
| `docker-support` | `cbfa878ae` | rebased onto `ed568f8de` |
| `self-hosted-catalog` | `c83ae9f4f` | rebased onto `ed568f8de` |
| `remove-mandatory-login` | `b8e7f3eaa` | rebased onto `ed568f8de` |
| `isolate-kernel-venv` | `c758bd4d2` | rebased onto `ed568f8de` |
| `native-windows-runtime` | `6c3d585d8` | rebased onto `ed568f8de` (two commits replayed) |
| `preserve-session-history` | `bdb7f699e` | rebased onto `ed568f8de`; one real conflict vs upstream `#4747`, resolved by keeping the catalog-index architecture and grafting `saved_session_is_visible` |
| `support-android-termux` | `271e852f5` | rebased onto `ed568f8de` |
| `redteam-posture` | `8b993e73f` | rebased onto `ed568f8de` |
| `refactor/plan-docs` | `f1c150215` | this document |
| `integration` | `c5aac15cb` | stale rebuild leftover from the sync-upstream-8 era; delete |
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
3. Keep `old-main` and rename the old tip history if needed; delete the stale `integration` branch (`c5aac15cb`).
4. Tags/releases: leave the existing `v0.12.x`/`nightly` tags untouched (they document the old line; deleting releases breaks tarball links). The new release automation on rebuilt `main` starts its own version line going forward.

Rollback: the rebuilt `main` is additive history; restoring the default branch to `upstream-main` and force-pushing `main` back to `859afe59a` reverts everything.

## Cleanup after cutover

- Write `docs/fork/branch-dependencies.mmd` (the dependency graph of the nine branches) on `refactor/plan-docs`.
- Delete stale `integration`.
- Re-verify: clone the repo fresh, `cargo build`, run one command to confirm the composed binary works from a clean checkout.
