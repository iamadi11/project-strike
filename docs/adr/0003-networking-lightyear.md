# ADR-0003: Networking — lightyear (provisional)

- Status: **Proposed** — Accepted when Spike B passes (M1 exit)
- Date: 2026-12-01

## Context
Need: server authority, client prediction with rollback, interpolation, listen-server (phone host) and dedicated
server, UDP on LAN, later relay/WebTransport; free license; Bevy-native.

## Decision (provisional)
**lightyear** (MIT/Apache; built on bevy_replicon for replication) with UDP transport. Version must match the pinned
Bevy: **lightyear 0.31.0 ↔ Bevy 0.20.1** (verified 2026-12-01 from crates.io dependency metadata,
`https://crates.io/api/v1/crates/lightyear/0.31.0/dependencies`; lightyear 0.28–0.30 target Bevy 0.19). LAN discovery is ours: `mdns-sd` + UDP broadcast fallback + manual IP/QR.
All usage confined to `strike-net`.

## Spike B pass criteria
4 physical devices (≥ 1 Android, ≥ 1 iPhone), phone host, discovery + join < 3 s, 10-minute match, corrections within
tolerance, server tick p95 within budget, clean reject on version mismatch, works on a phone hotspot.

## Alternatives
bevy_replicon + bevy_replicon_renet + own prediction (bevy_replicon_snap / bevy_rewind); if on Godot fallback:
Godot high-level multiplayer (ENet) with prediction implemented over `strike-sim`.

## Reversal
Contained to `strike-net` if the boundary holds.
