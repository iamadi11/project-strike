# Security, Privacy and Store Compliance — Project Strike

Not covered in the original discussion; required before any public release (M6 exit).

## 1. Security

| Area | Requirement |
|---|---|
| Secrets | None in repo, client builds or logs. Secret scanning on every tier (G1.secret-scan). CI secrets scoped per environment; `release` environment only available to `release.yml` on `main` |
| Agent isolation | Claude's local/CI environment has no signing keys, store credentials or production tokens |
| Dependencies | Recorded in `docs/DEPENDENCIES.md` (name, version, license, reason); audited nightly (G5.dependencies) |
| Network | Input validation, rate limiting, replay protection, fuzzing (see `NETWORKING.md` §5) |
| Saves | Versioned, HMAC tamper-evident; never trusted for online/competitive progress |
| Supply chain | `Cargo.lock` committed; `cargo-deny` (advisories, licenses, sources); GitHub Actions pinned to commit SHAs; Dependabot/Renovate for crates and Actions |
| Threat model | `docs/THREAT_MODEL.md` written at M4 (LAN) and revised at M8 (online) |

## 2. Privacy

- Data minimisation: analytics events carry no personal data; device profile excludes identifiers (no IMEI,
  advertising ID unless an ads/attribution decision is made later).
- Consent: crash reports and analytics disclosed in the privacy policy; opt-in where law requires (EU/UK);
  in-app toggle for diagnostics sharing.
- Laws to cover: India **DPDP Act 2023** (owner is in India), **GDPR/UK GDPR** if distributed in EU/UK, **COPPA** if
  the game could attract under-13s in the US (age gate / rating strategy decides this).
- Local Network permission prompts (iOS, Android 17+) must explain *why* before the system prompt appears.

## 3. Store compliance checklist (M6)

- [ ] Google Play: Data safety form, target API level requirement, content rating (IARC), ads declaration (none),
      Families policy decision, 64-bit, AAB, Play App Signing.
- [ ] Apple: App Privacy "nutrition labels", age rating questionnaire, `NSLocalNetworkUsageDescription`,
      `NSBonjourServices`, motion/gyro usage text if applicable, export compliance (encryption) answer.
- [ ] Privacy policy URL (hosted page), support contact, terms of use.
- [ ] Violence rating: realistic shooter → likely PEGI 12–16 / ESRB T. Avoid blood/gore options that raise it unless
      decided.
- [ ] Payments (only when cosmetics are introduced, M10): store billing rules, refund handling, loot boxes **not**
      planned (regulated in several countries).

## 4. Intellectual property

- No names, logos, UI layouts, maps, weapon skins, characters or sounds from PUBG, Call of Duty, Mini Militia or
  any other game. Real-world gun manufacturer names/trademarks are also avoided (use fictional names).
- Every imported asset (asset store, AI-generated, CC0) recorded in `docs/ASSET_PROVENANCE.md` with source, license,
  date and author; AI-generated assets record tool and prompt.
- Title/branding requires a trademark search before M7 (Open decision O1).
