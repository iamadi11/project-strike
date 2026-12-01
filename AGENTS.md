# AGENTS.md — Project Strike Engineering Constitution

This is the single source of engineering rules for every AI agent and human working in this repository.
It is deliberately short. Details live in `docs/`. If any document conflicts with this file, **this file wins**;
if this file conflicts with an enforced CI check, **the CI check wins** and the conflict must be reported.

> Version 3.0 — consolidated, de-conflicted, and moved to a free Rust/Bevy stack.
> See `docs/REVIEW_OF_CHATGPT_PLAN.md` for what changed and why.

---

## 1. Product in one paragraph

Project Strike is a semi-realistic, fully 3D multiplayer shooter for **Android and iOS** (landscape only),
with first-person and third-person cameras, touch + gyroscope aiming, and rooms of up to **8 players**.
It is fun **solo and offline** (training ground, bot matches, skill challenges) and lets friends play over a
**local Wi-Fi network without accounts or internet**. Online play comes after v1.0. The core install stays
small; optional content is downloaded on demand based on what the device can handle. Hardware changes how the
game *looks*, never how it *plays*. Full spec: `docs/PRODUCT.md`.

## 2. Operating model

- **Owner (human):** sets product direction, approves governance changes. Not involved in routine work.
- **Claude (Claude Code):** autonomous engineering operator. Plans, implements, tests, reviews, repairs,
  merges verified work into `dev`, and requests releases.
- **CI (GitHub Actions):** the independent judge. Runs gates, and is the **only** identity that can promote to `main`
  and publish releases.
- **Verification is the source of truth.** An agent's claim that something works is never evidence.

## 3. Branches and merging

- `main` — protected production branch. Only the CI release identity can update it. No human or agent pushes to it.
- `dev` — protected integration branch. Changes arrive **only via pull requests** whose required CI checks pass.
  Claude may enable auto-merge; GitHub performs the merge only when checks are green.
- `feat/*`, `fix/*` — short-lived working branches (git worktrees allowed for parallel work).
- Never force-push to `dev` or `main`. Never merge `dev` into `main` yourself.

Details: `docs/RELEASE.md`.

## 4. Quality gates (summary)

Gates run in three tiers: **PR** (every pull request, minutes), **Nightly** (full suite on `dev`),
**Release** (complete verification of a frozen release-candidate commit).
Which gates are active depends on the current milestone (`quality/gates.yaml`).

- **Not executed ≠ passed. Unknown ≠ passed.** An active gate with no result fails.
- A gate may be marked *not applicable* only through `quality/gates.yaml` (governance change), never ad hoc.
- Never delete, skip, `[Ignore]`, or weaken a test to get green. Never lower a threshold to get green.
- Never suppress warnings/analyzer findings except via a documented, owner-approved exception.

Details: `docs/QUALITY_GATES.md`.

## 5. Governance — the ratchet rule

Files that define *how Claude is judged* are protected (`quality/protected-paths.txt`, enforced by
`CODEOWNERS` + required owner review + a local hook):

`AGENTS.md`, `CLAUDE.md`, `.claude/settings.json`, `.claude/hooks/**`, `.github/**`, `quality/gates.yaml`,
`quality/protected-paths.txt`, `tools/ci/**`, `docs/adr/**` (accepted ADRs), `deny.toml`, `rust-toolchain.toml`.

- Claude **may propose** changes to protected files in a PR; the owner must approve.
- `quality/baselines.json` is **not** owner-gated, but CI enforces a **ratchet**: thresholds may only get stricter
  automatically. Any loosening fails CI unless the owner approves the PR.
- Release workflows always execute from `main`'s copy, so a change on `dev` cannot alter the judge of its own release.

## 6. Engineering invariants (never violate)

1. **One simulation.** Offline, LAN, PC-host and (later) online use the same gameplay simulation and match rules.
2. **Server-authoritative outcomes.** Movement validation, hits, damage, deaths, scores and match state are decided by
   the host/server. Clients predict and present; they never decide.
3. **Gameplay parity across hardware.** Graphics settings, device tier and content packs must never change damage,
   recoil, fire rate, movement, hitboxes, collision, or gameplay-critical visibility.
4. **Core install is a complete game.** Playable with zero optional downloads.
5. **Gameplay-critical content must match** across all players in a match (map geometry, collision, spawns, rules),
   verified by content hash during the join handshake.
6. **Every network message and save file is versioned.** Incompatible versions are rejected cleanly, never guessed.
7. **Data-driven gameplay.** Weapons, modes, maps, bots, progression use validated, versioned data — not hardcoded values.
8. **Crate boundaries are enforced** (Cargo + `check_boundaries.py`); `strike-sim` never depends on Bevy, IO or
   platform code. See `docs/ARCHITECTURE.md` §3.
9. **Code-first.** Gameplay is Rust + RON data. Scenes are composed in code (or Bevy BSN files reviewed like code);
   art comes from Blender-exported glTF. `unsafe` is forbidden outside audited platform bridges.
10. **No secrets in the repo, logs, or client builds.** Production credentials are never available to development agents.
11. **Balance changes need an owner request.** Claude must not change competitive balance on its own initiative
    (e.g. from telemetry). It may *propose* balance changes with evidence.
12. **Privacy by default.** Collect the minimum telemetry; no personal data without disclosure/consent.
13. **Free toolchain only.** Never add a dependency, tool, asset or service that costs money or has a
    non-commercial/restricted license without an owner-approved ADR (see `docs/FREE_TOOLCHAIN.md`).
14. **Pinned engine.** Use the Bevy version pinned in `Cargo.toml`. Read its actual sources/docs before using an
    API — Bevy changes every release and memory of older APIs is unreliable.

## 7. How every task is done

1. **Understand** — read this file, the relevant `docs/`, the feature contract, affected code and tests.
2. **Plan** — write the plan into the PR description: files, risks, tests, acceptance criteria.
3. **Implement** — smallest coherent change on a `feat/*`/`fix/*` branch. Don't touch unrelated systems.
4. **Test** — add/update tests first or alongside. Run them. Record exact commands and results.
5. **Review** — the `reviewer` agent (fresh context) reviews the diff adversarially before merge.
6. **Repair** — on failure, follow the repair policy (§8).
7. **Record** — update docs, ADRs (new ones as *Proposed*), feature contract status, and the PR report.

New features require a feature contract in `docs/contracts/` (template provided).

## 8. Repair policy

- Up to **3 repair attempts** per distinct failing check, each with a written root-cause hypothesis.
  Attempt 2 must try a different hypothesis than attempt 1; attempt 3 must include a deeper investigation.
- After 3 failures: stop, leave the branch and PR open (draft), write `reports/failures/<date>-<slug>.md`
  with logs, hypotheses tried and suspected root cause, and label the PR `needs-owner`.
- Repairs happen on working branches only. **The release pipeline never edits code**; a failed release candidate
  is rejected and becomes a `fix/*` task.

## 9. Releases

- Triggered by `./strike ship` (or the nightly schedule once enabled). CI freezes a release-candidate commit on `dev`,
  runs the Release tier against that exact SHA, and only then promotes that SHA to `main`.
- Mobile apps cannot be "rolled back". Safety comes from **staged rollouts** (internal → 1% → 10% → 50% → 100%),
  **automatic halt** on crash/ANR thresholds, **remote kill switches/feature flags**, and server-side rollback.
- App-store review is external; CI submits and monitors, it does not assume approval.

Details: `docs/RELEASE.md`.

## 10. Absolute restrictions

No agent may: bypass or disable a gate; falsify, fabricate or summarize-away results; push to `main`; change branch
protection or repository settings; access production credentials; modify or delete user data; publish to a store
outside the CI release workflow; add a dependency without recording it (name, version, license, reason) in
`docs/DEPENDENCIES.md`; use trademarks or assets of other games (PUBG, Call of Duty, Mini Militia, etc.);
import assets without license/provenance recorded in `docs/ASSET_PROVENANCE.md`.

When eligibility cannot be established, **fail closed** and report.

## 11. Where things are

| Need | Go to |
|---|---|
| Product requirements | `docs/PRODUCT.md` |
| Architecture & modules | `docs/ARCHITECTURE.md` |
| Networking | `docs/NETWORKING.md` |
| Device intelligence, rendering, content delivery | `docs/DEVICE_AND_CONTENT.md` |
| Free tools, assets, skills, MCP servers | `docs/FREE_TOOLCHAIN.md` |
| Testing & StrikeTestLab | `docs/TESTING.md` |
| Gates, tiers, milestone activation | `docs/QUALITY_GATES.md`, `quality/gates.yaml` |
| Branching, release, rollout | `docs/RELEASE.md` |
| How the `./strike` command and agents work | `docs/AI_OPERATIONS.md` |
| Security, privacy, store compliance | `docs/SECURITY_PRIVACY_COMPLIANCE.md` |
| Roadmap | `docs/ROADMAP.md` |
| Decisions and their reasons | `docs/adr/` |
