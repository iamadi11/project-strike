# Dependencies Register

Every third-party crate, tool and GitHub Action must be listed before use, with a free license (ADR-0012).
`cargo deny check` enforces licenses/advisories for crates; Claude keeps this table in sync (G5.dependencies).

| Name | Version (pinned) | License | Used by | Reason | Added (PR) |
|---|---|---|---|---|---|
| Rust toolchain | stable, pinned in `rust-toolchain.toml` at M0 | MIT/Apache-2.0 | all | Language | — |
| bevy | 0.19.x (pin exact at M0) | MIT/Apache-2.0 | strike-game, strike-client, apps | Engine (ADR-0001) | — |
| lightyear | 0.29.x (matching Bevy 0.19) | MIT/Apache-2.0 | strike-net | Networking (ADR-0003) | — |
| avian3d | version matching Bevy 0.19 | MIT/Apache-2.0 | strike-game | Physics | — |
| mdns-sd | latest at M1 | MIT/Apache-2.0 | strike-net | LAN discovery | — |
| bevy_enhanced_input | matching Bevy 0.19 | MIT/Apache-2.0 | strike-input | Input actions | — |
| serde / ron / bitcode | latest | MIT/Apache-2.0 | proto, data | Serialization | — |
| rand_chacha | latest | MIT/Apache-2.0 | strike-sim | Seeded RNG | — |
| proptest / insta / criterion | latest (dev) | MIT/Apache-2.0 | tests | Testing | — |
| GitHub Actions (checkout, cache, etc.) | pinned to commit SHA | MIT | CI | CI | — |
