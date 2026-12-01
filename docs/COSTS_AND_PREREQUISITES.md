# Costs and Prerequisites — Project Strike

Target: **zero cost to develop** (ADR-0012). Planning figures checked December 2026 — verify before relying on them.

## 1. Accounts

| Account | Why | Cost |
|---|---|---|
| GitHub | Code, CI, branch protection | Free. Public repo → standard Actions runners free. Private repo → limited free minutes; use your Mac as a self-hosted runner for heavy jobs |
| Anthropic (Claude) | Claude Code (Opus) | Your existing plan |
| Firebase (Spark, free) | Test Lab free quota; optional Crashlytics | Free within quota |
| Sentry (Developer, free) | Crash reporting with Rust SDK (option for O4) | Free tier |
| Apple Developer Program | Publish to App Store / TestFlight | US$99/yr — **only at M6–M7**. Before that, a free Apple ID can run builds on your own iPhone (short-lived provisioning) |
| Google Play Console | Publish on Play | US$25 one-time — **only at M6–M7** |
| Privacy-policy hosting | Required by stores | Free: GitHub Pages |

## 2. Decision for the owner: public or private repo?

| | Public repo | Private repo |
|---|---|---|
| CI cost | Standard runners free | Free minutes then billed; offload to self-hosted Mac |
| Code visibility | Anyone can read/fork (license choice matters) | Private |
| Recommendation | Fine if you're comfortable open-sourcing the code (assets can stay in a private LFS/submodule) | Choose if you want to keep it closed; run nightly/release on your Mac |

## 3. Your Mac (one-time setup)

- Rust via `rustup` (toolchain pinned by `rust-toolchain.toml`), targets: `aarch64-linux-android`, `aarch64-apple-ios`,
  `aarch64-apple-ios-sim`.
- Android Studio (free) for SDK/NDK + `cargo-ndk`; Java 17.
- Xcode (free) for iOS.
- `git`, `git-lfs`, `gh` (logged in), `just`, `python3` 3.10+, Blender (free), Claude Code CLI.
- Optional: `uv` (for Blender MCP).
- Phones: at least 1 Android + 1 iPhone for M1; borrow friends' phones for the 4-device LAN spike.
- If you use the Mac as a CI runner: keep it plugged in and awake overnight (`caffeinate`), runner as a launch agent.

## 4. CI secrets (you add these; Claude never sees them)

| Secret | Environment | Needed from |
|---|---|---|
| `RELEASE_APP_CLIENT_ID`, `RELEASE_APP_PRIVATE_KEY` (GitHub App for promoting `main`) | `release` | M0 |
| `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASS`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASS` | `release` | M7 |
| `PLAY_SERVICE_ACCOUNT_JSON` | `release` | M7 |
| `APPSTORE_CONNECT_API_KEY_ID`, `APPSTORE_CONNECT_ISSUER_ID`, `APPSTORE_CONNECT_API_KEY_P8` | `release` | M7 |
| `RUNNER_STATUS_TOKEN` (fine-grained, Administration: read-only; lets nightly see if the Mac runner is online) | repo | M1 |
| `FIREBASE_SERVICE_ACCOUNT_JSON` | `ci` | M5 |
| `SENTRY_DSN` (not secret, but kept out of code) | `ci` | M2 |
