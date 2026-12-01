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

A headless harness that runs from the command line (`just lab <suite>`, crate `strike-lab`):

- Starts a server (in-process or separate headless process) and N simulated clients (bots driving real input
  intents through the real protocol over loopback sockets).
- Network impairment layer in the transport adapter: latency, jitter, loss, duplication, reordering, bandwidth cap,
  disconnect/reconnect.
- Scenario DSL (YAML) — example:

```yaml
scenario: tdm-8p-lossy
map: compact_01
mode: tdm
seed: 1234
clients: 8
network: { latency_ms: 100, jitter_ms: 30, loss_pct: 2 }
duration_s: 300
assert:
  - no_server_exceptions
  - match_completes
  - score_consistent_across_clients
  - no_desync_corrections_over: { units: 0.5, max_count: 20 }
  - server_tick_ms_p95_below: baseline.server_tick_ms_p95_8_players
```

- Records per run: seed, inputs, server event log, client corrections, perf counters, logs → `reports/striketestlab/<run>/`.
- **Replay:** re-run a recorded input log against the same build to reproduce a failure (same build/platform; see
  determinism note in `ARCHITECTURE.md` §4).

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
