# Branching, Release and Rollout — Project Strike

Decisions: two permanent branches; Claude merges verified work into `dev`; **CI** (not a human) promotes to `main`
and releases; up to 3 autonomous repair attempts. See ADR-0005 and ADR-0009.

## 1. Branches

| Branch | Who writes | How | Protection (GitHub) |
|---|---|---|---|
| `main` | CI release identity (GitHub App) only | Fast-forward to a verified RC SHA | Restrict pushes to the release App; require linear history; no force push; no deletion |
| `dev` | GitHub, on Claude's PRs | Squash merge via auto-merge when required checks pass | Require PR; require status check `gates / pr`; require Code Owner review (protected paths only take effect via CODEOWNERS); no force push |
| `feat/*`, `fix/*` | Claude | Push freely | none |

Why `dev` is protected too: in the original plan `dev` was "Claude-controlled", which made "merges after verification"
self-attested. Now GitHub merges only when CI says so.

Setup commands are in `SETUP.md`.

## 2. Development flow

```
./strike develop "…"  →  feat/<slug> branch  →  plan + contract  →  implement + tests
   →  local verify (PR tier)  →  open PR  →  reviewer subagent  →  CI PR tier
   →  green? → auto-merge into dev        red? → repair (≤3 attempts) → else needs-owner report
```

## 3. Release flow (`./strike ship`)

```
./strike ship
  └─ gh workflow run release.yml --ref main -f rc_sha=<dev HEAD or chosen SHA>
       1. Workflow definition comes from main (a change on dev can't alter its own judge)
       2. Check: rc_sha is on dev; latest nightly for rc_sha (or newer) is green; no open needs-owner on release blockers
       3. Freeze: create tag rc/<version>-<n> at rc_sha
       4. Run Release tier gates against rc_sha (fresh checkout, clean runners)
       5. Build signed artifacts (AAB, IPA, server) from rc_sha; record SHA-256 hashes
       6. Write verification report  reports/releases/<version>.json
       7. Promote: fast-forward main to rc_sha (release App token). If main isn't an ancestor → fail, report
       8. Tag v<version>; create GitHub Release with report + hashes
       9. Upload: Play internal track → staged production rollout; App Store Connect → TestFlight → phased release
      10. Monitor rollout (scheduled job): advance or halt per §5
```

Any change to the code after step 3 invalidates the run. Development on `dev` may continue during verification;
only `rc_sha` is promoted.

The release pipeline **never edits code**. If any gate fails, the RC is rejected, the tag is marked rejected,
and a `fix/*` task is opened with the failure report for Claude to pick up.

## 4. Versioning

- `MAJOR.MINOR.PATCH` from the workspace `Cargo.toml` `[workspace.package] version` (bumped by Claude in the PR before shipping);
  build number = CI run number (monotonic, required by both stores).
- Protocol/content/save versions per `docs/ARCHITECTURE.md` §8.

## 5. Rollout and "rollback" on mobile

Installed mobile apps **cannot be rolled back** — the original plan's "automatic rollback" doesn't exist for store
binaries. Safety comes from:

| Mechanism | How |
|---|---|
| Staged rollout | Android: internal → 1% → 10% → 50% → 100% (Play Console staged rollout). iOS: TestFlight → 7-day phased release |
| Automatic halt | Monitor job halts the rollout if crash-free sessions < `crash_free_sessions_pct` or ANR > `anr_rate_pct` (baselines), or crash spike vs previous version |
| Kill switches | Remote flags (fetched when online, safe defaults offline) can disable a broken feature/mode/pack |
| Content rollback | Content packs are versioned; manifest can point back to the previous pack version |
| Server rollback | Post-v1 backend/servers deploy blue-green and can roll back automatically |
| Fix forward | A halted rollout is followed by a `fix/*` PR and a new patch release |

Advancement between stages requires a minimum soak time (e.g. 24 h) and minimum sessions for statistical meaning.

## 6. External dependencies on releases

- App Store review and Play review are outside our control; CI submits and monitors, never assumes approval.
- Signing keys live only in CI secrets (Play App Signing upload key; App Store Connect API key).
  Claude's local environment never has them.
- Store metadata changes that require legal declarations (privacy labels, data safety, age rating) are governance
  changes — Claude prepares them, owner approves.

## 7. Repair policy (summary)

≤ 3 attempts per failing check on the working branch, each with a distinct written hypothesis; then stop, open
draft PR labelled `needs-owner`, write `reports/failures/…`. See `AGENTS.md` §8 and the `repair-failure` skill.
