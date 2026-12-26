# Branch change annotations

Feature branches mark every source change with a machine-readable inline comment so a reader can see what changed and why. The integrated `main` tree and release trees carry no such comments. This policy applies from `remove-mandatory-login` onward. The branches extracted before it (`fork-release`, `docker-support`, `self-hosted-catalog`) and `native-windows-runtime` are not backfilled. `isolate-kernel-venv` and `preserve-session-history` are annotated on their branches and pass `check_branch_annotations.py`.

## Marker format

Markers live only in `.rs` files, including test modules. Do not add them to Markdown, JSON, TOML, YAML, `.changes` fragments, lockfiles, generated files, or other non-source files.

Use one marker per contiguous change block, on one line directly above the changed block:

```rust
// @fork-change: <branch> | <ADD|MODIFY|DELETE|MOVE> | symbols=<names> | why=<purpose> | ref=<source>
```

- `<branch>` is the branch slug and must match the checked-out branch.
- `<OP>` is `ADD` for a pure addition, `MODIFY` for a replacement, `DELETE` for a pure deletion, and `MOVE` for code moved without behavior change.
- `symbols` lists the affected symbols, comma-separated. For a deletion, name the deleted symbol. When the block has no named symbol, use the nearest enclosing symbol plus a short description.
- `why` states the purpose of the change, not what the code already says. It must not contain `|`; use a semicolon or other punctuation instead.
- `ref` names the source commit (`ref=cbac26f88`), the frozen upstream base (`ref=base:1e2bfc6b2`), or an issue (`ref=issue#153`). Never write live line numbers. `ref` is a textual provenance record, not a live pointer: a source commit from the pre-rebuild `main` may no longer resolve after cutover. Use an issue or base reference when a resolvable reference is required, or keep a legacy ref. When an upstream location is useful, add the optional frozen `origin=base:<sha>:<path>:Lx-Ly` field; it must point into the base tree, never the current file.
- A `DELETE` marker stays at the deleted code's original position with one blank line before and after, except where rustfmt removes the trailing blank before an adjacent doc comment or attribute; keep the formatted form in that case. Other markers sit directly above their changed block.
- A whole-file deletion has no original position to annotate; record it in the branch context document or PR body instead of inventing a marker file.

Example replacement marker:

```rust
// @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::welcome,ProviderPicker::render | why=Welcome lists every provider instead of forcing Prime login | ref=cbac26f88
```

Example deletion marker in its original position:

```rust
    fn apply_model_selection(&mut self, provider: &str, model_id: &str, view: &mut AgentView) {
        // ...
    }

    // @fork-change: remove-mandatory-login | DELETE | symbols=SessionUi::apply_prime_inference_default_model | why=The provider-first flow chooses a model instead of applying a Prime default | ref=cbac26f88

    pub(crate) async fn fetch_models_for_provider(
        &self,
        provider: &str,
    ) -> anyhow::Result<Vec<pa_types::ai::Model>> {
        // ...
    }
```

## Branch AGENTS.md

Each feature branch appends a branch-local section to the root `AGENTS.md`:

```markdown
## Branch rules: <branch-name>

- Every `.rs` change in this branch carries a `@fork-change: <branch-name>` marker in the format from `docs/fork/branch-change-annotations.md`, updated with the code.
- A deletion marker stays at the deleted code's original position with one blank line before and after.
- One marker covers one contiguous change block. Do not add markers to non-source files.
- Run the branch annotation check before committing.
```

Root `AGENTS.md` on the rebuilt `main` carries a permanent rule: follow only the `Branch rules` section that names the checked-out branch, ignore sections named for other branches, and on `main` ignore every branch-specific `Branch rules` section. This keeps merged branch sections inert and tells agents not to apply another branch's `AGENTS.md` rules.

## Enforcement and removal

- Branch check: `python3 scripts/fork/check_branch_annotations.py` (or `make branch-annotations`) validates marker syntax, matches the branch slug to the current branch, requires a marker at or above every changed `.rs` hunk in the same file, rejects markers in non-source files, and rejects markers naming another branch. It diffs against `origin/upstream-main` by default; pass `--base` or set `FORK_BASE_REF` when the branch base differs.
- Rebuild cleanup: after rebuilding `main` from `upstream-main` plus the selected branches, `python3 scripts/fork/strip_branch_annotations.py` (or `make strip-branch-annotations`) removes every `@fork-change` marker line from the merged tree and collapses the extra blank line left by a `DELETE` marker; the rebuild then runs `cargo fmt --all --check` and the normal gates and checks that `git grep -n '@fork-change' -- '*.rs'` returns nothing.
- Feature branches keep their markers; only integrated `main` and release trees are stripped. The first rebuild runbook and the weekly rebuild include the strip step, and a `main` check fails if any marker remains.
- Both scripts live with the fork's rebuild tooling. The branch check is exposed as `make branch-annotations`; the rebuild runbook calls the strip script. The check joins the branch PR workflow when the rebuilt `main` lands.
