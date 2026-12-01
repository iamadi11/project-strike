---
name: art-pipeline
description: Create or import 3D/2D/audio assets — Blender (CLI or Blender MCP) → glTF/KTX2 → validate against ADR-0008 budgets → record provenance. Use for any new or changed asset.
---
# art-pipeline

Sources (free only, ADR-0012): Poly Haven, ambientCG, Kenney, Quaternius (CC0), Mixamo animations, own Blender work.
Reject NC/ND/"non-commercial" licenses and anything resembling other games or real gun-maker trademarks.

## Steps
1. Record the source **before** using it: URL, license, author, date → `docs/ASSET_PROVENANCE.md` (one row per asset/pack).
2. Author/modify in Blender. Headless: `blender --background art-src/<name>.blend --python art-src/export.py`.
   With Blender MCP (if the owner installed it): drive the live Blender, then still export via the script so the
   result is reproducible from `art-src/*.blend` (Git LFS).
3. Export glTF 2.0 (`.glb`) into `assets/`; textures as KTX2 (`toktx`), ≤ 2K (HD pack 4K).
4. Gameplay markers (spawns, cover, colliders) as glTF extras / Skein components, never baked into code.
5. `just export-assets && just validate-assets` — budgets: character ≤ 15k tris LOD0, FP weapon ≤ 12k tris,
   map ≤ 150 draw calls (mainstream). (Both recipes exit 78 until BACKLOG M2-8 lands — say "not executed".)
6. AI-generated drafts: permissive-licensed tools only (no region-restricted licenses without an ADR); log tool + prompt.

## Definition of done
Asset in `assets/`, source in `art-src/`, provenance row complete, validation passed (or honestly not executed),
in-game check screenshot or description in the PR.
