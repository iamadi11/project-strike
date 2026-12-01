# AI Operations — how "one command" actually works

The original plan described `./strike develop|fix|verify|ship|maintain` but never how they run, and proposed
building a custom "AutonomousEngineering" platform as code. That platform would itself be a large project.
Instead we compose existing pieces:

| Need | Implemented with |
|---|---|
| Brain | Claude Code (Opus, high effort) running headless (`claude -p`) |
| Roles | Subagents in `.claude/agents/` |
| Repeatable workflows | Skills in `.claude/skills/` |
| Deterministic guard rails | Hooks in `.claude/hooks/` + permission rules in `.claude/settings.json` |
| Independent judge | GitHub Actions running `tools/ci/run_gates.py` |
| Merge authority | GitHub branch protection + auto-merge |
| Release authority | `release.yml` running from `main` with a GitHub App identity |
| Owner interface | `./strike` (bash) |

## 1. The `strike` CLI

| Command | What happens |
|---|---|
| `./strike status` | Milestone, active gates, open PRs, red checks, `needs-owner` items, latest nightly/release |
| `./strike develop "<request>"` | Headless Claude session with the `implement-feature` skill on a new `feat/*` worktree; ends with a PR set to auto-merge |
| `./strike fix "<bug>"` | Same with `fix-bug` skill; regression test required |
| `./strike verify [pr\|nightly]` | Runs the gate tier locally via `tools/ci/run_gates.py` and prints the report |
| `./strike ship` | Runs `prepare-release` checks, then triggers `release.yml` on `main` with the RC SHA. Returns immediately; CI does the rest |
| `./strike maintain` | Headless Claude with `maintain` skill: triage nightly failures, crash reports, dependency updates, flaky tests → opens `fix/*` PRs |
| `./strike backlog [n]` | Starts up to n open items of the current milestone **in parallel** (one worktree + headless run each, capped by the concurrency limit minus open PRs); skips items that already have an open PR; runs share one `CARGO_TARGET_DIR` so heavy builds take turns |

You can also run these from your phone by triggering the equivalent GitHub workflow (`ai-task.yml`, optional,
using the Claude Code GitHub Action) — useful because you won't sit at the Mac.

## 2. A `develop` run, step by step

1. `strike` creates worktree `../strike-wt/<slug>` on `feat/<slug>` from `origin/dev`.
2. Starts `claude -p` with: the request, the skill name, budgets, and `--output-format json` for logging to
   `reports/runs/<timestamp>-<slug>.json`.
3. Claude (skill `implement-feature`): reads docs → writes/updates the feature contract → plans in the PR draft →
   implements with tests → runs `./strike verify pr` → invokes `reviewer` subagent with the diff only →
   addresses findings → pushes → opens PR with report → `gh pr merge --auto --squash`.
4. GitHub runs the PR tier. Green → GitHub merges into `dev`. Red → the PR stays open; the next `strike` run (or a
   `ci-failure` workflow) invokes `repair-failure`.
5. Worktree is removed after merge.

## 3. Independent review — making it actually independent

Same model reviewing its own work shares blind spots. Mitigations:
- `reviewer` runs in a **fresh subagent context**, receives only the diff, the feature contract and test output —
  not the implementer's reasoning.
- Reviewer prompt is adversarial: find defects, contract gaps, boundary violations, missing tests; "approve" is not
  the goal.
- Reviewer findings are **advisory**; the **gates** are binding. A reviewer can't override a red gate, and an
  approving reviewer can't make a red gate green.
- Optional later: a second model family as reviewer for high-risk modules (Networking, Simulation).

## 4. Parallelism

- Up to 3 concurrent `develop` runs, each in its own worktree with an exclusive module set declared in its contract
  (`architecture.owning_module`). `strike` refuses to start a run whose module set overlaps an open PR's.
- Shared files (`crates/strike-proto`, workspace `Cargo.toml`/`Cargo.lock`, `rust-toolchain.toml`, `apps/mobile` platform config) are serialized: only one
  open PR may touch them at a time.

## 5. Budgets (defaults in `strike`, tune over time)

| Budget | Default | On exceed |
|---|---|---|
| Max turns per run | 200 | Stop, push WIP as draft PR, write report |
| Max wall-clock per run | 3 h | Same |
| Repair attempts per failing check | 3 | `needs-owner` |
| Concurrent runs | 3 | Queue |
| Max PR size | ~800 changed lines (excluding generated/assets) | Split into stacked PRs |

## 6. Maintenance loop (`./strike maintain`, nightly after the Nightly tier)

1. Read latest nightly report; for each red gate → open/continue a `fix/*` task (repair policy applies).
2. Read crash/ANR clusters (crash provider API, post-launch) → reproduce with StrikeTestLab where possible → fix.
3. Detect flaky tests (pass/fail on same SHA) → quarantine is **not** allowed silently; open a fix task and keep the
   test active (owner may approve a time-boxed quarantine).
4. Dependency updates: patch/minor only, one per PR, with changelog review; majors need an ADR.
5. Write `reports/maintenance/<date>.md` summary.

## 7. What still needs you (honest list)

| Item | Frequency |
|---|---|
| Approving governance PRs (gates, CI, AGENTS.md, ADR acceptance) | Rare |
| Milestone-exit playtest (recommended, 10 min) | M2, M3, M4, M5 |
| Store accounts, legal declarations, age rating, privacy policy wording | Once + on change |
| Paying for services; renewing Apple developer membership | Yearly |
| Product decisions marked [Open] in `PRODUCT.md` | As they come up |
| `needs-owner` reports when Claude is stuck after 3 attempts | Hopefully rare |
