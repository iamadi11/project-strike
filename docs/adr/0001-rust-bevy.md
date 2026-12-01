# ADR-0001: Rust + Bevy, with an engine-agnostic simulation crate and a Godot fallback

- Status: **Proposed** — Accepted when Spike A (and B for networking) pass at M1 exit
- Date: 2026-12-01
- Owner requirement: modern stack, Rust preferred, everything free to develop

## Context
Candidates evaluated (Dec 2026):

| Option | Cost | Rust | Mobile 3D maturity | AI-maintainability | Notes |
|---|---|---|---|---|---|
| **Bevy** (0.20.1 pinned at M0) | Free, MIT/Apache | Native | Medium — Android/iOS supported, fewer shipped mobile 3D titles | Excellent: everything is code, compiler catches mistakes | Breaking release every ~3–4 months; no editor; no cross-platform gyro crate |
| **Godot 4.6 + godot-rust (gdext)** | Free, MIT/MPL | Via bindings | Good — mobile focus in 4.5/4.6, Jolt physics default, built-in gyro | Good: text scenes, editor | Two languages/runtimes; gdext mobile export documented but less exercised |
| Unreal Engine 5.8 | Free until US$1M lifetime gross, then 5% | No (C++) | High fidelity, heavy builds | Poor for AI (C++/Blueprints, huge editor) | Conflicts with "lightweight" goal |
| Unity 6.3 | Free under US$200K revenue/funding | No (C#) | Very mature | Medium (scene/prefab YAML) | Not open source; owner prefers Rust |

## Decision
- **Primary: Rust + Bevy**, one pinned version across the workspace: **Bevy 0.20.1** (see *Version pin* below).
- **Hedge:** all gameplay rules live in `strike-sim`, a plain-Rust crate with no engine dependency. If Bevy fails
  Spike A/B, the client is rebuilt on **Godot + gdext** while `strike-sim`, `strike-proto`, `strike-data` and the
  headless server are kept.

## Version pin (verified 2026-12-01, M0-7)
The spec draft assumed Bevy 0.19 + lightyear 0.29. Re-checked against crates.io on 2026-12-01; all three now
support Bevy 0.20, so the pin moves to the newest common version:

| Crate | Pinned | Bevy requirement (from crates.io dependency metadata) | License |
|---|---|---|---|
| bevy | `=0.20.1` (released 2026-10-28; newest stable) | — | MIT OR Apache-2.0 |
| lightyear | `=0.31.0` (2026-10-21; newest) | `bevy_app ^0.20`, `bevy_ecs ^0.20` | MIT OR Apache-2.0 |
| lightyear_avian3d | `=0.31.0` | `avian3d ^0.8`, `bevy_* ^0.20` | MIT OR Apache-2.0 |
| avian3d | `=0.8.0` (2026-10-20; newest) | `bevy ^0.20` | MIT OR Apache-2.0 |
| Rust toolchain | `1.100.1` (stable, 2026-11-25) | Bevy 0.20.1 / lightyear 0.31.0 MSRV = 1.97.1 | MIT/Apache-2.0 |

Sources checked: `https://crates.io/api/v1/crates/{bevy,lightyear,avian3d}`,
`https://crates.io/api/v1/crates/lightyear/0.31.0/dependencies`, `.../avian3d/0.8.0/dependencies`,
`.../lightyear_avian3d/0.31.0/dependencies`, `https://static.rust-lang.org/dist/channel-rust-stable.toml`,
and the Bevy `v0.20.1` tag's `examples/mobile` (basis for `apps/mobile`). lightyear 0.29/0.30 and avian3d 0.7 are
Bevy-0.19-only. The workspace compiles lightyear + avian3d against the pinned Bevy in `strike-net`/`strike-game`
so resolution is proven by `cargo check`, not just by metadata.

## Spike A pass criteria (M1)
On a mainstream Android phone and an iPhone: 3D test arena with 8 animated characters, FP/TP camera, touch + gyro
aim, hitscan rifle; ≥ 60 FPS p50, ≥ 45 FPS p1-low over 10 min on mainstream Android; APK/IPA core < 150 MB at this
stage; gyro latency acceptable; app survives background/resume.

## Consequences
- Free toolchain end-to-end; no license activation in CI; headless tests via `cargo`.
- We own a small gyro bridge (Android NDK sensors, iOS CoreMotion) and mobile packaging glue.
- Bevy upgrades are scheduled, ADR-gated chores.

## Reversal
Switch client to Godot+gdext (planned path above), or to Unity/Unreal (larger rewrite; sim crate logic must be ported).
