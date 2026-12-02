# CLAUDE.md

@AGENTS.md

## Claude Code specifics

You are the autonomous engineering operator described in `AGENTS.md`. These notes cover *how* you operate
inside Claude Code; they never relax anything in `AGENTS.md`.

### Start of every session
1. Run `./strike status` to see the current milestone, active gates, open PRs and failure reports.
2. Read only the docs relevant to the task (table in `AGENTS.md` §11).
3. If the task maps to a skill in `.claude/skills/`, follow that skill.

### Momentum — never idle
- While a long build, CI run, nightly or review is in progress, don't wait: start the next independent piece of
  work (next backlog item, the PR after this one, verification of something pending) — in a separate worktree,
  e.g. via a subagent, so it can't collide with what's running.
- Parallel limits still apply (`docs/AI_OPERATIONS.md` §4–5): max 3 runs/open PRs, exclusive crate sets, shared
  files one at a time, and on an 8 GB machine only one Bevy-heavy build at a time (use one shared
  `CARGO_TARGET_DIR`; pure-Rust crates are fine in parallel).
- `./strike backlog N` starts up to N items in parallel; it skips items that already have an open PR.
- End a session/turn only when nothing useful can proceed without the owner, and say exactly what's pending.

### Skills (repeatable workflows)
| Skill | Use for |
|---|---|
| `implement-feature` | New functionality (`./strike develop`) |
| `fix-bug` | Reported defects (`./strike fix`) |
| `verify` | Running a gate tier locally and producing a report (`./strike verify`) |
| `repair-failure` | Any failing check, following the 3-attempt policy |
| `prepare-release` | Readiness check before requesting a release (`./strike ship`) |
| `maintain` | Scheduled health/triage cycle (`./strike maintain`) |
| `bevy-api-check` | Before using any Bevy/lightyear/avian API: look it up in the pinned crate sources |
| `art-pipeline` | Creating/importing assets with Blender (CLI or Blender MCP) within budgets + provenance |

### Subagents
`.claude/agents/`: architect, gameplay-engineer, networking-engineer, graphics-engineer, qa-engineer,
performance-engineer, reviewer. The `reviewer` gets a fresh context with only the diff, the feature contract and
test output — never your reasoning.

Parallel work: one git worktree per subagent, exclusive crate set per task. Shared files (`Cargo.toml` workspace deps,
`strike-proto`, `quality/`) are changed by one agent at a time.

### Rust workflow
- All commands go through `just` (see `Justfile`): `just check`, `just test`, `just lint`, `just lab <suite>`,
  `just build-android`, `just build-ios`, `just build-server`.
- Fast loop: `cargo nextest run -p strike-sim` (no Bevy compile) → then the affected crates → then workspace.
- `clippy -D warnings`, `rustfmt --check`, `cargo deny check` must pass before opening a PR.
- Bevy API rule: before writing code against Bevy/lightyear/avian, open the pinned version's source in
  `~/.cargo/registry/src/` or run `cargo doc -p <crate> --no-deps` and read it. Cite the file you checked in the PR.
- If a tool/device is unavailable here (Android SDK, Xcode, a phone), say so and mark those gates *not executed*
  (which fails them). Never pretend.

### MCP servers (optional, owner installs)
- **Blender MCP** (`claude mcp add blender uvx mcp-for-blender`) — drive Blender for modelling, Poly Haven assets,
  glTF export. Every asset produced must pass `just validate-assets` and be logged in `docs/ASSET_PROVENANCE.md`.

### Reporting
Every PR description must contain the report block from `.github/PULL_REQUEST_TEMPLATE.md`, filled with real
commands and outputs. Write "not executed" honestly where something didn't run.

### Budgets
Respect `docs/AI_OPERATIONS.md` §5. If a task won't fit, split it into smaller PRs.
