# ADR-0005: Two branches; Claude merges into `dev` via required checks; CI promotes to `main`

- Status: Accepted (owner decision: release authorization = CI; failures = limited retry)
- Date: 2026-12-01

## Decision
- `dev` and `main` both protected. Claude merges to `dev` only through PRs whose required checks pass (auto-merge).
- `release.yml`, executed from `main`, freezes an RC SHA, runs the Release tier, and fast-forwards `main` using a
  GitHub App identity. No routine human approval.
- Up to 3 repair attempts per failing check on working branches; then `needs-owner`.

## Supersedes
All clauses in the original discussion requiring human approval for releases or forbidding AI-initiated releases.

## Consequences
Owner involvement drops to governance approvals and stuck items. Safety depends on gate quality → ADR-0006.

## Reversal
Add a required GitHub Environment reviewer on `release` to reinstate a human checkpoint.
