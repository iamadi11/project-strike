# Device Intelligence, Adaptive Rendering and Content Delivery — Project Strike

Three separate responsibilities, tested independently:

| System | Decides | Never decides |
|---|---|---|
| **Device Capability Profiler** | What the device *can* do | What to install or how to render |
| **Recommendation Engine** | What is *sensible* to install/enable | Gameplay rules |
| **Adaptive Rendering** | *How* to render within the chosen profile | Anything affecting gameplay outcomes |

Principle: **build once, scale intelligently** — everyone plays the same game; installation, rendering and optional
content adapt to the device and the player's choices.

## 1. Device Capability Profiler (`strike-device`)

Profile (versioned JSON, cached; recomputed on OS/app/GPU-driver change or on request):

| Field group | Source | Confidence label |
|---|---|---|
| Platform, OS, model, GPU name, graphics API, RAM, display, refresh rates | `SystemInfo`, `Screen`, platform APIs | `reported` |
| Feature support (compute, texture formats, MSAA, instancing) | Runtime capability checks | `verified` |
| CPU/GPU score, sustained performance | ~20 s benchmark scene (first run, then on demand) | `measured` |
| Thermal state, memory pressure, battery | Runtime monitoring (iOS `thermalState`, Android Thermal API/ADPF where available) | `runtime` |
| Free storage | Platform API | `runtime` |
| Anything unavailable | — | `unknown` → conservative fallback |

Rules: never infer feature support from model names or marketing specs; no private/undocumented APIs; benchmark is
skippable, interruptible, and never repeated needlessly.

**Device tiers** (`Low`, `Mainstream`, `High`) are defined from **measured** M2 benchmark data on the device matrix,
not guessed. The tier table lives in `assets/data/device_tiers.ron` and is
ratcheted like baselines.

## 2. Recommendation Engine

Inputs: profile, free storage, installed content, pack manifests (size, dependencies, min tier, memory estimate),
player preferences, network type. Outputs: per-pack `recommended | optional | not_recommended | required_for_selection`
with a plain-language reason and the size/storage impact.

- Advisory, never coercive: the player may install any technically supported pack.
- `unknown` capability → offer an optional quick compatibility test instead of guessing.
- v1 is rule-based. Telemetry-informed recommendations only after enough opt-in aggregate data (post-v1).

## 3. Adaptive Rendering (`strike-render`)

Profiles: **Recommended** (auto), **Performance** (stable frame pacing first), **Quality** (fidelity within tested
limits), plus manual overrides with explained trade-offs.

Techniques per tier (each must document cost, supported devices, fallback, test): URP quality settings, dynamic
resolution, LOD + occlusion culling, GPU instancing / SRP Batcher, ASTC textures with per-tier resolution,
shadow distance/cascades, particle budgets, post-processing toggles, frame-rate cap (30/60/90/120), object pooling.
Compute-shader paths only when verified supported and measured beneficial.

Runtime scaling may lower non-competitive settings under thermal/perf pressure, with hysteresis to avoid flicker.

### Gameplay parity invariant (tested: `GameplayParityTests`)

Across all profiles and tiers, identical: damage, fire rate, recoil, spread, movement speed/acceleration, hitboxes,
collision geometry, server simulation, competitive input semantics, and **gameplay-critical visibility** — foliage,
smoke and shadows that hide players must be identical (or absent) on all tiers; higher tiers may add only
non-occluding detail.

Lower frame rates add input latency; mitigate with input sampling, frame pacing and prediction, and measure
(input-to-photon latency per tier in G4.device-perf).

## 4. Content Delivery (`strike-content`)

- **Core install** (complete game): code, input, cameras, starter character + 3 weapons, essential audio/animations,
  training map, 1 multiplayer map, bots, UI, diagnostics. Budget: `core_install_size_mb`.
- **Optional packs**: maps, HD textures, enhanced effects, audio/voice, cosmetics, (later) missions.
- Built as versioned asset packs (Bevy asset sources/processed assets in a zip/folder per pack; evaluate Play Asset Delivery and Apple Background Assets at M5); remote catalog + **manifest** per pack: `packId`, `version`, `sha256`, `size`,
  `dependencies`, `minTier`, `estimatedMemoryMb`, `gameplayCritical: bool`.
- Downloads: background, pause/resume/cancel, Wi-Fi only by default, resumable with integrity check before activation,
  atomic install (never leaves a half-installed pack active), safe removal (never removes required content).
- Multiplayer: `gameplayCritical` packs must hash-match the host to join (handshake in `NETWORKING.md` §3).
  Cosmetic/visual packs may differ provided they don't change visibility or collision.
- Store-level delivery: evaluate Play Asset Delivery (install-time/fast-follow/on-demand) and Apple On-Demand
  Resources/Background Assets vs our own CDN at M5 (ADR to be written then).

## 5. Tests

Unknown hardware handling; feature fallbacks; benchmark repeatability (variance bound); low memory; thermal
throttling over 60 min (G4.soak); low storage; interrupted/corrupted downloads; stale manifests; dependency
resolution; pack removal safety; multiplayer content mismatch; gameplay parity across profiles; per-tier performance.
