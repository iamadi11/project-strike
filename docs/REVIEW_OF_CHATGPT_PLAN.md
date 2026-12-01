# Review of the original ChatGPT design discussion

Source: "Create LAN Shooter Game" conversation (20 messages, Dec 2026). This repository (spec v2.0) consolidates
it. This file records what was wrong or missing and how v2.0 resolves each point, so future agents understand why
the rules look the way they do.

## Resolution table

| # | Shortcoming in the original | Severity | Resolution in v2.0 |
|---|---|---|---|
| 1 | **Contradictory release authority**: three appended `AGENTS.md` sections require human approval / forbid AI publishing; the final section makes CI promote with no human | Critical | Single `AGENTS.md`; CI is the release authority; contradictory clauses removed (ADR-0005) |
| 2 | **Four incompatible roadmaps** (M0–M11 multiplayer-first, P0–P5 solo-first, device intelligence at P0/P1, AI-infra-first) | High | One roadmap `ROADMAP.md` M0–M10 with exit criteria |
| 3 | **Four different repo layouts** and doc locations | Medium | One layout in `ARCHITECTURE.md` §3; ADR-0004 |
| 4 | **"Online" decision misread** — owner chose "LAN first, online later"; blueprint scoped cloud backend & dedicated servers into v1 | High | Online moved post-v1 (M8+) |
| 5 | **Unanswered decisions treated as made** (visual style, monetization, solo focus, orientation, repo structure, autonomy level) | High | Owner decided style/monetization/MVP/governance; defaults recorded for the rest; `PRODUCT.md` §10 lists still-open items |
| 6 | **Judge can be edited by the judged**: Claude could modify CI workflows, thresholds, hooks and `AGENTS.md` on `dev`, and CI then judges with Claude's rules | Critical | Protected paths + CODEOWNERS + ratchet + release workflow runs from `main` (ADR-0006) |
| 7 | **`dev` unprotected** ("Claude-controlled"), so "merge after verification" was self-attested | Critical | `dev` protected; merges only via required checks + auto-merge |
| 8 | **Every gate on every change** (incl. battery/thermal/device farm) — hours and money per PR | High | Three tiers: PR / Nightly / Release (`QUALITY_GATES.md`) |
| 9 | **Fail-closed with gates for non-existent systems** would block everything in month 1 | High | Milestone-based gate activation matrix |
| 10 | **"Automatic rollback" of mobile releases** — not possible for installed binaries | High | Staged rollout + auto-halt + kill switches + fix-forward (ADR-0009) |
| 11 | **Repair inside the release pipeline** would need production credentials for an editing agent | High | Release pipeline never edits code; failed RC → `fix/*` task |
| 12 | **`./strike` never specified**; proposed building a custom "AutonomousEngineering" platform as code | High | `strike` = thin CLI over headless Claude Code + skills + hooks + GitHub Actions (`AI_OPERATIONS.md`) |
| 13 | **"Independent" review by the same model** with shared context | Medium | Fresh-context reviewer with diff-only input; advisory, gates binding |
| 14 | **Engine-in-CI realities missing** (license activation, macOS runner for iOS, slow editor tests) | Medium | Moved to Rust/Bevy (no license activation; headless `cargo` tests); iOS on self-hosted Mac, nightly/release only |
| 15 | **AI editing engine scene/prefab files** is error-prone; not addressed | High | Code-first Rust; art via Blender glTF (ADR-0010) |
| 16 | **"Deterministic replays"** assumed; PhysX isn't cross-device deterministic | Medium | Server authority; reproducibility defined per build/platform |
| 17 | **Scope vs owner's limited time** — 5 modes, 3 hosting modes, backend, BR, seasons, DLC, AI platform in plan | High | Lean MVP (ADR-0007) |
| 18 | **COD-quality realistic art** assumed achievable by AI | High | Semi-realistic style + curated packs + budgets (ADR-0008) |
| 19 | **No cost estimate** | Medium | `COSTS_AND_PREREQUISITES.md` |
| 20 | **No store/legal compliance** (age rating, privacy labels, data safety, DPDP/GDPR/COPPA) | High | `SECURITY_PRIVACY_COMPLIANCE.md`, M6 exit |
| 21 | **Trademark/IP risk** — PUBG/COD/Mini Militia named as references | Medium | Explicit prohibition + asset provenance log |
| 22 | **Balance rule conflict**: "AI never changes balance" vs owner asking for balance changes | Low | AI can't change balance on its own initiative; owner requests allowed |
| 23 | **Version mismatch between LAN peers** not specified concretely | Medium | Join handshake with protocol/data/content hash checks (`NETWORKING.md` §3) |
| 24 | **No crash-reporting/analytics provider chosen** | Low | Open decision O4 (M2) |
| 25 | **`AGENTS.md` grew by appending** — long, duplicative, contradictory; `CLAUDE.md` would duplicate it | Medium | Short `AGENTS.md` + `CLAUDE.md` imports it (`@AGENTS.md`); details in `docs/` |
| 26 | **"Not applicable" decided ad hoc** by agents/feature contracts | Medium | N/A only via `gates.yaml` (governance) |
| 27 | **Test weakening detection** was a rule, not a mechanism | High | `G0.test-integrity` check (counts, ignores, deletions) |
| 28 | **Fun/feel cannot be automated**; plan implied zero human input ever | Medium | Recommended 10-min owner playtest at M2–M5 exits; doesn't block routine releases |

| 29 | **Paid/closed toolchain assumed**; owner wants free + modern (Rust) | High | Free Rust stack: Bevy, lightyear, Avian, Blender, CC0 assets (ADR-0001, ADR-0012, `FREE_TOOLCHAIN.md`) |

## What the original got right (kept)

Server-authoritative single simulation; LAN-first differentiator; gyro pipeline design; data-driven weapons;
StrikeTestLab concept; device profiler / recommendation / rendering separation; gameplay parity invariant;
lightweight core + optional packs; anti-manipulative retention philosophy; "not executed ≠ passed";
release-candidate snapshot; 3-attempt repair limit; no host migration in v1; spikes before production.
