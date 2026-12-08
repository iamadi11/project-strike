# Testing Strategy & StrikeTestLab — Project Strike

## 1. Layers

| Layer | Tool | Scope | Tier |
|---|---|---|---|
| Unit | `cargo nextest` + `proptest` + `insta` | Simulation math, weapon data, sensitivity curves, progression rules, manifests, save migrations | PR |
| Integration | Headless Bevy apps (`MinimalPlugins`) in `tests/` | Systems together: shoot→damage→death→score; join→lobby; settings persistence | PR |
| Scenario | StrikeTestLab | Whole matches with bots; mode lifecycles; UI flows | Nightly/Release |
| Network chaos | StrikeTestLab netsim | 8 simulated clients over loopback with impairment | Nightly/Release |
| Fuzz | StrikeTestLab fuzz | Malformed/replayed packets, oversized payloads | Nightly/Release |
| Performance | Headless bench + device farm | Tick time, allocations, FPS, memory, load times | Nightly / Release |
| Device | Device farm (Firebase Test Lab Game Loop or similar) + local devices | Real hardware: touch, gyro, thermal, interruptions | Release / milestone exits |
| Soak | Device farm | 60-min sessions: thermal, battery, leaks | Release (M6+) |
| Upgrade | Device farm | Install previous release, upgrade, verify saves | Release (M6+) |

## 2. StrikeTestLab (`crates/strike-lab/`)

A headless harness that runs from the command line (crate `strike-lab`; contract
`docs/contracts/striketestlab-skeleton.yaml`):

```text
cargo run -p strike-lab --bin lab -- smoke        # today
just lab <suite>                                  # once the recipe is wired (protected path, owner approval)
```

- Runs a simulated server and N simulated clients (1..=8) in one process. Clients send only input intents;
  the server alone advances the `strike-sim` rules and publishes snapshots, so a lab run cannot "pass" by
  letting a client decide an outcome. A packet that claims state is counted and dropped.
- Network impairment in the link layer: latency, jitter, loss, duplication, reordering — every decision drawn
  from the scenario's seed, with an independent stream per client, per direction **and per decision kind**, so
  a run is reproducible, adding a client cannot change what the others experience, and changing one
  impairment parameter does not re-roll the others. Bandwidth caps and disconnect/reconnect arrive with the
  real transport (M4-5). Two things to know when reading the numbers:
  - `duplicate_pct` applies to the packets loss let through, so duplicates are that share of `sent - lost`
    (with `loss_pct: 3, duplicate_pct: 1` the realised duplication of offered traffic is 0.97 %).
  - `reorder_pct` is measured directly as `shoved` (packets given an extra random delay). `out_of_order` is
    the *consequence* — a delivery that arrived after a packet sent later — and jitter causes it too, so it
    is not a measurement of `reorder_pct`.
- Tolerances: a scenario asserting a measured rate (`LossPctWithin`) should allow 3 sigma for the packet count
  of the run, i.e. `3 * sqrt(p * (1 - p) / n) * 100` percentage points — for `lossy-4p.ron` (p = 0.03,
  n ≈ 308 packets per link) that is 3 points. Widening a tolerance to make a red suite green is a gate
  weakening (AGENTS.md §4); recompute it from `n` instead.
- Scenario files are **RON**, like the gameplay data (one serialization format in the project), one directory
  per suite under `crates/strike-lab/scenarios/`. Unknown fields and out-of-range values are rejected:

```ron
Scenario(
    scenario: "lossy-4p",
    seed: 20251208,
    clients: 4,
    duration_s: 10,                 // tick_hz defaults to strike-sim's TICK_HZ
    network: Impairment(latency_ms: 90, jitter_ms: 30, loss_pct: 3.0, duplicate_pct: 1.0, reorder_pct: 2.0),
    assert: [
        NoServerErrors,
        NoClaimedStateApplied,
        DeliveredPctAtLeast(95.0),
        MaxDelayBelowMs(242),
        EveryClientMovedAtLeast(5.0),
    ],
)
```

- Records per run: the scenario, the seed, per-player results, per-link packet statistics (sent/lost/
  duplicated/delivered/shoved/out-of-order/in-flight and delay min/mean/max), server counters, per-tick work
  units and one row per assertion with the measured value it rests on →
  `reports/striketestlab/<scenario>-seed<seed>/report.json`. The path and the bytes depend only on the
  scenario and its seed: two runs of the same file produce identical reports, so a diff is a real change.
- Work units (packets handled, players stepped, snapshots sent) are *not* milliseconds. Host timings come
  from the headless bench (G4.headless-bench, M2); the lab must never pretend to measure frame cost.
- **Replay:** re-running the scenario file reproduces the run (same build/platform; see the determinism note
  in `ARCHITECTURE.md` §4). Map and mode fields, bots, match lifecycle and desync measurement join the
  scenario schema with M2-1/M3-1/M3-2 and M4-2.

## 3. What makes a good test here

- Tests assert behaviour from the feature contract's acceptance criteria, not implementation details.
- Every bug fix adds a regression test that fails before the fix (Claude must show the failing run in the PR).
- Bots used in tests are seeded; no wall-clock randomness in Simulation.
- No test may depend on network access to the internet.

## 4. Real devices

Minimum device matrix (finalise at M2 from benchmarks — Open decision O2):

| Tier | Android example class | iOS example class |
|---|---|---|
| Low (min supported) | 4 GB RAM, mid-2021 chipset | Oldest iPhone on supported iOS |
| Mainstream | 6–8 GB RAM, 2023 mid-range | 2–3 generations old |
| High | Current flagship | Current generation |

Local devices on the owner's desk are fine for M1 spikes; from M5 the Release tier uses a device farm so that
releases need no human.

## 5. Things automation cannot fully judge

Gameplay feel, fun, art quality and audio mix. Automation checks proxies (input latency, recoil consistency, frame
pacing, crash rates). The recommended 10-minute owner playtest at M2–M5 exits covers the rest (see `ROADMAP.md`).
