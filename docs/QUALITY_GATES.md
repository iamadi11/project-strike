# Quality Gates — Project Strike

Machine-readable source of truth: `quality/gates.yaml` (protected). Thresholds: `quality/baselines.json` (ratcheted).
Runner: `tools/ci/run_gates.py --tier <pr|nightly|release>`.

## 1. Why tiers

The original plan applied every gate (including battery, thermal and device-farm tests) to every merge. That would
make each change take hours and cost money per PR. Gates are split into three tiers:

| Tier | Runs on | Target duration | Purpose | Blocks |
|---|---|---|---|---|
| **PR** | Every PR into `dev` | < 20 min | Fast correctness: governance, rustfmt, clippy, unit + integration tests | Merge into `dev` |
| **Nightly** | `dev` HEAD daily | < 3 h | Full suites, scenarios, chaos, builds, benchmarks | Next release candidate; opens `fix/*` task |
| **Release** | Frozen RC commit | as needed | Everything + device farm + compliance + integrity | Promotion to `main` |

A red nightly does not revert merged work automatically; Claude must open a `fix/*` PR as the first priority, and
no release candidate can be cut while the latest nightly is red.

## 2. Milestone activation

Gates switch on as the project grows, so early milestones aren't permanently blocked by gates for systems that
don't exist yet (the original "fail closed" rule would otherwise block everything in month 1).

| Gate | M0 | M1 | M2 | M3 | M4 | M5 | M6 | M7 |
|---|---|---|---|---|---|---|---|---|
| G0 governance (paths, ratchet, test integrity, PR report) | ● | ● | ● | ● | ● | ● | ● | ● |
| G1.secret-scan | ● | ● | ● | ● | ● | ● | ● | ● |
| G1 rustfmt / clippy / crate boundaries | | ● | ● | ● | ● | ● | ● | ● |
| G2.unit | | ● | ● | ● | ● | ● | ● | ● |
| G2.integration | | | ● | ● | ● | ● | ● | ● |
| G3 bot scenarios, UI flows | | | | ● | ● | ● | ● | ● |
| G3.netsim (8 clients, chaos) | | | | | ● | ● | ● | ● |
| G4 headless bench, size budget | | | ● | ● | ● | ● | ● | ● |
| G4.device-perf (device farm) | | | | | | ● | ● | ● |
| G4.soak (thermal, battery) | | | | | | | ● | ● |
| G5.dependencies (cargo-deny) | | ● | ● | ● | ● | ● | ● | ● |
| G5.protocol-fuzz | | | | | ● | ● | ● | ● |
| G6 Android + server builds | ● | ● | ● | ● | ● | ● | ● | ● |
| G6.build-ios | | ● | ● | ● | ● | ● | ● | ● |
| G6.content-compat | | | | | | ● | ● | ● |
| G6.upgrade | | | | | | | ● | ● |
| G6.release-integrity | | | | | | | | ● |

### How the PR tier runs in CI
The PR tier is split across two required checks on `dev`:
- **`gates / pr`** (`pr.yml`) runs every PR-tier gate that builds or tests code (G1, G2), using the PR's own tools.
  It skips the G0 gates, so its result never depends on the owner's approval.
- **`gates / governance`** (`governance.yml`) runs the G0 gates (protected paths, ratchet, test integrity, PR report)
  with `dev`'s copy of `tools/ci`, reading the PR head only as data.
After a review, `review-rerun.yml` re-runs only the governance check (seconds). Nothing is rebuilt.
Locally, `./strike verify pr` still runs the whole tier.

## 3. Result semantics

| Result | Meaning | Counts as |
|---|---|---|
| `pass` | Command ran, exit 0 | pass |
| `fail` | Command ran, non-zero exit | **fail** |
| `not_executed` | Tool missing, runner unavailable, exit 78, timeout | **fail** |
| `inactive` | Gate not active at current milestone or not in this tier | ignored |

There is no "skipped" for an active gate. "Not applicable" exists only by editing `gates.yaml` (governance).

## 4. The ratchet

`quality/baselines.json` holds thresholds with a direction (`max` may only go down, `min` may only go up).
`G0.baseline-ratchet` compares the PR's file with the base branch:

- Stricter or unchanged → pass.
- Looser, removed metric, or `current_milestone` moved backwards → **fail**, unless the owner approved the PR.
- `null` → first real measurement may set it (Claude must cite the measurement run); afterwards the ratchet applies.
- Test counts are ratcheted too: Claude raises `unit_test_count`/`integration_test_count` as tests are added.

## 5. Test integrity

`G0.test-integrity` fails a PR that, compared with the base branch:
- reduces the number of `#[test]` / `#[tokio::test]` / `proptest!` cases (counted via `cargo nextest list`),
- adds `#[ignore]`, `#[cfg(any())]`/`#[cfg(FALSE)]` around tests, `return;` at the top of a test, or new
  `nextest` filter exclusions / `default-filter` changes,
- deletes a file under any `tests/` directory or removes a `#[cfg(test)] mod`,

unless the owner approved the PR. Legitimate refactors that move tests keep counts equal.

## 6. Protected paths

`G0.protected-paths` fails when a PR touches any path in `quality/protected-paths.txt` without owner approval.
GitHub enforces the same via `CODEOWNERS` + "Require review from Code Owners" on `dev` and `main`.
The local hook `.claude/hooks/protect-paths.sh` stops Claude earlier, before it wastes a run.

## 7. Reports

Every tier writes `reports/gates/<tier>-<sha>.json` and a Markdown summary posted to the PR/run:

```json
{ "tier": "pr", "sha": "abc123", "milestone": "M2",
  "results": [ { "id": "G2.unit", "status": "pass", "duration_s": 312, "log": "logs/G2.unit.log" } ],
  "verdict": "pass" }
```

The verdict is `pass` only if every active gate in the tier is `pass`.
