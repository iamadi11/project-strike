# ADR-0010: Code-first game, Blender + glTF as the content pipeline

- Status: Accepted
- Date: 2026-12-01

## Context
AI agents work best on reviewable text. Bevy has no editor; levels and assets need an authoring tool.

## Decision
- Gameplay, entity composition and UI are Rust code (and Bevy BSN scene files where useful, reviewed like code).
  Gameplay data in RON.
- **Blender** (free) is the modelling and level-authoring tool. Export glTF 2.0 (`.glb`) with KTX2 textures.
  Bevy components can be attached in Blender with **Skein**; level markers (spawns, flags, cover) are glTF extras
  read by `strike-game`.
- Exports are scripted: `art-src/export.py` run via `blender --background --python` in CI (`just export-assets`),
  so assets are reproducible from `.blend` sources.
- `just validate-assets`: triangle counts, texture sizes, material count, missing textures, collider presence,
  per-ADR-0008 budgets.
- Claude may drive Blender through **Blender MCP** (optional) for modelling/scene assembly; results still go through
  export + validation + provenance logging.

## Consequences
Everything that ships is reproducible from text + `.blend` sources; no hand-edited binary engine files.
