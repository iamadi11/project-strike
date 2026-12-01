# ADR-0013: Base-judged governance check, extended protected paths, Claude's own GitHub identity

- Status: **Proposed** (bootstrap decision; owner accepts by merging the bootstrap)
- Date: 2026-12-01
- Deciders: Owner (acceptance), Claude (author)

## Context
The bootstrap review found that `pr.yml` necessarily runs the PR's own copy of `tools/ci`, `quality/gates.yaml` and
the `Justfile`, so a PR could weaken its own judge; CODEOWNERS was the only independent control. Gate commands also
route through files that were not protected (`Justfile`, `.cargo/config.toml`, lint/format/gitleaks configs).
Separately, GitHub never lets a PR's author approve it, so if Claude opens PRs with the owner's login the owner
cannot approve governance PRs.

## Decision
1. Add `.github/workflows/governance.yml` (`pull_request_target` + `workflow_run` after `gates`): it runs only
   `dev`'s copy of the governance scripts and reads the PR head as git data (`--head <sha>`), then posts the commit
   status **`gates / governance`**. Both `gates / pr` and `gates / governance` are required on `dev`.
2. Extend `quality/protected-paths.txt` with `Justfile`, `.cargo/config.toml`, `clippy.toml`, `.clippy.toml`,
   `rustfmt.toml`, `.rustfmt.toml`, `.gitleaks*`; `G0.test-integrity` also fails on new `#[allow]`/`#[expect]`
   and changed `[lints]` tables.
3. `release.yml` replaces (not overlays) the judge with `main`'s copy and checks it wasn't modified during the run.
4. Release tags (`v*`, `rc/*`) are writable only by the release GitHub App (tag ruleset).
5. Claude operates under a separate GitHub account (machine user, Write access, never admin).

## Alternatives considered
- Rely on CODEOWNERS alone — single point of failure (placeholder/typo disables it silently).
- Run everything under `pull_request_target` — would execute untrusted head code with a privileged token.

## Consequences
One more required check and one extra workflow run per PR (~1 min). Changing the Justfile now needs owner approval.
The machine-user account is an extra (free) setup step.

## Reversal
Remove the workflow and the required context; drop the added protected paths (each a governance change).
