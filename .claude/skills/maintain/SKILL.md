---
name: maintain
description: Scheduled health/triage cycle (`./strike maintain`) — red nightly, crash/ANR clusters, flaky tests, patch/minor dependency updates — each turned into fix/* PRs, plus a maintenance report.
---
# maintain

## Steps
1. `./strike status`. Read the latest nightly report (artifact `nightly-verdict` / open `nightly-red` issue).
2. For each red gate → one `fix/*` task (use `fix-bug` or `repair-failure`). A red nightly is top priority.
3. Crash/ANR clusters (post-launch provider API): reproduce with StrikeTestLab where possible → `fix-bug`.
4. Flaky tests (pass/fail on the same SHA): open a fix task; keep the test active. Quarantine only with a
   time-boxed owner approval.
5. Dependencies: `cargo update --dry-run`; patch/minor only, one per PR, read the changelog, run `just deny`.
   Majors and any Bevy/lightyear/avian bump need an ADR (ADR-0001 upgrade rule).
6. Write `reports/maintenance/<YYYY-MM-DD>.md`: what was found, PRs opened, what needs the owner.

## Definition of done
Every red item has an open PR or a needs-owner report; maintenance report committed via PR.
