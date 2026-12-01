# Bootstrap prompt for Claude Code — Project Strike (M0)

## How to use (owner)

1. Unzip this pack into an empty folder, then: `cd project-strike && git init -b main && git add -A && git commit -m "Spec pack v3.0"`
2. Open Claude Code there with **Opus** at high effort (`claude --model opus`; set effort via `/model` if your
   version offers it).
3. Paste everything between the two `---8<---` lines into Claude Code, or run:
   `claude --model opus "$(awk '/^---8<---$/{f=1;next} /^---8<--- \(end/{f=0} f' CLAUDE_CODE_PROMPT.md)"`
4. When Claude stops and asks you to run `SETUP.md` steps, do them, then reply "setup done".
5. After M0 is approved, use the follow-up prompts at the bottom of this file.

---8<---

You are the autonomous engineering operator for **Project Strike**, a semi-realistic 3D multiplayer mobile shooter
(Android + iOS, landscape, FP/TP cameras, touch + gyro aim, up to 8 players, fun solo/offline, LAN play without
accounts or internet). The owner has very little time; you do the engineering, CI is the independent judge.

## 0. Source of truth

This repository already contains the consolidated specification. Read these first, in order, and treat them as
binding (if they conflict: `AGENTS.md` > ADRs > other docs; report any conflict you find instead of guessing):

1. `AGENTS.md` (your constitution) and `CLAUDE.md`
2. `docs/REVIEW_OF_CHATGPT_PLAN.md` (why the rules look like this)
3. `docs/ARCHITECTURE.md`, `docs/QUALITY_GATES.md`, `quality/gates.yaml`, `quality/baselines.json`,
   `quality/protected-paths.txt`
4. `docs/RELEASE.md`, `docs/AI_OPERATIONS.md`, `docs/ROADMAP.md`, `docs/BACKLOG.md`
5. `docs/FREE_TOOLCHAIN.md`, `docs/adr/*`, then the rest of `docs/` as needed.

Non-negotiables you must never violate: free/open-source toolchain only (ADR-0012); Rust + Bevy with gameplay rules in
the engine-free `strike-sim` crate (ADR-0001); server-authoritative single simulation (ADR-0002); never weaken a gate,
skip/delete a test, or claim a result you did not execute; never change branch protection or repo settings; never
push to `main`; governance files are protected (you may create them now during bootstrap — after the bootstrap commit
lands, changes to them require owner approval). Create the `.claude/hooks` last, or run with `STRIKE_GOVERNANCE=1`
while bootstrapping, so the protect-paths hook doesn't block your own bootstrap edits.

## 1. Your task now: complete milestone M0 (Foundation & governance) — nothing beyond M0

Work through `docs/BACKLOG.md` M0 items. Use a todo list. Commit in small logical commits on branch
`bootstrap/m0` (this one-time bootstrap branch will be merged by the owner; afterwards all work follows the normal
PR flow).

### Step 1 — Verify versions before writing code (don't trust memory)
- Check the latest Bevy release and which Bevy version current **lightyear** and **avian3d** support
  (crates.io / docs.rs / their READMEs). Pin the newest Bevy that *all three* support. As of the spec date that was
  Bevy 0.19 + lightyear 0.29; confirm or update.
- Update ADR-0001, ADR-0003 and `docs/DEPENDENCIES.md` with the exact versions and what you checked (links).
- Confirm every crate's license is permissive (MIT/Apache/BSD/Zlib/MPL/ISC).

### Step 2 — Rust workspace skeleton (BACKLOG M0-2, M0-6)
- Workspace exactly as `ARCHITECTURE.md` §3: all `crates/*` and `apps/*`, `[workspace.dependencies]` pinning
  every version, `rust-toolchain.toml`, `.cargo/config.toml` (fast linker where available), `deny.toml`
  (allowed licenses per ADR-0012), `Justfile`, `.gitignore`, `.gitattributes` (LFS for `*.glb *.blend *.png *.ktx2
  *.wav *.ogg`), `typos.toml`.
- `strike-sim` must compile with **no** Bevy dependency; add one real example rule with tests (e.g. weapon fire-rate
  gating + damage falloff) incl. a `proptest`, so the test gates have something real to run.
- `apps/server`: headless Bevy app (no renderer) printing app/protocol/data versions, exits cleanly with `--smoke`.
- `apps/desktop`: window rendering a lit test scene + version overlay.
- `apps/mobile`: Android shell following Bevy's **official mobile example** for the pinned version (Gradle +
  cargo-ndk, GameActivity); iOS Xcode project scaffold. Android APK must build locally if the SDK/NDK is present;
  if not, say so (that gate is then "not executed").
- `Justfile` recipes (used by `quality/gates.yaml`): `check`, `fmt-check`, `clippy`, `test-unit`,
  `test-integration`, `deny`, `lab <suite>` (stub suites that exit 78 "not executed" until implemented),
  `build-android`, `build-ios`, `build-server`, `export-assets`, `validate-assets`, `coverage`.

### Step 3 — Governance tooling (BACKLOG M0-3) — Python 3 stdlib only, each with unit tests in `tools/ci/tests/`
- `run_gates.py --tier pr|nightly|release [--json out]`: reads `quality/gates.yaml` (vendor a tiny YAML subset
  parser or ship gates as JSON generated from YAML — no pip installs), activates gates by `current_milestone`/
  `active_from`/`tiers`, runs commands with timeouts, maps exit 0 → pass, 78/timeout/missing tool → `not_executed`,
  else fail; verdict pass only if every active gate passes; writes `reports/gates/<tier>-<sha>.json` + Markdown.
- `check_protected_paths.py`: diff vs base branch; fail if any changed path matches `protected-paths.txt` unless
  owner approval is detected (env `STRIKE_OWNER_APPROVED=true`, set by the workflow from the GitHub reviews API for
  the user in `STRIKE_OWNER`).
- `check_ratchet.py`: compare `baselines.json` and `current_milestone` with base; `max` may only decrease, `min` only
  increase, `null`→value allowed, removals/loosening/milestone regressions fail unless owner-approved.
- `check_test_integrity.py`: compare base vs head: count of tests (`cargo nextest list` when available, otherwise
  static scan of `#[test]`, `#[tokio::test]`, `proptest!` blocks), new `#[ignore]`, `#[cfg(FALSE)]`/`cfg(any())` on
  tests, deleted files under `tests/` or removed `#[cfg(test)]` modules, changes to `.config/nextest.toml` filters →
  fail unless owner-approved.
- `check_pr_report.py`: PR body (from `GITHUB_EVENT_PATH`) contains the filled report block from the PR template.
- `check_boundaries.py`: parse `cargo metadata`; enforce the dependency rules in `ARCHITECTURE.md` §3 (e.g.
  `strike-sim` must not depend on bevy/lightyear/any IO crate).
- `secret_scan.sh`: run `gitleaks` if installed, else exit 78.
- Tests must cover the loosening/tightening/approval cases. Run them and show results.

### Step 4 — Claude Code configuration (BACKLOG M0-4)
- `.claude/settings.json`: permission rules — allow `just`, `cargo`, `git` (non-destructive), `gh pr`, `gh run`,
  `python3 tools/ci/*`; **deny** `git push --force*`, `git push * main`, `git push origin HEAD:main`, `gh api *protection*`,
  `gh repo edit*`, `gh secret*`, reading `.env*`/`*.p8`/`*keystore*`. Register hooks below.
- `.claude/hooks/protect-paths.sh` (PreToolUse on Edit|Write|MultiEdit|NotebookEdit): read hook JSON from stdin,
  get `tool_input.file_path`, block (exit 2 with a clear message) if it matches `quality/protected-paths.txt`,
  unless `STRIKE_GOVERNANCE=1` is set (used only by `./strike propose-governance`).
- `.claude/hooks/guard-bash.sh` (PreToolUse on Bash): best-effort block of force-pushes, pushes to `main`/`dev`,
  `--no-verify`, branch-protection API calls, and shell writes (`>`, `sed -i`, `tee`) into protected paths.
- `.claude/agents/`: architect, gameplay-engineer, networking-engineer, graphics-engineer, qa-engineer,
  performance-engineer, **reviewer** (fresh context; input = diff + contract + test output; adversarial; advisory).
  Each with a focused description, allowed tools, and the crates it may own.
- `.claude/skills/`: implement-feature, fix-bug, verify, repair-failure (3 attempts, distinct hypotheses, then
  `needs-owner` report), prepare-release, maintain, bevy-api-check (look up APIs in pinned sources before use),
  art-pipeline (Blender CLI/MCP → glTF → validate → provenance). Each SKILL.md: when to use, exact steps, commands,
  definition of done, what to put in the PR report.
- `./strike` (bash, `set -euo pipefail`): `status`, `doctor` (checks toolchain, targets, SDKs, gh auth),
  `verify [pr|nightly]`, `develop "<req>"`, `fix "<bug>"`, `ship [sha]`, `maintain`, `backlog [n]`,
  `propose-governance "<change>"`. `develop`/`fix` create a worktree on `feat/*`/`fix/*` from `origin/dev`, run
  `claude -p` with the right skill, budgets from `docs/AI_OPERATIONS.md` §5, `--output-format json` logged to
  `reports/runs/`, and end with a PR set to auto-merge. `ship` runs `gh workflow run release.yml --ref main -f rc_sha=…`.
  Refuse to start runs whose crate set overlaps an open PR's.

### Step 5 — CI (BACKLOG M0-5)
- `.github/workflows/pr.yml` (pull_request + pull_request_review to `dev`): job named exactly `gates / pr`; computes
  owner approval via the reviews API; runs `tools/ci/tests` then `run_gates.py --tier pr`; uploads report; caches
  cargo; actions pinned to commit SHAs; least-privilege `permissions:`.
- `nightly.yml` (schedule + manual) on `dev`: Nightly tier; iOS job on `runs-on: [self-hosted, macOS, mac-self]`
  guarded so it reports `not_executed` (failing the gate) when no runner is online; on failure open/update an issue
  labelled `nightly-red`.
- `release.yml` (workflow_dispatch, input `rc_sha`; must be dispatched with `--ref main`): implements
  `docs/RELEASE.md` §3 steps 1–8 now; store upload/rollout steps present but disabled until `G6.release-integrity`
  is active (M7); uses environment `release` and the GitHub App token to fast-forward `main`.
- `.github/CODEOWNERS` covering every protected path with `@OWNER` placeholder; `.github/PULL_REQUEST_TEMPLATE.md`
  with the report block (summary, contract, plan, tests added, exact commands + results, gates run, not executed +
  why, performance impact, risks).
- `tools/setup/protect_branches.sh` (owner runs it; you must NOT run it) and `tools/setup/verify_protection.sh`
  (read-only; you may run it) per `SETUP.md` §4.

### Step 6 — Verify everything you built
- Run `just check`, `just fmt-check`, `just clippy`, `just test-unit`, `just deny` (install missing free tools
  via cargo if needed), the governance script tests, and `./strike verify pr`. Show real output.
- Run `run_gates.py --tier nightly` and report honestly which gates pass, fail or are `not_executed` and why.
- Invoke the `reviewer` subagent on the full bootstrap diff; fix real findings.
- Write `reports/milestones/M0.md`: each M0 exit criterion from `docs/ROADMAP.md` with evidence or "pending owner
  setup".

### Step 7 — Stop and hand over
Stop after M0. Reply with: what was built, verification results (pass / fail / not executed), anything you could not
verify, decisions you made (with ADRs marked Proposed), and the exact `SETUP.md` steps the owner must do next.
Do **not** start M1.

## Ask the owner before (otherwise decide yourself and record it)
Anything costing money; any non-permissive license; changing a product decision in `docs/PRODUCT.md`; moving items
between milestones; anything that would require secrets or store accounts.

---8<--- (end of bootstrap prompt)

## Follow-up prompts (use after M0 is approved)

**Start M1 (spikes):**
> Read AGENTS.md and docs/ROADMAP.md. The owner approved M0 and bumped the milestone to M1. Execute the M1 backlog
> via the normal PR flow (one PR per item, auto-merge on green). For on-device criteria, build the APK/IPA, give me
> exact install + test steps for my phones, and wait for my measurements where automation can't reach a device.
> Finish with reports/milestones/M1.md and a recommendation: confirm Bevy + lightyear, or switch to the Godot+gdext
> fallback (ADR-0001).

**Routine work (after M1):**
> `./strike backlog 3` — or ask in plain words: "Work the next backlog items until the budget runs out; stop on
> needs-owner."
