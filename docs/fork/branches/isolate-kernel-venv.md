# isolate-kernel-venv

## Status
Implemented on `isolate-kernel-venv` (branched from `upstream/main` `1e2bfc6b2`).

## Purpose
Make Python kernel bootstrap reliable: resolve uv across missing, home, and Windows paths, never destroy a live or half-built venv, and only report ready when setup actually succeeded.

## Related issues
- #42, #44, #117: pinned home uv and launch-directory handling
- #45, #46, #47, #50, #51: uv/PATH lookup for vanished projects
- #48, #49: Windows extensionless uv selection
- #53, #54, #55, #56: canonical project boundary and link regression
- #76, #107, #110, #112, #146: uv diagnostics and ACP kernel interpreter tests
- #118: ready printed after failed setup
- #139, #141: stale runtime-ready memo

## Behavior contract
- Venv rebuilds follow the upstream beside-live rule (build a candidate, swap it into place, never delete the live venv): a live kernel keeps its interpreter and a failed build leaves the previous venv as it was.
- uv lookup handles the pinned home uv, launch from home, vanished or missing projects, canonical path boundaries, PATH filtering, and Windows extensionless files; a missing-uv error says what was not found and names every searched location.
- A project without an enclosing checkout is not a boundary: the home directory a shell opens in must not reject the installer's pinned uv; a uv inside an enclosing checkout (a dotfiles repository included) is still refused.
- Bootstrap prints the completion line only when setup succeeds.
- The runtime probe memo is invalidated before a stale start guard, so a failed start can rebuild.
- ACP e2e tests fail when an explicitly requested kernel interpreter is missing, resolve the default interpreter through the venv layout, and skip the live kernel lanes only when no candidate exists.

## Replaced upstream behavior
- The account-home exception that trusted a checked-in uv at `$HOME/.local/bin` whenever `HOME` is the account's own home; the fork rule (only a real checkout is a boundary) replaces it.
- uv lookup that depended on the launch directory or selected an extensionless file.
- Reporting ready before inspecting bootstrap outcome and leaving a stale runtime-ready memo.
- Upstream's in-place venv rebuild was already replaced upstream by the beside-live candidate build; the branch keeps that upstream behavior (the fork's earlier versioned store was superseded by it during the fork's upstream sync).

## Implementation boundaries
- Code areas: `crates/pa-core/src/kernel/bootstrap/mod.rs`, `crates/pa-core/src/kernel/bootstrap/venv.rs`, `crates/pa-core/src/kernel/bootstrap/venv/uv.rs`, `crates/pa-core/src/kernel/bootstrap/venv/probe.rs`, `crates/pa-core/src/kernel/python_env.rs`, `crates/pa-core/src/kernel/provisioner/owner.rs`, `crates/pa-core/src/kernel/manager/startup.rs`, `crates/pa-cli/tests/acp_mode_e2e.rs`
- Settings or user-facing controls: kernel bootstrap, uv resolution, runtime probe memo; no user-facing settings changes
- What must not be reintroduced: deleting a live venv before rebuild; cwd-dependent uv resolution; ready line before successful setup; stale runtime-ready memo

## Verification
- Automated tests: Kernel bootstrap and uv lookup tests, vanished-project link regression, Windows uv candidate test, ready-only-on-success test, stale-start memo invalidation test, ACP e2e kernel-lane gating.
- Manual checks: Start a session with uv outside PATH, with a missing project directory, and on a home-directory launch; interrupt a bootstrap and confirm the previous venv remains.
- Docker checks: Run targeted `pa-core` kernel tests, `acp_mode_e2e`, and the full workspace suite in Docker with clean env.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: after `self-hosted-catalog`; before `native-windows-runtime` so Windows runtime tests use the new layout.

## Rebase notes
- Upstream touchpoints: Kernel bootstrap lifecycle, venv resolver, provisioner ownership, ACP test interpreter discovery.
- Known conflict areas: `python_env.rs` has fork trust-boundary rules; never replace it wholesale from upstream. Mediate conflicts in the uv resolver and probe.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `8aafbbf36` fix(bootstrap): resolve the pinned home uv without a surviving project (#44)
- `8830f9ffa` fix(bootstrap): apply the vanished-project rule to PATH lookup (#47)
- `2ad429bb2` fix(bootstrap): never select the extensionless uv file on Windows (#49)
- `5a0ba7355` fix(bootstrap): filter the PATH for a vanished project like an existing one (#51)
- `911701ec5` fix(bootstrap): resolve the project boundary on the canonical path (#54)
- `61f9f1fa5` test(kernel): run the vanished-project link regression on Windows (#56)
- `bb3bddedd` test(acp): fail the kernel lanes when the default kernel venv is missing (#76)
- `e6817f1eb` fix(kernel): drop the home-checkout uv exception, add kill-priority test
- `673af7429` fix(kernel): name every location the uv lookup searched
- `c0409bfb0` fix(kernel): inline the missing-uv error into the resolver
- `73a337db7` docs(kernel): restore the safe_home_uv doc comment after account_home
- `85c7b89ab` fix(kernel): keep the pinned home uv when the launch directory is home
- `4e686260c` fix(kernel): report ✓ ready only when the bootstrap succeeded
- `a70fd7e69` fix(core): invalidate the runtime probe memo before the stale start guard (#141)
- `057bd933b` fix(cli): resolve the ACP e2e kernel python through the venv layout (#146)

Superseded during extraction: `d05144589` (the versioned venv store) — upstream's `627ca6c4f` beside-live rebuild replaced it in the fork's main during an upstream sync, and the fork dropped the store. `c7e5f19c9` applied as a duplicate of the two missing-uv commits above and was skipped. The missing-uv report's "uv was not found." wording rides on the fork's final resolver text.
