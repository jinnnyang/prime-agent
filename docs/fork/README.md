# Fork positioning and branch plan

This fork is a single-maintainer derivative of Prime Agent. It keeps a small set of deliberate behavior changes while tracking upstream closely; it is not a general fork for unrelated work.

## Repository model

- Upstream `main` is the source of truth and is never edited in this fork.
- The `upstream` branch mirrors upstream `main` and is only fast-forwarded.
- `main` is rebuilt from the current `upstream` tip plus the active feature branches, so it always contains upstream history and never copies upstream commits as new commits.
- `refactor/plan-docs` is a temporary shared branch for designing the restructure; it is archived once `main` is rebuilt, and every feature branch carries its own context document.
- Each feature branch owns one cohesive behavior change, is based on `upstream`, and is rebased whenever upstream moves.

## Branch map

The planned behavior branches are listed in recommended integration order. `planned` documents exist for extraction; `candidate` documents cover open issues that are not in the current history yet.

| Branch | Status | Contract | Depends on |
| --- | --- | --- | --- |
| [`publish-fork-releases`](branches/publish-fork-releases.md) | planned | Fork-owned stable/nightly releases and CI/toolchain baseline | none |
| [`docker-support`](branches/docker-support.md) | planned | Reproducible Docker build and test environment with the pinned toolchain | soft: `publish-fork-releases` |
| [`self-hosted-catalog`](branches/self-hosted-catalog.md) | planned | Fork-owned model catalog source, fresh providers, and snapshot reload | none |
| [`remove-mandatory-login`](branches/remove-mandatory-login.md) | planned | Provider-first onboarding without mandatory Prime account login | none |
| [`isolate-kernel-venv`](branches/isolate-kernel-venv.md) | planned | Versioned kernel venv store and reliable uv/project-boundary resolution | none |
| [`native-windows-runtime`](branches/native-windows-runtime.md) | planned | Native Windows clipboard, ACP pipe handling, and test parity | soft: `isolate-kernel-venv` |
| [`preserve-session-history`](branches/preserve-session-history.md) | planned | Durable session writes, ACP transcript replay, and session close cleanup | soft: `native-windows-runtime` |
| [`update-from-fork`](branches/update-from-fork.md) | planned | Install and update from fork release assets and recorded install source | `publish-fork-releases` |

Future candidates from open issues:

- [`typed-memory-pages`](branches/typed-memory-pages.md) — #92, candidate, not in current history.
- [`delegate-and-track-work`](branches/delegate-and-track-work.md) — #96 and #97, candidate, not in current history.
- [`support-android-termux`](branches/support-android-termux.md) — #130, candidate, depends on the release and update branches.

Recommended merge order: `publish-fork-releases`, `docker-support`, `self-hosted-catalog`, `remove-mandatory-login`, `isolate-kernel-venv`, `native-windows-runtime`, `preserve-session-history`, `update-from-fork`. Only `update-from-fork` has a hard dependency (`publish-fork-releases`); `docker-support` aligns with the pinned toolchain, and the Windows and session ordering avoids ACP test overlap.

## Branch naming

Names describe the behavior the branch delivers, not a subsystem, component, or historical batch. Keep them short, and do not repeat meaning that is already implied by the repository name or branch role.

Good examples:

- `remove-mandatory-login`: onboarding no longer requires a mandatory Prime account login.
- `self-hosted-catalog`: model catalog data comes from this fork's own source.
- `isolate-kernel-venv`: kernel bootstrap uses the pinned uv and an isolated Python environment.
- `update-from-fork`: installs and updates come from the fork's release assets.

Avoid names that need prior history to decode:

- `feat/tui-fork-changes`
- `feat/model-catalog`
- `fix/core`
- `misc-updates`

Short repository-level prefixes such as `refactor/` or `docs/` are fine. Behavior feature branches use direct names without a generic `feat/` prefix.

## Context documents

Every feature branch has a context document at `docs/fork/branches/<branch-name>.md`. The document records the invariant that must survive upstream updates, not the implementation history; an initial source commit list may be kept while extracting a branch. Update it when the branch's behavior contract, upstream touchpoints, or verification changes.

Use `docs/fork/branches/_template.md` as the starting point. Keep the branch list here in sync with the documents as branches are created, merged, or retired.

## Upstream update workflow

1. Fast-forward `upstream` to upstream `main`.
2. Rebase each feature branch onto the new `upstream` tip.
3. Rebuild the integration branch from `upstream` and merge feature branches in their documented order.
4. Update the relevant context documents, then run verification and replace `main`.

### Weekly automatic rebase

The rebase step is automated once a week (a scheduled workflow plus manual dispatch), so a routine upstream move does not need hand rebasing; a conflict stops the run and leaves the rest to a human.

- Trigger: one weekly schedule and `workflow_dispatch` only. The sync job itself pushes `upstream`, so it must not subscribe to `upstream` pushes — a push-triggered sync would re-trigger itself.
- Token: a GitHub App installation token with `contents: write`, never `GITHUB_TOKEN`: pushes made with `GITHUB_TOKEN` fire no `pull_request` synchronize events, so PR checks would not rerun after a rebase.
- Order and membership: the branch-map order is the rebase order, and only branches listed there are touched. `refactor/*`, `backup-*`, and WIP branches are never rebased.
- Loop: fast-forward `upstream` to the upstream `main` tip; for each listed branch in order, `git rebase --onto <new parent> <old parent> <branch>` (`upstream` for a root branch, the recorded parent for a stacked one) and `git push --force-with-lease origin <branch>`. Feature branches stay linear (no merge commits) so a rebase is a clean replay.
- Conflict: abort the rebase, leave the remote branch untouched, record the branch and the conflicted files, stop the loop (a stacked branch below a failed parent is skipped), and open an issue labeled `fork-sync-conflict` naming the branch, the conflicted files, and the local commands to reproduce. A partially resolved rebase is never pushed.
- Rebuild: `main` is rebuilt from `upstream` plus the listed branches only when every rebase succeeded; otherwise `main` stays on its last green state. Every push to `main` refires `ci`, `continuous`, and `nightly`, which is expected.
- The command sequence lives in a checked-in script with a dry-run mode, so the weekly workflow and a local run execute the same steps.
- Merge the CI/infrastructure baseline (`publish-fork-releases`) into `main` before the other feature PRs: `pull_request` workflows run the workflow files from the merge ref (base `main` plus the PR), while `pull_request_target` workflows run the base-branch file. Fork CI customizations only reach PR runs once they are on `main`.

## Rebuild accounting

The first branch plan was audited against `origin/main` at `44ebccc28` and `upstream/main` at `1e2bfc6b2` while `main` was 188 commits ahead and 69 behind:

- 188 ahead = 104 pre-#150 fork commits + 45 post-#150 commits + 39 merge commits.
- The 45 post-#150 commits = 38 upstream copies (27 exact patches and 11 adapted patches) + 7 local adaptations. The copies disappear when branches start from `upstream/main`; the local adaptations are batch reconciliation or test cleanup. The old allowlist restoration commit is unnecessary because `upstream/main` already carries `allowedModels`; preserve only the #119 settings-path detail as a small generic fix if needed.
- The 104 pre-#150 commits = 63 mapped into the seven history-backed branches + 11 docs/process commits + 7 canceled model-policy experiments + 4 generic maintenance fixes + 17 transient release/dependency/changelog commits + 2 no-op commits. The Docker branch has no historical source commits and adds the currently untracked container files.
- `upstream/main` has no `modelCatalog` visibility filters or scoped models. The canceled filter, scoped-model, allowlist-removal, and allowlist-restoration commits are not carried into a feature branch. Clean branches keep upstream's allowlist and add no client-side visibility filters.
- Old sync merges and cherry-picked upstream copies are deliberately excluded. Each branch is extracted from the desired final behavior and rebased directly on `upstream`.

## Boundaries

- Prefer sending generic bug fixes upstream instead of carrying them as fork features.
- Keep dependency bumps, release versions, and unrelated cleanup out of long-lived feature branches unless the feature requires them.
- Do not cherry-pick upstream commits into the fork; merge or rebase against upstream history instead.
- Include the tests for a behavior change in the same feature branch.
