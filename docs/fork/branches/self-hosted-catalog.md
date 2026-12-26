# self-hosted-catalog

## Status
Implemented on `self-hosted-catalog` (branched from `upstream/main` `1e2bfc6b2`); commit `409d50f91 feat(catalog): self-host the catalog source and refresh snapshots`.

## Purpose
Use the fork-owned pre-curated model catalog source and keep running sessions in sync with refreshed snapshots.

## Related issues
- #12: stale catalog entries and provider coverage
- #52: running sessions keep a stale catalog snapshot
- #119: allowlist settings errors (carry as a small generic fix, not part of this branch)

## Behavior contract
- The model and MCP service catalog URLs point at the fork-owned catalog repository, with the upstream repository kept as a mirror.
- Release bundling resolves catalog data from the fork-owned source and the parity test pins this divergence.
- A disk snapshot is authoritative for providers it covers; compiled providers missing from an older snapshot are appended.
- A running session reloads an externally refreshed catalog snapshot instead of holding a stale process-wide copy.
- Upstream `allowedModels` remains enabled and no client-side `modelCatalog.allow` or `deny` filters are added.

## Replaced upstream behavior
- The catalog URL and bundle script pointed at the upstream organization repository.
- An older on-disk snapshot hid providers present in the compiled release table.
- The catalog cache stayed stale after the snapshot file changed on disk.
- Fork-side visibility filters and scoped models were intermediate experiments, not standing behavior.

## Implementation boundaries
- Code areas: `crates/pa-models/src/fetch.rs`, `crates/pa-models/src/chain.rs`, `crates/pa-models/src/cache.rs`, `crates/pa-models/tests/parity.rs`, `scripts/generate-catalog-fixture.py`, `scripts/release/bundle_catalog.py`
- Settings or user-facing controls: model catalog source and reload behavior; no new user-facing filter controls
- What must not be reintroduced: `modelCatalog.allow`/`deny` visibility filters; `enabledModels` or `--models` scoped-model controls; removing or overriding upstream `allowedModels`

## Verification
- Automated tests: `pa-models` catalog and chain tests, parity contract, release bundle checks, compiled-provider merge regression, and cache reload regression.
- Manual checks: Refresh a catalog snapshot while a session is running and confirm `/model`/`rlm.find_models` sees the new models.
- Docker checks: Run targeted `pa-models` tests and the full workspace suite in Docker.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: after `fork-release`; independent of the onboarding and kernel branches.

## Rebase notes
- Upstream touchpoints: Catalog fetch, bundle scripts, and model registry tests.
- Known conflict areas: Upstream catalog/provider table changes can conflict with URL constants, parity fixtures, and compiled-provider merge tests.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `60c0ee009` feat(catalog): self-host the catalog source on the fork (#13)
- `b199f3c72` fix(models): append compiled providers an on-disk snapshot predates (#12) (#25)
- `a1316be36` fix(models): reload an externally refreshed catalog snapshot (#143)
