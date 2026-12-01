# Roadmap — Project Strike

One roadmap. It replaces the four separate orderings from the original discussion (M0–M11, P0–P5,
"device intelligence at P0/P1" and "AI infrastructure first"). Milestones are **exit-criteria driven**, not dated.

The current milestone lives in `quality/gates.yaml` (`current_milestone`). Advancing it activates more gates
(see `docs/QUALITY_GATES.md`). Advancing requires every exit criterion to be met with evidence in
`reports/milestones/<M>.md`. Moving *backwards* is a governance change (owner approval).

| # | Milestone | Goal | Key exit criteria |
|---|---|---|---|
| **M0** | Foundation & governance | Repo, CI, branch protection, Rust workspace skeleton | Branch protection on `main`/`dev` verified; CODEOWNERS active; PR tier runs green on the empty workspace; Android + headless server build compile in CI; `./strike status` works |
| **M1** | Technical spikes | Prove the risky assumptions before building content | **Spike A** gameplay feel: move/aim/shoot on a real phone at 60 FPS; **Spike B** LAN: 4 physical devices (Android+iOS mixed) discover, join, play 10 min; engine (ADR-0001) and networking (ADR-0003) → *Accepted*, or switch to the Godot+gdext fallback; **Spike C** same match runs on phone host, PC host, headless server with identical server event logs |
| **M2** | Core vertical slice | One great shooting experience | FP/TP cameras, touch+gyro pipeline with settings, 1 rifle with recoil/spread/ADS, training ground, Device Profiler v1 + 3 quality presets, diagnostics overlay, size/perf baselines recorded, minimum device list (O2) decided |
| **M3** | Solo loop | Fun with zero friends and zero internet | Bots (3 difficulties, 4+ personalities), offline TDM/FFA, 5 challenges, results screen, local progression (XP, mastery, achievements, daily/weekly), home screen ≤ 30 s to match |
| **M4** | LAN multiplayer | Friends play reliably | Quick LAN Party, discovery + manual IP, 8 players, prediction/reconciliation/lag compensation, version + content handshake, rematch, PC host build; StrikeTestLab 8-client chaos suite green |
| **M5** | Content & polish | Looks and sounds the part, stays light | 2nd and 3rd weapons, 2nd map as downloadable pack, semi-realistic art/audio/VFX pass within budgets, content delivery (manifests, integrity, pause/resume, removal), recommendation UI |
| **M6** | Hardening & compliance | Ready for strangers | Device matrix on device farm, soak/thermal/battery tests, accessibility basics, security review, privacy policy + store data-safety forms, age rating questionnaire, trademark check on title (O1) |
| **M7** | Launch v1.0 | Public release with staged rollout | Store listings, signing in CI, staged rollout automation with auto-halt, crash/ANR monitoring, kill switches verified |
| M8 | Online foundation | Play over the internet | Accounts, relay, lobby/matchmaking, cloud save + reconciliation, report/block |
| M9 | Dedicated servers & modes | Competitive and variety | Headless Linux fleet, CTF, compact 8-player Battle Royale |
| M10 | Live product | Long-term retention | Seasons, optional cosmetics (store compliance), remote config experiments, short missions |

## Rules for advancing

1. Claude prepares `reports/milestones/<M>.md` with evidence for each exit criterion (links to CI runs, reports).
2. Physical-device criteria (M1, M2, M4, M6) require real hardware runs — local devices or device farm.
3. **Recommended owner checkpoint:** a 10-minute playtest at M2, M3, M4 and M5 exits. Fun and "feel" cannot be
   verified by automation alone. This does not block routine releases; it is the only recurring human touchpoint
   we recommend.
4. The PR that bumps `current_milestone` is a governance change (owner approval).

## Why this order

- Spikes first (M1): the most expensive failure is discovering in month 4 that LAN discovery or 8-player hosting
  doesn't work on iOS.
- Solo before LAN (M3 before M4): the game must be fun alone; bots also drive automated multiplayer tests.
- Device intelligence starts in M2 (profiler + presets) because budgets must exist before content is made.
- Content delivery waits for M5, when there is content worth delivering.
- Online after launch: LAN-first v1 is the differentiator and avoids running servers before there are players.
