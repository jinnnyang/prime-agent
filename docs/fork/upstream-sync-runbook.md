# Upstream sync runbook (manual)

How to move the capability branches onto a newer `upstream-main` without losing fork behavior. This is the human counterpart to the weekly automation described in the [README](README.md#weekly-automatic-rebase): the automation covers clean linear replays; a conflict, a semantic collision, or a red gate lands here.

## 1. Pin the target

- Confirm the real upstream tip before touching anything: `gh api repos/PrimeIntellect-ai/prime-agent/commits/main --jq .sha` (or `git ls-remote https://github.com/PrimeIntellect-ai/prime-agent.git refs/heads/main`). A truncated local fetch once made an old commit look like the tip.
- Record the old upstream tip (`git rev-parse upstream-main`); it is the `--onto` base and the low end of the `range-diff` range.
- Put worktrees under `~` (e.g. `~/wt-pa-rb`) and logs under `~/.cache/pa-gate/`; `/tmp` is periodically wiped.
- Export the annotation checker (fetch first so the tracking ref is current): `git fetch origin && git show origin/refactor/plan-docs:scripts/fork/check_branch_annotations.py > ~/.cache/pa-gate/check_annot.py`.
- GitHub SSH occasionally times out; wrap commands with `GIT_SSH_COMMAND='ssh -o ConnectTimeout=20'`.

## 2. Rebase the branches

- `git worktree add ~/wt-pa-rb --detach <new_tip>`; per active branch `git checkout -b rb-<slug> fork/<slug>` then `git rebase <new_tip>`.
- Keep feature branches linear and one logical commit per capability. Fold later corrections into the commit that introduced them: `git commit --fixup=<sha>` then `GIT_SEQUENCE_EDITOR=true git rebase -i --autosquash <new_tip>`.
- Resolution rules: hold the fork semantics (never trade a fork behavior for an upstream test assertion), keep both sides' edits, keep `@fork-change` markers covering every changed Rust hunk.
- When upstream restructured the code the branch edited (e.g. an array plus a match fn collapsed into a macro), take the upstream shape as the single source and re-express the branch's additions inside it; do not resurrect the deleted shape.
- Leave the primary checkout alone — it may hold an active dev branch (e.g. `web-protocol`); all rebase work happens in the worktree.
- Per conflict, `cargo check -p <crate>` is a fast smoke — it does not compile test targets.

## 3. Semantic audit (the step text merges do not give you)

Conflicts mean "text collided". The dangerous failures are silent auto-merges.

- Per branch: `git range-diff <old_upstream_tip>..fork/<slug> <new_tip>..rb-<slug>` and read the interdiff.
- Spawn read-only audit subagents, one per risk cluster (e.g. one for a heavily conflicted file, one for a conflict branch), to compare old and new hunks byte for byte: no branch-authored line vanished, no upstream change overwritten, and the surrounding test files, comments, and macro const lists still agree.
- Real catches from the 2027-01 round: an upstream test asserted `Unknown` for command types the fork registers (`Invalid`), contradicting the branch's own test; a duplicated wire fixture; a stale comment left by an upstream macro consolidation. None of these showed as a conflict.

## 4. Gates per branch

- `cargo fmt --all --check`.
- `cargo clippy --workspace --all-targets -- -D warnings` — compiles test targets; catches test-only `E0063` and `unused_mut` that `cargo check` misses.
- Tests: `cargo test -p pa-cli -p pa-core -p pa-daemon -p pa-telemetry --lib --no-fail-fast` and every integration test the diff touches (e.g. `cargo test -p pa-daemon --test command_breadth`). Without `--no-fail-fast`, cargo stops at the first failing binary; `--lib` alone once hid a broken integration test.
- Checker: `python3 ~/.cache/pa-gate/check_annot.py --base <new_tip> --branch <slug>`. It reads the committed tree only — rerun after every amend.
- Local failures: run a baseline on a clean `<new_tip>` before calling anything flaky, and re-quantify each round instead of trusting an old label (the `socket_close_reports_daemon_closing_reason` test was 50% broken on clean upstream: `EINVAL` from `UnixStream::set_read_timeout`).
- Known macOS-only failures: `supervisor::*` / `supervisor_roster*` (17-18; long AF_UNIX temp paths, real worker subprocesses), the socket_close test above, and singleton flakes (`model_catalog::reload_updates_live_rlm_find_models_registry`, `kernel::manager::requests::detach_tests::a_stale_retirement_never_touches_the_replacement_cell`, `session_custom::tests::reload_parks_the_engine_reload_off_the_runtime`).
- Baseline clippy exception (2027-01-02): upstream `2a0963719` fails `cargo clippy --workspace --all-targets -- -D warnings` on an unused import in `crates/pa-perf/src/bench/runner/scenarios.rs` (`IDLE_WINDOW`, from `#4774`). Run `cargo clippy --workspace --exclude pa-perf --all-targets -- -D warnings` and a separate `cargo clippy -p pa-perf --all-targets -- -D warnings` to isolate it.
- `#[cfg(windows)]` tests never compile on macOS: a signature change can leave a Windows-only test with E0061 for weeks (`fork-release` `installer/tests.rs`). After changing a signature, grep its `#[cfg(windows)]` call sites. `cargo check --target x86_64-pc-windows-gnu` dies in `cc-rs` on this Mac (no `x86_64-w64-mingw32-gcc`).

## 5. Push

- `GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND='ssh -o ConnectTimeout=20' git push --force-with-lease=<name>:<old_sha> origin <local>:refs/heads/<name>`
  - Push through the `origin` remote; a raw URL leaves `origin/*` tracking refs stale.
  - Name the local source explicitly (`rb-<slug>`; preserve-session-history's is `rb-preserve`); a bare `<name>:<name>` resolves to the main repo's stale local branch.
  - `<old_sha>` comes from a fresh `gh api repos/jinnnyang/prime-agent/branches` read, not from memory.
- Verify the remote: `gh api repos/jinnnyang/prime-agent/branches --paginate --jq '.[] | "\(.name) \(.commit.sha)"'`.
- If the main checkout holds a rebased branch (e.g. `web-protocol`), refresh it afterwards: `git fetch origin && git reset --hard origin/<branch>` (clean tree first).

## 6. Record and clean up

- Update `docs/fork/rebuild-main-plan.md`: tips table plus a dated rebase note (conflicts, non-textual fixes, known failures).
- Save the session memory, then `git worktree remove <path>`; keep `rb-*` refs and `~/.cache/pa-gate/` logs for forensics.

## Pitfalls (learned the hard way)

- bash `continue` outside a loop prints an error and falls through; gate scripts must check each step explicitly instead of "skipping".
- A branch checked out in another worktree makes `git checkout` fail; record `CHECKOUT_FAIL` and skip that branch instead of running the previous branch's tree under the new name.
- `cmd | tail` hides the exit status (`$?` is `tail`'s).
- macOS ships no `timeout(1)`.
- `git fetch <url> '+refs/heads/*:refs/remotes/fork/*'` needs the `+` to update non-fast-forward refs.
- The annotation checker reads `git diff <base>..HEAD`; uncommitted edits do not count.
- Do not edit a test string to make the checker's hunk alignment pass (an earlier round renamed an `.expect(...)` message); add or move a marker at the hunk instead.
