---
name: prepare-release
description: Readiness check before asking CI for a release (`./strike ship`) — version bump, green nightly covering the RC, no release blockers, changelog. Use before every ship request.
---
# prepare-release

## Steps
1. `git fetch origin && ./strike status`.
2. Latest `nightly.yml` run on `dev` is **success** and its head SHA is the RC SHA or a descendant of it
   (`gh run list --workflow nightly.yml --branch dev --limit 1 --json headSha,conclusion`). Red → `fix/*` first.
3. No open issues/PRs labelled `needs-owner` + `release-blocker` (`gh issue list --label needs-owner --label release-blocker`).
4. `[workspace.package] version` in `Cargo.toml` is bumped (SemVer) and tag `v<version>` doesn't exist. If not,
   open a small PR bumping it (plus `CHANGELOG.md` entry) and wait for it to merge.
5. From M7: kill-switch config, rollout plan and store metadata present (G6.release-integrity).
6. `./strike ship <rc_sha>` → it dispatches `release.yml --ref main -f rc_sha=…`; CI decides. Report the run URL.

## Never
Push to `main`, tag releases yourself, edit `release.yml`, or retry a rejected RC without a fix.

## Definition of done
Checklist above with evidence (commands + outputs) and the dispatched run link.
