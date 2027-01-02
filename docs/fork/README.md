# Fork positioning and branch plan

This fork is a single-maintainer derivative of Prime Agent. It keeps a small set of deliberate behavior changes while tracking upstream closely; it is not a general fork for unrelated work.

## Repository model

- Upstream `main` is the source of truth and is never edited in this fork.
- The `upstream-main` branch mirrors upstream `main` and is only fast-forwarded.
- `main` is rebuilt from the current `upstream-main` tip plus the active feature branches, so it always contains upstream history and never copies upstream commits as new commits.
- `refactor/plan-docs` is a temporary shared branch for designing the restructure; it is archived once `main` is rebuilt, and every feature branch carries its own context document.
- Each feature branch owns one cohesive behavior change, is developed from `upstream-main`, and is rebased whenever `upstream-main` moves.
- The pre-restructure `main` history and the fork's historical releases and version tags are discarded at cutover; the rebuilt `main` restarts its version history from upstream's in-tree version (see [First rebuild runbook](#first-rebuild-runbook)).

## Branch map

Every feature branch is developed from `upstream-main` and can be selected independently; merge order is only a suggested integration order, not a hard dependency. A branch that is not selected simply means its behavior is absent.

| Branch | Status | Base | Contract | Composes with |
| --- | --- | --- | --- | --- |
| [`fork-release`](branches/fork-release.md) | active | `upstream-main` | Fork-owned stable/nightly releases, CI/toolchain baseline, and install/update from fork release assets | none |
| [`docker-support`](branches/docker-support.md) | implemented | `upstream-main` | Long-running Docker sandbox image, host launchers/shell integration, and offline launcher tests | optional: `fork-release` |
| [`self-hosted-catalog`](branches/self-hosted-catalog.md) | implemented | `upstream-main` | Fork-owned model catalog source, fresh providers, and snapshot reload | none |
| [`remove-mandatory-login`](branches/remove-mandatory-login.md) | implemented | `upstream-main` | Provider-first onboarding without mandatory Prime account login | none |
| [`isolate-kernel-venv`](branches/isolate-kernel-venv.md) | planned | `upstream-main` | Versioned kernel venv store and reliable uv/project-boundary resolution | none |
| [`native-windows-runtime`](branches/native-windows-runtime.md) | implemented | `upstream-main` | Native Windows clipboard, ACP pipe handling, and test parity | optional: `isolate-kernel-venv` |
| [`preserve-session-history`](branches/preserve-session-history.md) | planned | `upstream-main` | Durable session writes, ACP transcript replay, and session close cleanup | optional: `native-windows-runtime` |
| [`support-android-termux`](branches/support-android-termux.md) | implemented | `upstream-main` | Android aarch64 Termux through the `linux-arm64` payload and the Termux glibc runtime | optional: `fork-release` |
| [`redteam-posture`](branches/redteam-posture.md) | planned | `upstream-main` | Always-on redteam posture, refusal-shape classifier, four-arm ladder, and evolving refusal/decomposition engine | optional: `self-hosted-catalog`, `fork-release` |
| [`web-protocol`](branches/web-protocol.md) | implemented | `upstream-main` | Web frontend stable contract coverage plus provider auth and entry payload protocol commands | none |

`Base` is the branch the weekly rebase replays onto. `Composes with` is an optional merge-order or compatibility hint, not a hard dependency. Only branches whose Status is `active` are rebased; `planned` branches that do not exist yet and `candidate` entries are skipped.

Recommended merge order: `fork-release`, `docker-support`, `self-hosted-catalog`, `remove-mandatory-login`, `isolate-kernel-venv`, `native-windows-runtime`, `preserve-session-history`, `support-android-termux`, `redteam-posture`, `web-protocol`. This is only an integration order; it does not imply a hard dependency between branches.

For an assembly guide, see `docs/fork/branch-dependencies.mmd`.

## Branch naming

Names describe the behavior the branch delivers, not a subsystem, component, or historical batch. Keep them short, and do not repeat meaning that is already implied by the repository name or branch role.

Good examples:

- `remove-mandatory-login`: onboarding no longer requires a mandatory Prime account login.
- `self-hosted-catalog`: model catalog data comes from this fork's own source.
- `isolate-kernel-venv`: kernel bootstrap uses the pinned uv and an isolated Python environment.
- `fork-release`: releases, installs, and updates come from the fork's release assets.

Avoid names that need prior history to decode:

- `feat/tui-fork-changes`
- `feat/model-catalog`
- `fix/core`
- `misc-updates`

Short repository-level prefixes such as `refactor/` or `docs/` are fine. Behavior feature branches use direct names without a generic `feat/` prefix.

## Context documents

Every feature branch has a context document at `docs/fork/branches/<branch-name>.md`. The document records the invariant that must survive upstream updates, not the implementation history; an initial source commit list may be kept while extracting a branch. Update it when the branch's behavior contract, upstream touchpoints, or verification changes.

Use `docs/fork/branches/_template.md` as the starting point. Keep the branch list here in sync with the documents as branches are created, merged, or retired.

## Branch change annotations

Feature branches mark every contiguous `.rs` source change with a machine-readable `// @fork-change: ...` comment and keep branch-specific rules in a `Branch rules: <branch-name>` section of the root `AGENTS.md`; see [Branch change annotations](branch-change-annotations.md). Rebuilt `main` and release trees strip every source marker. Root `AGENTS.md` on `main` ignores `Branch rules` sections that name other branches. The policy applies from `remove-mandatory-login` onward; earlier branches are not backfilled.

## Upstream update workflow

1. Fast-forward `upstream-main` to upstream `main`.
2. Rebase each `active` feature branch onto its recorded base on the new `upstream-main` tip.
3. Rebuild the integration branch from `upstream-main` and merge feature branches in their documented order.
4. Update the relevant context documents, then run verification and replace `main`.

### Weekly automatic rebase

The rebase step is automated once a week (a scheduled workflow plus manual dispatch), so a routine upstream move does not need hand rebasing; a conflict stops the run and leaves the rest to a human.

- Manual runbook for conflicts, semantic audit, gates, and the lease push: [upstream-sync-runbook.md](upstream-sync-runbook.md).
- Trigger: one weekly schedule and `workflow_dispatch` only. The sync job itself pushes `upstream-main`, so it must not subscribe to `upstream-main` pushes — a push-triggered sync would re-trigger itself.
- Token: a GitHub App installation token with `contents: write`, never `GITHUB_TOKEN`: pushes made with `GITHUB_TOKEN` fire no `pull_request` synchronize events, so PR checks would not rerun after a rebase.
- Order and membership: the branch-map order is the rebase order, and only branches listed there with Status `active` are touched. `refactor/*`, `backup-*`, and WIP branches are never rebased.
- Loop: fast-forward `upstream-main` to the upstream `main` tip; for each active branch in order, `git rebase --onto upstream-main <old base> <branch>` using its `Base` column and `git push --force-with-lease origin <branch>`. Feature branches stay linear (no merge commits) so a rebase is a clean replay.
- Conflict: abort the rebase, leave the remote branch untouched, record the branch and the conflicted files, stop the loop (a stacked branch below a failed parent is skipped), and open an issue labeled `fork-sync-conflict` naming the branch, the conflicted files, and the local commands to reproduce. A partially resolved rebase is never pushed.
- Rebuild: `main` is rebuilt from `upstream-main` plus the listed branches only when every rebase succeeded; otherwise `main` stays on its last green state. The rebuild strips every `@fork-change` source marker from the merged tree before the gates run, and `main` must contain none. Every push to `main` refires `ci`, `continuous`, and `nightly`, which is expected. The first rebuild is manual; automatic rebuild starts after it.
- The command sequence lives in a checked-in script with a dry-run mode, so the weekly workflow and a local run execute the same steps.
- Merge the CI/infrastructure baseline (`fork-release`) into `main` before the other feature PRs: `pull_request` workflows run the workflow files from the merge ref (base `main` plus the PR), while `pull_request_target` workflows run the base-branch file. Fork CI customizations only reach PR runs once they are on `main`.

## First rebuild runbook

The first rebuild is manual and happens once; the weekly automation starts only after it lands.

1. Freeze and pause: stop merges and disable every Actions workflow in the repository settings so old workflows and schedules do not run against transitional refs.
2. Mirror upstream: create `upstream-main` at upstream `main`; it only ever fast-forwards.
3. Extract the branches: for each `planned` branch in branch-map order, start from `upstream-main`, bring in its `Initial source commits` by cherry-pick (resolve by the documented final behavior, not blindly), add `docs/fork/branches/<branch-name>.md`, and run the branch verification. `docker-support` adds the container files, which are in no commit.
4. Replace the history: keep the old `main` under a temporary ref only while extracting the branches; then rebuild `main` from `upstream-main` plus the branches merged in order, run `python3 scripts/fork/strip_branch_annotations.py` (or `make strip-branch-annotations`) to strip the branch `@fork-change` annotations from the merged tree, ensure the root `AGENTS.md` branch-rules ignore rule is present, and delete the temporary ref. The pre-rebuild `main` history is not retained.
5. Reset release history: delete every fork release and every fork version tag from before the rebuild. The rebuilt `main` carries upstream's in-tree version, and release numbering restarts from the first release cut from it; no `CHANGELOG.md` carry-over is attempted.
6. Re-enable only the workflows the fork needs (record the kept and the disabled sets here), then run the gates on `main`.
7. After the first rebuild is green, add the weekly sync workflow, its script (see [Weekly automatic rebase](#weekly-automatic-rebase)), and the `fork-sync-conflict` issue label.
## Rebuild accounting

The first branch plan was audited against `origin/main` at `44ebccc28` and `upstream/main` at `1e2bfc6b2` while `main` was 188 commits ahead and 69 behind:

- 188 ahead = 104 pre-#150 fork commits + 45 post-#150 commits + 39 merge commits.
- The 45 post-#150 commits = 38 upstream copies (27 exact patches and 11 adapted patches) + 7 local adaptations. The copies disappear when branches start from `upstream/main`; the local adaptations are batch reconciliation or test cleanup. The old allowlist restoration commit is unnecessary because `upstream/main` already carries `allowedModels`; preserve only the #119 settings-path detail as a small generic fix if needed.
- The 104 pre-#150 commits = 63 mapped into the seven history-backed branches + 11 docs/process commits + 7 canceled model-policy experiments + 4 generic maintenance fixes + 17 transient release/dependency/changelog commits + 2 no-op commits. The Docker branch has no historical source commits and adds the container runtime, launchers, shell integration, docs, and offline tests.
- Unassigned in this revision: the 11 docs/process commits (fork README positioning, AGENTS.md/CLAUDE.md and PR-target guidance, runbooks, GitNexus notes) and the 4 generic maintenance fixes. Before extraction finishes they must be enumerated and either given a home — for example a `fork-repo-guidance` branch so the rebuilt `main` keeps the fork's contributor instructions — or listed as deliberately dropped; the generic fixes go upstream or into a small branch after triage.
- `upstream/main` has no `modelCatalog` visibility filters or scoped models. The canceled filter, scoped-model, allowlist-removal, and allowlist-restoration commits are not carried into a feature branch. Clean branches keep upstream's allowlist and add no client-side visibility filters.
- Old sync merges and cherry-picked upstream copies are deliberately excluded. Each branch is extracted from the desired final behavior and rebased directly on `upstream`.

## Boundaries

- Prefer sending generic bug fixes upstream instead of carrying them as fork features.
- Keep dependency bumps, release versions, and unrelated cleanup out of long-lived feature branches unless the feature requires them.
- Do not cherry-pick upstream commits into the fork; merge or rebase against upstream history instead.
- Include the tests for a behavior change in the same feature branch.
