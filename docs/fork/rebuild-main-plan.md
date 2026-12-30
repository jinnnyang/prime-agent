# Rebuild `main` (cutover plan)

Rebuild the fork's `main` from `upstream-main` (`1e2bfc6b2`) plus the nine capability branches, then switch the default branch. Written 2026-12-30; branch tips verified against the remote on that date.

## Current state (verified)

| Ref | Tip | Note |
| --- | --- | --- |
| `upstream-main` | `1e2bfc6b2` | default branch, merge base for everything |
| `main` | `859afe59a` | old main (sync-upstream-8 era); `old-main` (`44ebccc28`) is an older snapshot |
| `fork-release` | `20a82b7fd` | installer/repo automation |
| `docker-support` | `16cb44139` | Docker launcher |
| `self-hosted-catalog` | `409d50f91` | model catalog |
| `remove-mandatory-login` | `ac737e30a` | login decoupling |
| `isolate-kernel-venv` | `ea54f5372` | kernel venv isolation |
| `native-windows-runtime` | `6b2ec5059` | two commits (runtime parity + pwsh tool) |
| `preserve-session-history` | `4f79da9c6` | session history |
| `support-android-termux` | `4ef8cb4e9` | Termux support |
| `redteam-posture` | `643c88c50` | refusal harness + eval scoreboard |
| `refactor/plan-docs` | `f107ad355` | this document |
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
