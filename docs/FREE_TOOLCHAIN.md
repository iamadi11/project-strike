# Free Toolchain — tools, libraries, assets, Claude skills and MCP servers

Everything here is free to use for development (ADR-0012). Verify each license again when adding it; record it in
`docs/DEPENDENCIES.md` (code/tools) or `docs/ASSET_PROVENANCE.md` (assets).

## 1. Engine and core libraries (Rust)

| Need | Pick | License | Notes |
|---|---|---|---|
| Engine | Bevy (pinned) | MIT/Apache-2.0 | ECS, PBR renderer on wgpu (Vulkan/Metal), Android + iOS targets |
| Networking | lightyear | MIT/Apache-2.0 | Server authority, prediction/rollback, interpolation, input handling |
| Replication base | bevy_replicon | MIT/Apache-2.0 | Used by lightyear |
| Physics | Avian 3D (alt: bevy_rapier3d) | MIT/Apache-2.0 | ECS-native; lightyear has Avian integration |
| LAN discovery | mdns-sd | MIT/Apache-2.0 | Pure Rust mDNS/DNS-SD |
| Input | bevy_enhanced_input | MIT/Apache-2.0 | Action mapping; lightyear integration |
| Gyro | own bridge: `ndk` (Android ASensorManager), `objc2` CoreMotion bindings (iOS) | MIT/Apache-2.0 | No mature cross-platform crate (bevy_gyroscope is iOS-only, unmaintained) |
| Serialization | serde, bitcode/bincode, ron | MIT/Apache-2.0 | Protocol + data |
| RNG | rand_chacha | MIT/Apache-2.0 | Seeded, reproducible |
| Debug UI | bevy_egui, bevy-inspector-egui | MIT/Apache-2.0 | Dev builds only |
| Audio | Bevy audio / bevy_kira_audio | MIT/Apache-2.0 | — |
| Fallback engine | Godot 4.6+ + godot-rust (gdext) | MIT / MPL-2.0 | Only if Bevy fails Spike A/B |

## 2. Quality and CI tools

rustfmt, clippy, cargo-nextest, proptest, insta (snapshots), criterion (benches), cargo-llvm-cov (coverage),
cargo-deny (licenses/advisories/bans), cargo-audit, cargo-machete (unused deps), typos-cli, gitleaks (secrets),
just (task runner), sccache + mold/lld (faster builds), GitHub Actions (free on public repos; 2,000 min/month on
private Free plan — verify), GitHub-hosted macOS runners for iOS builds (free on public repos, ADR-0014; a self-hosted Mac only if the repo goes private), Firebase Test Lab free quota
(small number of physical-device runs per day — Release tier only).

## 3. Content creation (desktop apps, not shipped → GPL is fine)

| Need | Tool |
|---|---|
| 3D modelling, rigging, animation, level layout | **Blender** (+ Skein for Bevy components; scripted glTF export) |
| Textures / painting | Krita, GIMP, Material Maker (procedural PBR) |
| UI/icons/vector | Inkscape, Figma free tier (optional) |
| Audio editing | Audacity; LMMS (music); sfxr/jsfxr (retro SFX prototyping) |
| Video/trailers | DaVinci Resolve (free edition), Kdenlive |
| Texture compression | KTX-Software (`toktx`, Basis Universal) |

## 4. Free asset sources (check each asset's license)

| Source | Content | Typical license |
|---|---|---|
| Poly Haven | Realistic HDRIs, PBR textures, models | CC0 |
| ambientCG | PBR materials, HDRIs | CC0 |
| Kenney | Props, UI, audio (stylised) | CC0 |
| Quaternius | Characters, weapons, environments (low-poly) | CC0 |
| Mixamo | Character rigging + animation library | Free with Adobe account; usable in games (not redistributable as raw files) |
| Freesound | Sound effects | Mixed CC0/CC-BY/CC-BY-NC — **reject NC** |
| Sonniss GameAudioGDC bundles | Pro SFX | Royalty-free, commercial use allowed |
| OpenGameArt | Mixed | Mixed — check per asset |
| Google Fonts | Fonts | OFL |

AI generation (optional, check licenses carefully): TRELLIS (MIT) for 3D drafts; Hunyuan3D's license excludes some
regions (EU/UK/South Korea) and has usage limits → needs an ADR before use. AI-generated assets must still pass
validation and be logged with tool + prompt.

## 5. Claude Code skills and MCP servers (optional accelerators)

Treat third-party skills like third-party code: read them before installing, pin a commit, and remember they never
override `AGENTS.md`.

| Item | What it gives | How |
|---|---|---|
| **Blender MCP** (ahujasid, MIT, very popular) | Claude drives a live Blender: modelling, materials, scene inspection, Poly Haven / Sketchfab search, viewport screenshots | `claude mcp add blender uvx mcp-for-blender` + Blender add-on |
| Bevy skills (community, e.g. from claudemarketplaces / skills registries) | Bevy ECS patterns | Review, then copy relevant parts into our own `bevy-api-check` skill (pinned-version facts only) |
| Claude-Code-Game-Studios (Donchitos) | Example of game-studio agents/skills layout | Inspiration for `.claude/` structure; don't install wholesale |
| awesome-gamedev-agent-skills | Engine packs (Unity/Unreal/Godot) | Relevant only if we fall back to Godot |
| godogen (htdt, MIT) | Skills that build Godot 4 projects | Fallback path only |
| Godot MCP servers | Drive Godot editor | Fallback path only |
| GitHub MCP / `gh` CLI | Issues, PRs, Actions | `gh` is enough |

## 6. What is *not* free (and why it's acceptable)

| Item | Cost | When needed |
|---|---|---|
| Apple Developer Program | US$99/yr | Only to publish / TestFlight (free Apple ID can install to your own iPhone for testing) |
| Google Play Console | US$25 once | Only to publish |
| Claude usage | your existing plan | Always |
| Device farm beyond free quota | ~US$5/device-hour | Optional; local phones + free quota first |
