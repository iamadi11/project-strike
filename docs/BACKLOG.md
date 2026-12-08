# Backlog — Project Strike

Ordered. `./strike backlog` works from the top. Each item becomes one or more PRs with a feature contract.
Claude may reorder within a milestone and add items; moving items across milestones needs owner agreement.

## M0 — Foundation & governance
Status and evidence: `reports/milestones/M0.md`. All M0 items done; bump to M1 awaits owner approval.
- [x] M0-1 Owner completes `SETUP.md` (repo visibility, branch protection, CODEOWNERS username, release GitHub App)
- [x] M0-2 Cargo workspace per `ARCHITECTURE.md` §3 (empty crates compile), `rust-toolchain.toml`, `Justfile`, `deny.toml`, `.gitattributes` + Git LFS
- [x] M0-3 `tools/ci/`: `run_gates.py`, `check_protected_paths.py`, `check_ratchet.py`, `check_test_integrity.py`, `check_pr_report.py`, `check_boundaries.py`, `secret_scan.sh` — with their own unit tests
- [x] M0-4 `.claude/` agents, skills, hooks, `settings.json` permission rules; `./strike` CLI (`status`, `verify`, `develop`, `fix`, `ship`, `maintain`, `backlog`)
- [x] M0-5 GitHub workflows: `pr.yml`, `nightly.yml`, `release.yml` (runs from `main`), CODEOWNERS, PR template
- [x] M0-6 `apps/server` (headless, prints version) and `apps/desktop` (window with version overlay) build in CI; `apps/mobile` Android shell builds an APK showing a Bevy scene
- [x] M0-7 Pin Bevy/lightyear/avian versions, verify compatibility, update ADR-0001/0003 and `DEPENDENCIES.md`
- [x] M0-8 `reports/milestones/M0.md` → owner approves bump to M1

## M1 — Technical spikes
- [ ] M1-1 Gyro bridge: `GyroSource` trait; Android (NDK sensors) + iOS (CoreMotion) implementations; desktop mock
- [ ] M1-2 Spike A: kinematic controller, FP/TP camera, touch + gyro aim, hitscan rifle, 8 animated dummies; on-device perf (ADR-0001 criteria)
- [ ] M1-3 Spike B: lightyear listen-server on phone, mDNS + broadcast + manual IP/QR, 4 mixed devices, hotspot test (ADR-0003 criteria)
- [ ] M1-4 Spike C: headless server + PC host + phone host run the same seeded match; server event logs compared
      — contract `docs/contracts/seeded-match-parity.yaml`; what "identical" means is ADR-0015, which is
      **not yet in the repository** (`docs/adr/**` is protected, so it needs an owner-approved PR of its own)
- [ ] M1-5 StrikeTestLab skeleton: N loopback clients, impairment layer, JSON reports — crate landed in PR #20;
      open until M1-5a wires `just lab` and the G3/G4 gates stop exiting 78
  - [ ] M1-5a Wire `just lab <suite>` to `cargo run -p strike-lab --bin lab` (the `Justfile` is a protected
        path, so this needs an owner-approved PR of its own). Until then the G3/G4 `just lab` gates still
        exit 78 and the harness is reachable only through `cargo run` and its own tests.
- [ ] M1-6 iOS build in CI on GitHub-hosted macOS (ADR-0014); Info.plist local-network keys
- [ ] M1-7 Decision report: Bevy confirmed or Godot+gdext fallback (owner approves ADR status)

## M2 — Core vertical slice
- [ ] M2-1 `strike-sim`: movement rules + validation, weapon model + rifle, damage/health — property tests
- [ ] M2-2 Input: unified aim pipeline, sensitivity model, gyro modes, calibration, profile export/import
- [ ] M2-3 Presentation: FP/TP rigs, recoil presentation, hit feedback, audio basics
- [ ] M2-4 Training Ground map (Blender → glTF) + targets + recoil practice
- [ ] M2-5 Device profiler v1 + benchmark scene + three quality presets + gameplay parity tests
- [ ] M2-6 Diagnostics overlay; crash reporting decision (O4) + integration
- [ ] M2-7 Baselines measured (size, tick, memory, FPS per tier); minimum device list (O2)
- [ ] M2-8 Asset pipeline: `art-src/export.py`, `just export-assets`, `just validate-assets`

## M3 — Solo loop
- [ ] M3-1 Bot brain (utility AI in `strike-sim`), difficulties, personalities, seeded
- [ ] M3-2 Match rules: TDM, FFA, lifecycle, results
- [ ] M3-3 Home/Play flow, remember last mode/loadout, rematch; ≤ 30 s to match
- [ ] M3-4 Local progression: XP, mastery, achievements, daily/weekly challenges, cosmetics inventory
- [ ] M3-5 Five skill challenges with local bests
- [ ] M3-6 StrikeTestLab gameplay + UI-flow suites

## M4 — LAN multiplayer
- [ ] M4-1 Rooms, Quick LAN Party, browser, QR/manual join, passwords, ready/teams
- [ ] M4-2 Prediction/rollback/interpolation tuning; lag compensation
- [ ] M4-3 Join handshake (protocol/data/content hashes), reconnect window, host-quit flow
- [ ] M4-4 PC host build; 8-player perf on phone host
- [ ] M4-5 Netsim + fuzz suites; threat model v1

## M5 — Content & polish
- [ ] M5-1 SMG + marksman rifle; optics
- [ ] M5-2 Second map as downloadable pack: manifests, downloads, integrity, removal
- [ ] M5-3 Recommendation engine + UI
- [ ] M5-4 Art/audio/VFX pass within budgets (CC0 sources + Blender); provenance complete
- [ ] M5-5 Device-farm perf in Release tier (free quota)

## M6 — Hardening & compliance
- [ ] M6-1 Accessibility basics; soak/thermal/battery; upgrade tests
- [ ] M6-2 Privacy policy (GitHub Pages), data safety, privacy labels, age rating; title trademark check (O1); store accounts

## M7 — Launch
- [ ] M7-1 Signing + store upload in `release.yml`; staged rollout monitor + auto-halt; kill switches

## Tooling / maintenance (each needs an owner-approved PR — protected paths)
- [ ] T-1 `strike:60`: the inline `python3 -c` f-string uses escaped double quotes, so `./strike status` ends in
      `SyntaxError` whenever `reports/gates/*.json` exists. Fix is to use single quotes for the subscripts
      (`{r['tier']}`). See `reports/maintenance/2026-12-08.md` §3.1.
- [ ] T-2 `governance` produced no verdict once on `pull_request_target` (run 48154956504, `startup_failure`,
      no job started). One occurrence out of the last 30 runs and probably GitHub-side; PR #20's required
      `gates / governance` status still came from the `workflow_run` run. Low priority, but "unknown ≠ passed".
      See `reports/maintenance/2026-12-08.md` §3.2.
- [ ] T-3 `tools/ci/run_gates.py` archives each gate's full log (`reports/gates/logs/<tier>-<sha>/<gate>.log`,
      uploaded with the nightly artifact) but surfaces none of it: include the tail of a failing gate's log in the
      Markdown summary and in the nightly-red issue comment, so triage does not start with an artifact download.
      See `reports/maintenance/2026-12-08.md` §3.3.
