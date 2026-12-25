# Fork positioning and branch plan

This fork is a single-maintainer derivative of Prime Agent. It keeps a small set of deliberate behavior changes while tracking upstream closely; it is not a general fork for unrelated work.

## Repository model

- Upstream `main` is the source of truth and is never edited in this fork.
- The `upstream` branch mirrors upstream `main` and is only fast-forwarded.
- `main` is rebuilt from the current `upstream` tip plus the active feature branches, so it always contains upstream history and never copies upstream commits as new commits.
- `refactor/plan-docs` stores the fork's positioning and the context documents for individual feature branches.
- Each feature branch owns one cohesive behavior change, is based on `upstream`, and is rebased whenever upstream moves.

## Branch naming

Names describe the behavior the branch delivers, not a subsystem, component, or historical batch. Keep them short, and do not repeat meaning that is already implied by the repository name or branch role.

Good examples:

- `remove-mandatory-login`: onboarding no longer requires a mandatory Prime account login.
- `self-hosted-catalog`: model catalog data comes from this fork's own source.
- `isolate-kernel-venv`: kernel bootstrap uses the pinned uv and an isolated Python environment.
- `install-from-fork-releases`: installs and updates come from the fork's release assets.

Avoid names that need prior history to decode:

- `feat/tui-fork-changes`
- `feat/model-catalog`
- `fix/core`
- `misc-updates`

Short repository-level prefixes such as `refactor/` or `docs/` are fine. Behavior feature branches use direct names without a generic `feat/` prefix.

## Context documents

Every feature branch has a context document at `docs/fork/branches/<branch-name>.md`. The document records the invariant that must survive upstream updates, not the implementation history. Update it when the branch's behavior contract, upstream touchpoints, or verification changes.

Use `docs/fork/branches/_template.md` as the starting point. Keep the branch list here in sync with the documents as branches are created, merged, or retired.

## Upstream update workflow

1. Fast-forward `upstream` to upstream `main`.
2. Rebase each feature branch onto the new `upstream` tip.
3. Rebuild the integration branch from `upstream` and merge feature branches in their documented order.
4. Update the relevant context documents, then run verification and replace `main`.

## Boundaries

- Prefer sending generic bug fixes upstream instead of carrying them as fork features.
- Keep dependency bumps, release versions, and unrelated cleanup out of long-lived feature branches unless the feature requires them.
- Do not cherry-pick upstream commits into the fork; merge or rebase against upstream history instead.
- Include the tests for a behavior change in the same feature branch.
