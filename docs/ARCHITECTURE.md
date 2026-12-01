# Architecture — Project Strike

Status: v3.0 (Rust stack). This is the **only** architecture document; subsystem docs (`NETWORKING.md`,
`DEVICE_AND_CONTENT.md`, `TESTING.md`) extend it and must not contradict it.

## 1. Principles

1. One gameplay simulation, many hosting configurations.
2. Server-authoritative outcomes; clients predict and present.
3. Simulation independent from presentation (rendering, audio, UI, camera) **and from the engine**.
4. Gameplay parity across hardware; rendering scales, rules don't.
5. Everything versioned: protocol, saves, content manifests, configuration.
6. Small crates with compiler-enforced boundaries so AI agents can change one area safely.
7. Code-first: the game is plain Rust code + data files. No binary/opaque scene files edited by hand.
8. **Free and open source toolchain only** (ADR-0012). No paid engine, plugin or service is required to develop.

## 2. Technology baseline

| Layer | Choice | License | Status |
|---|---|---|---|
| Language | Rust (stable, pinned in `rust-toolchain.toml`) | MIT/Apache-2.0 | ADR-0001 |
| Engine | **Bevy** (pin one release; currently 0.20.1 — newest Bevy supported by lightyear 0.31 and avian3d 0.8) | MIT/Apache-2.0 | ADR-0001 — confirmed by Spike A |
| Fallback engine | Godot 4.6+ with godot-rust (gdext), reusing `strike-sim` | MIT / MPL-2.0 | Only if Bevy fails Spike A/B |
| Rendering | Bevy PBR renderer (wgpu → Vulkan on Android, Metal on iOS) with tiered quality | — | — |
| Physics | Avian 3D (ECS-native; lightyear integration) — Rapier as alternative | MIT/Apache-2.0 | Spike A |
| Networking | **lightyear** (server authority, prediction, rollback, interpolation) on UDP | MIT/Apache-2.0 | ADR-0003 — confirmed by Spike B |
| LAN discovery | `mdns-sd` (pure-Rust mDNS/DNS-SD) + UDP broadcast fallback + manual IP/QR | MIT/Apache-2.0 | Spike B |
| Input | Bevy input + `bevy_enhanced_input`; **gyro via own thin platform bridge** (Android NDK sensors, iOS CoreMotion via objc2) | — | Spike A (no mature cross-platform crate exists) |
| Audio | Bevy audio (or `bevy_kira_audio` if needed) | MIT/Apache-2.0 | — |
| UI | `bevy_ui` for game UI; `bevy_egui` for dev/diagnostic tools only | MIT/Apache-2.0 | — |
| Assets | Blender → glTF 2.0 (`.glb`); KTX2/Basis textures; Skein for Bevy components authored in Blender | GPL (tool only) | ADR-0010 |
| Mobile packaging | Bevy's official mobile example structure (Android Gradle + cargo-ndk; Xcode project for iOS) | — | M0 |
| Tests | `cargo nextest`, `proptest`, `insta`, `criterion`, StrikeTestLab (Rust crate) | MIT/Apache-2.0 | — |
| Quality | `rustfmt`, `clippy -D warnings`, `cargo-deny`, `cargo-llvm-cov`, `cargo-machete`, `gitleaks` | free | — |
| Task runner | `just` (Justfile) | CC0 | — |
| CI | GitHub Actions on GitHub-hosted runners: ubuntu-24.04 + macos-26 for iOS (public repo = free) | — | ADR-0005, ADR-0014 |
| Backend (post-v1) | Rust (axum + sqlx + PostgreSQL) | MIT/Apache, PostgreSQL License | deferred |

Bevy ships breaking releases every ~3–4 months. **Rule:** pin one Bevy version for the whole workspace; upgrade only
via an ADR, in a dedicated PR, after lightyear/avian support the new version, with the full Nightly tier green.
Claude must read the pinned version's docs/examples (vendored via `cargo doc`, `~/.cargo/registry` sources) rather
than rely on memory of older Bevy APIs.

## 3. Workspace and crate boundaries

```
project-strike/
├── Cargo.toml                 workspace; [workspace.dependencies] pins every version
├── rust-toolchain.toml
├── Justfile                   all commands: just test | lint | build-android | build-ios | build-server | lab <suite>
├── crates/
│   ├── strike-sim/            ★ pure gameplay rules. NO bevy, NO IO, NO platform. Deterministic per build.
│   │                            movement, weapons, damage, health, inventory, match rules, bot brain, progression rules
│   ├── strike-proto/          versioned network messages + content IDs + PROTOCOL_VERSION (serde, bitcode)
│   ├── strike-data/           data schemas (weapons, modes, maps, bots) loaded from RON files, validated
│   ├── strike-net/            lightyear setup, replication, prediction, lag compensation, discovery, handshake
│   ├── strike-game/           Bevy plugins wiring sim ↔ ECS: systems, components, server + client app builders
│   ├── strike-client/         presentation: cameras FP/TP, animation, VFX, audio, HUD, menus, settings UI
│   ├── strike-input/          touch, gamepad, gyro → AimIntent/MoveIntent (platform bridges behind a trait)
│   ├── strike-device/         capability profile, benchmark, recommendations
│   ├── strike-render/         quality profiles, adaptive scaling, feature detection
│   ├── strike-content/        pack manifests, downloads, integrity, storage, compatibility
│   ├── strike-progress/       local profile store, XP/mastery/achievements persistence (rules live in strike-sim)
│   ├── strike-diag/           diagnostics overlay, telemetry events, crash hooks, perf counters
│   └── strike-lab/            StrikeTestLab: headless server + N simulated clients, impairment, scenarios, reports
├── apps/
│   ├── mobile/                Android (Gradle) + iOS (Xcode) shells → strike-client
│   ├── desktop/               PC player-host / dev client
│   └── server/                headless dedicated/PC server (no renderer)
├── assets/                    .glb, KTX2, audio, RON data (Git LFS for binaries)
├── art-src/                   .blend sources (Git LFS) + export scripts (Blender CLI, headless)
├── quality/                   gates.yaml, baselines.json, protected-paths.txt
├── tools/ci/                  gate runner + integrity checks (Python 3 stdlib only)
├── docs/                      specs, ADRs, contracts
└── strike                     owner-facing CLI
```

### Dependency rules (enforced by Cargo + `tools/ci/check_boundaries.py` reading `cargo metadata`)

```
strike-sim      → (std, glam, serde, rand_chacha) only — never bevy, lightyear, IO
strike-proto    → strike-sim types, serde
strike-data     → strike-sim, serde, ron
strike-net      → strike-proto, strike-sim, lightyear, mdns-sd
strike-game     → strike-sim, strike-data, strike-net, bevy, avian
strike-client   → strike-game, strike-input, strike-render, strike-device, strike-content, strike-progress, strike-diag
apps/server     → strike-game (headless features only), strike-diag
strike-lab      → strike-game, strike-net, strike-sim
nothing depends on strike-client or apps/*
```

- `strike-sim` is plain Rust: unit-testable in milliseconds, reusable by any engine (this is the engine hedge),
  property-tested, and the place where 80% of gameplay correctness lives.
- Presentation reads simulation state; it never writes it.
- Gameplay code never touches sockets; only `strike-net` does.
- `#![forbid(unsafe_code)]` everywhere except `strike-input` platform bridges (audited, documented).

## 4. Simulation model

- Fixed tick **30 Hz** on the server (validate in Spike B/C); client render 60 FPS (30 floor, 90/120 optional).
- Inputs tagged by tick. Local player: prediction + rollback reconciliation (lightyear). Remote: interpolation
  (~100 ms buffer).
- Hits: hitscan on the server with **lag compensation** (rewind hitboxes to shooter's view tick, cap ~200 ms).
  Client shows predicted feedback; kill confirmations only from the server.
- Determinism: `strike-sim` uses fixed-step math and seeded RNG (`rand_chacha`); Avian's determinism features where
  available. Reproducibility guarantee = same build + same seed + same recorded inputs → same server event log.
  Cross-device bit-determinism is **not** relied on (server authority covers it).

## 5. Hosting configurations

| Mode | Server runs on | v1 | Notes |
|---|---|---|---|
| Solo/offline | In-process server (same app) | ✅ | Bots server-side; same code path |
| LAN phone host | Host's phone (listen server) | ✅ | Thermal/battery budget |
| LAN PC host | `apps/desktop` or `apps/server` | ✅ | Small native binary, no install needed |
| Online relay | Player host via relay | post-v1 | — |
| Dedicated | `apps/server` in Linux container | post-v1 | — |

No host migration in v1 (ADR-0002).

## 6. Data and configuration

- Gameplay data in **RON** files under `assets/data/`, schema-validated by `strike-data` in unit tests; data version
  hash included in the join handshake.
- Remote config / kill switches: small signed JSON fetched when online; safe compiled-in defaults offline.
- Saves: versioned (serde) with forward migrations, backup copy, corruption → last good save.

## 7. Progression storage and future reconciliation

- v1: local guest profile, HMAC tamper-evident (deters casual edits only).
- Post-v1: server authoritative for online progression; offline progress uploaded as claims with caps.

## 8. Versioning

| Thing | Scheme | Compatibility rule |
|---|---|---|
| App | SemVer + monotonic build number | — |
| Protocol | `PROTOCOL_VERSION: u32` in `strike-proto` | Exact match in v1 |
| Content packs | `packId@version` + BLAKE3/SHA-256 | Gameplay-critical content must hash-match host |
| Saves | `u32` schema version | Forward migrations, tested |
| Gameplay data | Hash of `assets/data/**` | Must match host |

## 9. Observability

Diagnostics overlay (dev builds + hidden gesture): FPS/frame time, CPU/GPU ms, memory, thermal state, ping/jitter/loss,
tick time, rollback/correction counts, device profile, active quality features, content versions.
Every report: app version, build, commit SHA, device/OS, profile ID, content versions, match ID, protocol version.
Crash reporting via the Sentry Rust SDK (free developer tier) or self-hosted alternative — Open decision O4.

## 10. Risks (top)

| Risk | Mitigation |
|---|---|
| Bevy mobile maturity (perf on mid-range Android, iOS packaging) | Spike A on real devices; `strike-sim` hedge; Godot+gdext fallback |
| No cross-platform gyro crate | Own thin bridge (Android NDK ASensor / iOS CoreMotion) behind `GyroSource` trait; Spike A |
| Bevy breaking releases | Pin version; upgrade ADR; Claude reads pinned sources, not memory |
| lightyear lagging Bevy releases | Bevy upgrades wait for lightyear support |
| LAN discovery restrictions (iOS local network permission, Android 17, client isolation) | mDNS + broadcast + manual IP/QR + hotspot guidance; Spike B |
| Phone host overheating with 8 players | Tick budget, PC-host option, Spike C |
| Art quality vs effort | Semi-realistic CC0/free assets, Blender + Blender MCP, strict budgets (ADR-0008) |
| Gate tampering | Protected paths, CODEOWNERS, ratchet, release from `main` (ADR-0006) |
| Rust compile times slow AI iteration | Workspace split, `mold`/`lld` linker, sccache, `strike-sim` tests don't compile Bevy |
