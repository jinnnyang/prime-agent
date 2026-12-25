# typed-memory-pages

## Status
Candidate; open issue #92, not implemented in the current history.

## Purpose
Replace the flat harness memory store with a typed, evidence-backed page graph and one small resident index.

## Related issues
- #92: replace flat harness memory with a typed, evidence-backed page graph

## Behavior contract
- Knowledge is stored as markdown pages with frontmatter under typed directories (`world`, `experience`, `observation`, `model`) plus structure nodes for graph targets.
- Observations are induced from at least two experiences and carry evidence and a support count; stale or contradictory entries can be reviewed rather than silently injected.
- `MEMORY.md` is the only resident index: recent activity plus title and read-when hook per entry, with an explicit truncation ladder and no full page bodies.
- Page bodies are read or searched through a deliberate read/search channel so access and usage can be measured.
- Existing refinement writes remain compatible during migration, or the migration contract is defined before implementation.

## Replaced upstream behavior
- Flat `harness_state.json` prose blobs for memory/prompt/skill/subagent entries injected into every session digest.
- No evidence, ageing, contradiction handling, or usage feedback for stored entries.

## Implementation boundaries
- Code areas: `crates/pa-core/src/session_engine/harness_* and memory storage modules (to be confirmed by design)`, `session-start digest assembly`, `Python REPL memory tool surface and docs`
- Settings or user-facing controls: memory page schema and types; resident index size and truncation behavior; read/search interface and migration from flat entries
- What must not be reintroduced: unbounded full-text memory injection into every prompt; untracked evidence-free entries; silent overwrite of conflicting entries

## Verification
- Automated tests: Define acceptance tests from #92 before coding: measured read/use feedback, evidence metadata, stale/contradiction detection, and resident-index token budget behavior.
- Manual checks: Run a fixed two-week transcript corpus through migration and compare memory tokens and retrieval quality; inspect `MEMORY.md` truncation at the budget.
- Docker checks: Use Docker for repo-level tests once implemented; the memory migration corpus can run outside the canvas.

## Dependencies and merge order
- Base: `upstream-main`
- Composes with: none currently; will need a design decision before extracting code
- Merge order: after the seven core branches; issue-driven candidate stage.

## Rebase notes
- Upstream touchpoints: Harness memory storage, session digest, refinement integration, and Python memory tools.
- Known conflict areas: This is a new feature with no initial commits; design in issue #92 before branch creation.
- Last reviewed upstream commit: `1e2bfc6b2`.
