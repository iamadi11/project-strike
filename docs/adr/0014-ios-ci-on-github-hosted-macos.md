# ADR-0014: iOS CI on GitHub-hosted macOS runners instead of a self-hosted Mac

- Status: **Proposed** (owner accepts by approving the PR that introduces it)
- Date: 2026-12-01
- Deciders: Owner (acceptance), Claude (author)
- Amends: ADR-0012 "Consequences" (iOS builds on the owner's Mac as a self-hosted runner)

## Context
ADR-0012 and the bootstrap spec planned iOS CI on the owner's Mac as a self-hosted runner, assuming macOS CI
would cost money. That holds for private repositories (macOS minutes are billed with a 10× multiplier), but the
owner chose a **public** repository, where GitHub's standard hosted runners — including macOS — are free.
A self-hosted runner on a public repository is also discouraged by GitHub: a fork pull request can run code on
the machine, here the owner's personal Mac, with access to their files and stored GitHub credentials. The
runner was installed for a few hours on 2026-12-01 and removed before running any job.

## Decision
- `G6.build-ios` runs on GitHub-hosted `macos-26` in `nightly.yml` and `release.yml`, in parallel with the Linux
  gates on the same commit; partial reports are merged by the existing verdict jobs.
- No self-hosted runner and no `RUNNER_STATUS_TOKEN`. Fork PR workflows from all external contributors require
  owner approval (repository setting, kept as defence in depth).

## Alternatives considered
- Self-hosted runner on the owner's account — free, but exposes the owner's machine and tokens (rejected).
- Self-hosted runner under a dedicated non-admin macOS user — contains the risk; extra setup and the Mac must
  stay awake. The fallback if the repository becomes private.
- Making the repository private — removes fork PRs, but makes macOS CI billable or dependent on the Mac.

## Consequences
- $0 CI cost and no owner hardware in the loop; nightly no longer depends on the Mac being awake.
- GitHub's standard macOS runners are small (3 cores), so a cold iOS build takes roughly 20–30 minutes —
  acceptable for Nightly/Release only (iOS is not in the PR tier).
- Device-level testing remains manual (M1 spikes) or device-farm based (M5+), unchanged.

## Reversal
Switch `runs-on` back to a self-hosted label (preferably under a dedicated macOS user) and reintroduce a runner
availability probe; required if the repository goes private.
