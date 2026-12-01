# ADR-0006: Tiered, milestone-activated, ratcheting gates with protected governance files

- Status: Accepted (owner decision: "ratchet + my approval")
- Date: 2026-12-01

## Context
With CI as the release authority, the gates are the only thing standing between AI-written code and players.
If Claude can edit the gates, CI stops being independent.

## Decision
1. Gates defined in `quality/gates.yaml` with tiers (PR/Nightly/Release) and `active_from` milestones.
2. Governance files (`quality/protected-paths.txt`) require owner approval: CODEOWNERS + required Code Owner review
   + `G0.protected-paths` + local hook.
3. `quality/baselines.json` is ratcheted by `G0.baseline-ratchet`: stricter changes auto-allowed; looser needs owner.
4. `G0.test-integrity` blocks removed/ignored tests without owner approval.
5. Release workflow definitions are taken from `main`.

## Consequences
Rare owner approvals (gate changes, milestone bumps, ADR acceptance). Claude can still improve quality alone.

## Reversal
Edit `protected-paths.txt` (itself protected).
