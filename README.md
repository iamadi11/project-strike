# Project Strike

A semi-realistic 3D mobile shooter (Android + iOS) that is fun solo and offline, and lets friends play over local
Wi-Fi with no accounts or internet. Built in **Rust (Bevy)** with a free toolchain, and developed by Claude Code as
an autonomous engineering operator under CI-enforced quality gates.

| Start here | |
|---|---|
| Rules for every agent | `AGENTS.md` (Claude reads it via `CLAUDE.md`) |
| What we're building | `docs/PRODUCT.md` |
| How it's built | `docs/ARCHITECTURE.md` |
| Order of work | `docs/ROADMAP.md`, `docs/BACKLOG.md` |
| How quality is enforced | `docs/QUALITY_GATES.md`, `quality/` |
| How releases work | `docs/RELEASE.md` |
| How "one command" works | `docs/AI_OPERATIONS.md` |
| Free tools, assets, skills | `docs/FREE_TOOLCHAIN.md` |
| Why decisions were made | `docs/adr/`, `docs/REVIEW_OF_CHATGPT_PLAN.md` |
| Owner setup | `SETUP.md` |

```bash
./strike status                     # where are we?
./strike develop "Add a recoil training challenge"
./strike fix "Players sometimes spawn inside walls on Compact-01"
./strike verify                     # run the PR gate tier locally
./strike ship                       # ask CI to verify and release the current dev
```
