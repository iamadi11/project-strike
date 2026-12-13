# Dependencies Register

Every third-party crate, tool and GitHub Action must be listed before use, with a free license (ADR-0012).
`cargo deny check` enforces licenses/advisories for crates; Claude keeps this table in sync (G5.dependencies).
Versions verified 2026-12-01 against crates.io (serde_json re-verified 2026-12-08) (`https://crates.io/api/v1/crates/<name>`); see ADR-0001 for the
engine-trio compatibility evidence.

## Rust crates (direct dependencies)

| Name | Version (pinned) | License | Used by | Reason | Added (PR) |
|---|---|---|---|---|---|
| Rust toolchain | 1.100.1 (`rust-toolchain.toml`) | MIT/Apache-2.0 | all | Language; MSRV of Bevy 0.20.1 / lightyear 0.31.0 is 1.97.1 | bootstrap/m0 |
| bevy | =0.20.1 | MIT OR Apache-2.0 | strike-game, strike-client, apps/desktop, apps/mobile | Engine (ADR-0001) | bootstrap/m0 |
| lightyear | =0.31.0 (`std` only for now) | MIT OR Apache-2.0 | strike-net | Networking (ADR-0003); linked at M0 to prove it resolves with Bevy 0.20.1 | bootstrap/m0 |
| avian3d | =0.8.0 (`3d`, `parry-f32`) | MIT OR Apache-2.0 | strike-game | Physics; linked at M0 to prove it resolves with Bevy 0.20.1 | bootstrap/m0 |
| proptest | 1 (1.12.0 locked) | MIT OR Apache-2.0 | strike-sim, strike-proto, strike-data, strike-lab (dev) | Property tests | bootstrap/m0 |
| serde | 1.0.230 (`derive`; 1.0.230 locked — 1.0.229 was yanked upstream, see `reports/maintenance/2026-12-13.md`) | MIT OR Apache-2.0 | strike-data, strike-lab | Typed deserialisation of gameplay data (remote derive onto strike-sim specs) and of StrikeTestLab scenarios/reports. Already in the tree via Bevy: no new crates | feat/gameplay-data |
| ron | 0.12.3 (0.12.3 locked) | MIT OR Apache-2.0 | strike-data, strike-lab | RON parser for `assets/data/*.ron` (ARCHITECTURE.md §6) and for StrikeTestLab scenarios. Same version Bevy 0.20.1 already locks: no duplicate | feat/gameplay-data |
| serde_json | 1.0.157 (1.0.157 locked) | MIT OR Apache-2.0 | strike-lab | StrikeTestLab JSON run reports (docs/TESTING.md §2). Already in the tree via Bevy: no new crates. **1.0.157 is a security floor — do not lower:** RUSTSEC-2026-0649/0650 are patched in `>= 1.0.157` and RUSTSEC-2026-0659 in `>= 1.0.156` (see `reports/maintenance/2026-12-08.md` §1) | feat/striketestlab-skeleton; floor raised claude/fix-deny-advisories |

## Planned (versions checked at M0, added to `[workspace.dependencies]` when first used)

| Name | Version | License | For | Note |
|---|---|---|---|---|
| lightyear_avian3d | =0.31.0 | MIT OR Apache-2.0 | strike-net/strike-game | requires avian3d ^0.8, Bevy ^0.20 |
| mdns-sd | 0.22 | MIT OR Apache-2.0 | strike-net | LAN discovery (M1-3) |
| bevy_enhanced_input | matching Bevy 0.20 — check at M1 | MIT OR Apache-2.0 | strike-input | Input actions |
| bitcode | check at M1 | MIT OR Apache-2.0 | proto | Wire serialization (serde/ron now direct deps, above) |
| rand_chacha | 0.10 | MIT OR Apache-2.0 | strike-sim | Seeded RNG (matches Bevy's rand 0.10) |
| glam | 0.33 | MIT OR Apache-2.0 | strike-sim | Math; same major as bevy_math 0.20 |
| insta / criterion | latest (dev) | Apache-2.0 / MIT OR Apache-2.0 | tests | Snapshots / benches |

Transitive crates are covered by `cargo deny check` (licenses ok on 2026-12-08; two transitive "unmaintained"
notices — chrono via lightyear_core, ttf-parser via winit — are out of our control; see `deny.toml`).
Transitive pins changed for advisories are recorded in the maintenance report that changed them, not here:
`pin-project-lite 0.2.18 → 0.2.19` (yanked upstream) in `reports/maintenance/2026-12-08.md` §1.

## Tools (developer machine / CI, not shipped)

| Name | Version | License | Reason |
|---|---|---|---|
| just | 1.59.0 | CC0-1.0 | Task runner |
| cargo-nextest | 0.9.151 | MIT OR Apache-2.0 | Test runner |
| cargo-deny | 0.20.2 | MIT OR Apache-2.0 | Licenses/advisories |
| cargo-ndk | 4.1.2 | MIT OR Apache-2.0 | Android builds |
| gitleaks | 8.30.1 (sha256-verified in CI) | MIT | Secret scan |
| typos-cli | 1.52.0 | MIT OR Apache-2.0 | Spell check |
| actionlint | 1.7.12 | MIT | Workflow lint (local) |
| Gradle wrapper | 8.6 (from Bevy v0.20.1 example; validated by `gradle/actions/wrapper-validation`) | Apache-2.0 | Android packaging |
| Android Gradle Plugin / GameActivity | 8.4.0 / 4.4.0 (Bevy example versions) | Apache-2.0 | Android packaging |

## GitHub Actions (pinned to commit SHA)

| Action | Version | SHA | License |
|---|---|---|---|
| actions/checkout | v7.0.1 | 3d3c42e5aac5ba805825da76410c181273ba90b1 | MIT |
| actions/cache | v6.1.0 | 55cc8345863c7cc4c66a329aec7e433d2d1c52a9 | MIT |
| actions/upload-artifact | v7.0.2 | cf430e030ddbb5b0abf93d22962f4752f3646cd9 | MIT |
| actions/download-artifact | v8.0.2 | 9000827ccba6bdab643e8b6fd33ac0654aef8333 | MIT |
| actions/setup-java | v6.3.0 | d1374f8ac74474200d16ef8ecee22c7ae7a51880 | MIT |
| actions/create-github-app-token | v3.4.0 | f418cff399f7aef4c2f0ad47e25ca7a6abbdd6fc | MIT |
| taiki-e/install-action | v2.90.11 | 073e1fd0bc889c9aee68dbaaa927cde1b5653a83 | Apache-2.0 OR MIT |
| gradle/actions (wrapper-validation) | v6.4.1 | 8da46b539cd8fe6ab27ca75128919a18d757604c | MIT |
