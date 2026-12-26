# remove-mandatory-login

## Status
Implemented on `remove-mandatory-login` (branched from `upstream/main` `1e2bfc6b2`); commit `ac737e30a feat(onboarding): make first-run onboarding provider-first`.

## Purpose
Make first-run onboarding provider-first and usable without requiring a Prime account login.

## Related issues
- No dedicated fork issue; behavior comes from the onboarding commit series.

## Behavior contract
- The welcome screen lists every provider instead of forcing Prime login first.
- After selecting a provider, the user chooses API-key or OAuth authentication, then picks a model from that provider.
- A failed or unreadable model list keeps onboarding open, shows a warning, and returns to the provider picker with the onboarding marker unset.
- Esc or Left exits onboarding without marking it shown; Enter or Right on Continue marks it complete.
- Mouse wheel scrolls providers, a click selects, a second click confirms, and the key-hint tray reflects bound keys.

## Replaced upstream behavior
- Prime-first mandatory login and the original onboarding skip path.
- Treating an empty or failed model-list response as completed onboarding.

## Implementation boundaries
- Code areas: `crates/pa-cli/src/interactive_mode/onboarding.rs`, `crates/pa-cli/src/interactive_mode/tests.rs`, `crates/pa-cli/tests/interactive_daemon_e2e.rs`, `crates/pa-tui/src/interactive/onboarding.rs`, `crates/pa-tui/src/onboarding.rs`, `crates/pa-tui/src/onboarding_flow.rs`, `crates/pa-tui/src/selection.rs`, `crates/pa-tui/src/session_ui/model_picker.rs`
- Settings or user-facing controls: welcome provider list; API-key or OAuth choice; model picker after authentication; Esc/Left/Enter/Right and mouse navigation
- What must not be reintroduced: mandatory Prime login; marking onboarding shown after a failed or empty model fetch

## Verification
- Automated tests: Full-flow provider-then-model onboarding e2e, failed model-list regression, Esc-later aborted onboarding event test.
- Manual checks: Exercise keyboard and mouse provider selection; verify restarting after Esc shows onboarding again.
- Docker checks: Run targeted `pa-tui`/`pa-cli` tests and the workspace suite in Docker.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none
- Merge order: after `fork-release`; independent of catalog and kernel branches.

## Rebase notes
- Upstream touchpoints: Onboarding UI, provider/model picker flow, onboarding e2e.
- Known conflict areas: Upstream onboarding state-machine changes and model picker refactors.
- Last reviewed upstream commit: `1e2bfc6b2`.

## Initial source commits

- `cbac26f88` feat(onboarding): list all providers on the welcome screen, pick API-key or OAuth, then model
- `f81b78871` test(onboarding): adapt full-flow e2e to provider-then-model picker
- `1b7e66854` fix(onboarding): do not finish onboarding when the model list fails to load
- `24210395e` onboarding: Esc/Left later, mouse wheel and click on providers, key-hint tray
- `340e98bdd` test(onboarding): Esc-later reports an aborted onboarding completed event
