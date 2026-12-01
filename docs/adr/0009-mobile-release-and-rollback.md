# ADR-0009: Mobile release model — staged rollout, auto-halt, kill switches, fix-forward

- Status: Accepted
- Date: 2026-12-01

## Context
The original plan required "automatic rollback of faulty releases". Store-installed binaries can't be rolled back.

## Decision
Play staged rollout (internal → 1% → 10% → 50% → 100%) and App Store phased release; a monitor job halts rollout on
crash-free/ANR thresholds from `baselines.json`; remote kill switches/feature flags (safe offline defaults);
versioned content packs can be pointed back; problems are fixed forward with a patch release.

## Consequences
Need crash/ANR telemetry from launch (O4). Kill-switch config is part of `G6.release-integrity`.
