Bootstrap of milestone M0 (Foundation & governance) for Project Strike. Full exit report: `reports/milestones/M0.md`.

<!-- strike-report:start -->
### Summary
Creates the Rust/Bevy workspace, mobile/desktop/server shells, governance tooling, Claude Code configuration, CI workflows and setup scripts required by BACKLOG M0-2…M0-8. Engine pins re-verified: Bevy 0.20.1, lightyear 0.31.0, avian3d 0.8.0.

### Contract
n/a — one-time bootstrap governed by CLAUDE_CODE_PROMPT.md §1 and docs/BACKLOG.md M0; exit criteria tracked in reports/milestones/M0.md.

### Plan
Workspace per ARCHITECTURE.md §3 (13 crates, apps/server, apps/desktop, apps/mobile from Bevy v0.20.1 examples/mobile); tools/ci in Python stdlib; .claude agents/skills/hooks/settings; pr.yml + base-judged governance.yml + nightly.yml + release.yml; CODEOWNERS; tools/setup scripts. Touches protected paths by design (owner approval required).

### Tests added
strike-sim weapon rules: 9 unit/property tests (fire-rate gating, falloff, overflow, NaN). tools/ci: 74 unittest cases covering activation, not_executed semantics, protected-path/ratchet/test-integrity loosening vs tightening vs owner approval, quoted paths, NaN, hooks.

### Commands and results
`just check` pass; `just fmt-check` pass; `just clippy` pass; `just test-unit` 9 passed; `just deny` ok; `just test-ci` 74 OK; `just build-server` pass (smoke exit 0); `just build-ios` BUILD SUCCEEDED (simulator), app launched and rendered; `just build-android` exit 78 (no Android SDK on the dev Mac).

### Gates run
`STRIKE_BASE_REF=main ./strike verify pr`: G0.baseline-ratchet pass, G1.secret-scan pass, G0.pr-report pass, G0.protected-paths fail and G0.test-integrity fail — both expected for a bootstrap that creates governance files; they pass once the owner approves this PR. Nightly tier locally: FAIL (G6.build-android not executed).

### Not executed
Android APK build (no SDK/NDK/cargo-ndk/JDK 17–21 locally — CI nightly builds it). All GitHub-side runs (repo not created yet). Desktop window not opened. Release workflow.

### Performance impact
None measured — no gameplay yet. Server smoke runs 3 ticks at 30 Hz. Full workspace check ~1.5 min cold on an 8 GB M-series Mac; iOS simulator build ~10 min cold.

### Risks
Governance tooling is new and could have gaps (fresh-context review done, findings fixed; residuals listed in M0.md). Bevy mobile packaging is unproven on real devices until M1 Spike A. CODEOWNERS @OWNER placeholder must be replaced before merge.
<!-- strike-report:end -->
