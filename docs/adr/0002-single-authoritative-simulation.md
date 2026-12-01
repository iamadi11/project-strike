# ADR-0002: One server-authoritative simulation for all modes; no host migration in v1

- Status: Accepted
- Date: 2026-12-01

## Context
Solo, LAN phone host, LAN PC host and later online/dedicated must behave identically; separate implementations
would diverge and double the test burden.

## Decision
Solo runs an in-process server with bots. All modes share `strike-sim` and the `strike-proto` protocol. The host/server
decides all outcomes; clients predict and present. If the host leaves, the match ends with results so far.

## Alternatives considered
- Peer-to-peer lockstep — needs determinism PhysX doesn't provide across devices.
- Client-authoritative hits — trivially cheatable, inconsistent outcomes.
- Host migration in v1 — large complexity multiplier for a rare case in local play.

## Consequences
Phone hosts carry server load (perf budget, PC-host option). LAN hosts can still cheat ("friends mode");
competitive play waits for dedicated servers.

## Reversal
Host migration can be added later behind the same interfaces.
