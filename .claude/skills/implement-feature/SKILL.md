---
name: implement-feature
description: Implement new functionality in Project Strike end to end — contract, plan, tests, code, local verify, fresh-context review, PR with report and auto-merge. Used by `./strike develop` and for any new feature or backlog item.
---
# implement-feature

**When:** a new capability or backlog item (not a defect — use `fix-bug`; not a red check — use `repair-failure`).

## Steps
1. `./strike status` — confirm milestone, open PRs, busy crates. Work only on your `feat/*` worktree.
2. Read `AGENTS.md`, the docs for the area (AGENTS.md §11), affected crates and their tests.
3. **Contract:** copy `docs/contracts/_template.yaml` → `docs/contracts/<feature>.yaml`. Fill acceptance criteria
   (AC-n), `owning_module` (exclusive crate set), shared files, protocol/save bumps, parity impact, test list.
   Cross-crate or new dependency → ask the `architect` subagent first. Paid/non-permissive dependency → stop, ask owner.
4. **Plan:** open a draft PR early (`gh pr create --draft --base dev`) with the report block's Plan section filled.
5. **Bevy/lightyear/avian APIs:** run the `bevy-api-check` skill before writing engine code.
6. **Tests first or alongside:** unit/proptest in the owning crate; integration tests under `tests/` for systems.
   Every AC maps to at least one test. Raise `unit_test_count`/`integration_test_count` in `quality/baselines.json`.
7. **Implement** the smallest coherent change. No unrelated edits, no protected-path edits.
8. **Local verify:** `just fmt` → `just lint` → `just test` → `just deny` → `./strike verify pr`
   (G0.pr-report needs the body: write it to a file and run with `STRIKE_PR_BODY_FILE=<file>`).
9. **Review:** invoke the `reviewer` subagent with only `git diff origin/dev...HEAD`, the contract and the test/gate
   output. Fix blocker/major findings; note the rest in Risks.
10. **Ship the PR:** push, update the PR body with the filled report, mark ready, `gh pr merge --auto --squash`.
    CI failure → `repair-failure`.
11. **Don't wait for CI.** While builds or CI run (steps 6–10), keep working: extra tests, docs, the next slice of
    this item, or — in interactive sessions — the next independent backlog item in a separate worktree
    (CLAUDE.md "Momentum"). A headless `./strike` run ends once its PR is open with auto-merge.

## Definition of done
All ACs implemented and tested; `./strike verify pr` verdict pass locally (or every non-pass explained as
not executed with reason); reviewer run, findings handled; contract `status: done`; docs/ADRs updated (new ADRs
*Proposed*); `docs/DEPENDENCIES.md` updated for any new dependency.

## PR report
Fill every section of `.github/PULL_REQUEST_TEMPLATE.md`: contract path + ACs, exact commands with real results,
the gate table, honest "Not executed", performance numbers or "none expected — why", risks incl. parity/protocol.
