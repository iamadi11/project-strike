# Product Specification — Project Strike

Status: v2.0 (consolidated). Owner decisions are marked **[Decided]**. Items still open are marked **[Open]**
and must not be implemented until decided (record decisions as ADRs).

## 1. Vision

A premium-feeling mobile shooter that **starts fast, works offline, plays great solo, and lets friends start a
Wi-Fi party without accounts or internet** — without a multi-gigabyte download.

Inspirations (feel only — never names, assets, UI or likeness): Mini Militia's instant local play, PUBG Mobile's
gunplay and gyro controls, COD Mobile's polish.

## 2. Core decisions

| Topic | Decision |
|---|---|
| Platforms | Android + iOS **[Decided]** |
| Orientation | Landscape only **[Decided — default]** |
| Perspective | First-person and third-person, switchable **[Decided]** |
| Room size | Up to 8 players **[Decided]** |
| Hosting (v1) | Phone host and PC host on LAN **[Decided]**; dedicated/cloud servers post-v1 |
| Internet | Not required for v1. Online multiplayer after v1.0 **[Decided]** |
| Visual style | Semi-realistic, mobile-optimised **[Decided]** — see ADR-0008 |
| Monetization | Free at launch, architecture cosmetic-ready **[Decided]** — see ADR-0011 |
| Priority | Quality over speed, within the lean MVP scope **[Decided]** |
| Solo focus | Instant bot matches + skill challenges first; short missions later **[Decided — default]** |

## 3. MVP (v1.0) scope — Lean **[Decided]**

**In v1.0**
- Training Ground (targets, recoil practice, gyro calibration, weapon testing).
- Offline bot matches: Team Deathmatch and Free-for-All, 3 difficulty levels, bot personalities.
- 5+ skill challenges with local best scores.
- LAN multiplayer: Quick LAN Party, room browser, manual IP join, up to 8 players, TDM + FFA, rematch.
- Phone host and PC host (Windows/macOS/Linux player-host build).
- 1 compact multiplayer map + 1 training map in the core install; 1 additional map as a downloadable pack.
- 3 weapons (assault rifle, SMG, marksman rifle) with attachments limited to optics.
- Progression (local, guest profile): player XP/levels, weapon mastery, ~10 achievements, daily/weekly challenges,
  cosmetic unlocks.
- Device Capability Profiler v1, quality presets (Recommended / Performance / Quality), content-pack recommendations.
- Accessibility basics: remappable/resizable HUD, left-handed layout, colour-blind-safe indicators, subtitles.
- Crash reporting and privacy-conscious analytics (opt-in where required).

**After v1.0 (in order)**: online play (accounts, relay, matchmaking, cloud save) → dedicated servers →
Capture the Flag → compact 8-player Battle Royale → short missions → seasons & optional cosmetics → live ops.

## 4. Player experience requirements

- **Time to gameplay:** a returning player reaches a match in ≤ 30 s from cold start on a mainstream device.
- Home screen: **Play** is the dominant action; remembers last mode and loadout; one-tap rematch.
- Match lengths: TDM 5 min, FFA 5–7 min (tunable data).
- Results screen: short summary first (K/D/A, accuracy, XP, unlocks), details on demand.
- No forced long animations, no punitive streaks, no energy systems, no interrupting ads.
- Clear states for connection, discovery, downloads and errors — every failure has a human-readable reason and a
  next step (e.g. "Your router blocks device-to-device traffic (client isolation). Try a phone hotspot.").

## 5. Gameplay

- Movement: walk, sprint, crouch, jump, slide (post-MVP), controlled acceleration/friction; server-validated.
- Weapons: data-driven definitions (fire mode, rate, magazine, reload, damage falloff, recoil pattern, spread,
  ADS time). Hitscan for bullets in v1 (with server-side lag compensation); projectiles for grenades (post-MVP).
- Camera: FP and TP rigs over one simulation; TP camera collision and peek rules must not reveal information the
  FP view couldn't (documented visibility rule).
- Input: touch + gyro + controller feed one aim pipeline. Settings: gyro off/scope-on/always-on, per-optic
  sensitivities, camera/ADS sensitivities, invert Y, aim acceleration, calibration, export/import profiles.
- Bots: utility-AI/behaviour-tree, configurable reaction time, accuracy and perception; personalities
  (aggressive, defensive, flanker, marksman, beginner, expert). Bots are fair, never omniscient. Seeded for tests.

## 6. Progression and retention

- XP rewards participation and objectives, not only kills.
- Weapon mastery unlocks cosmetics only. **Progression never grants competitive advantage.**
- Offline/LAN progression is earned locally with caps and anti-abuse rules; reconciliation rules for future online
  accounts are defined in `docs/ARCHITECTURE.md` §7 before online launches.
- Weekly activity track instead of daily login streaks.

## 7. Social

- Guest profile by default; no account needed for offline/LAN.
- Room passwords, ready status, team selection, recent players, preset quick messages.
- Online-only (post-v1): friends, invites, report/block/mute, moderation.

## 8. Lightweight by design

- Core install target: **≤ 400 MB** (validated in M2; budget in `quality/baselines.json`).
- Optional packs: extra maps, HD textures, enhanced effects, audio packs, cosmetics. Pause/resume/cancel/remove;
  Wi-Fi only by default; show size and free space before download.
- Recommendations are advisory and explained; the player can override when technically supported.

## 9. Success metrics (tracked, not gated)

D1/D7/D30 retention, time-to-first-match, match completion rate, solo vs LAN share, crash-free sessions (≥ 99.5%),
ANR rate (< 0.47% Play threshold), room join success rate, pack download abandonment.

## 10. Open decisions

| # | Question | Needed by |
|---|---|---|
| O1 | Game title and branding (trademark search required) | M6 |
| O2 | Minimum supported devices (set from M2 benchmark data) | M2 exit |
| O3 | Engine + networking confirmed (Bevy + lightyear, or fallback Godot + gdext) — decided by Spikes A/B | M1 exit |
| O4 | Crash reporting/analytics provider (Sentry free tier vs self-hosted vs Firebase Crashlytics) | M2 |
| O5 | Age rating target and regions for launch | M6 |
