# ADR-0008: Semi-realistic, mobile-optimised art direction

- Status: Accepted (owner decision)
- Date: 2026-12-01

## Context
AI can write code autonomously but cannot reliably produce COD-grade rigged characters, animation sets and
photogrammetry-quality environments unsupervised. Art is the largest cost/effort risk.

## Decision
Semi-realistic style: realistic proportions and PBR materials, simplified detail, strong lighting and VFX, tuned for
mobile. Sources (free only, ADR-0012): Poly Haven / ambientCG (CC0 realistic materials, HDRIs, props), Quaternius /
Kenney (CC0 base meshes), Mixamo animations, Blender (optionally via Blender MCP) for kitbashing and custom work,
AI-assisted drafts only with permissive licenses. Automated budget validation (`just validate-assets`) and provenance log.

## Budgets (initial, ratchet at M2)
Character ≤ 15k tris LOD0; weapon FP ≤ 12k tris; textures ≤ 2K (HD pack 4K); map ≤ 150 draw calls on mainstream tier.

## Consequences
Consistent look achievable with a small budget; smaller install. Fictional weapon names and designs only.
