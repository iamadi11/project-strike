---
name: repair-failure
description: Repair a failing check (CI gate, test, build, nightly) under the 3-attempt policy — each attempt with a distinct written hypothesis — then stop with a needs-owner report. Use whenever a check is red on a working branch.
---
# repair-failure

**Scope:** working branches only. The release pipeline never edits code; a rejected RC becomes a `fix/*` task.

## Steps (per distinct failing check)
1. Get the real evidence: `gh run view <id> --log-failed` or the local gate log in `reports/gates/logs/`.
2. **Attempt 1:** write the hypothesis (cause + why the evidence supports it) in the PR as a comment, fix, re-run
   the failing check locally, push.
3. **Attempt 2** (if still red): a *different* hypothesis — state why attempt 1's was wrong. Fix, re-run, push.
4. **Attempt 3:** deeper investigation first (bisect, minimal repro, read the pinned dependency source, compare
   with a green run), then hypothesis, fix, re-run, push.
5. Still red → stop:
   - convert the PR to draft (`gh pr ready --undo <n>`), label it `needs-owner` (`gh pr edit <n> --add-label needs-owner`);
   - write `reports/failures/<YYYY-MM-DD>-<slug>.md`: failing check, logs (excerpts + run links), the three
     hypotheses and results, suspected root cause, what the owner should decide.

## Never
Delete/ignore/weaken tests, loosen baselines, edit gates/CI/Justfile, retry until green by luck, or count a
re-run with no change as an attempt.

## Definition of done
Check green with the cause explained in the PR — or a complete failure report and a `needs-owner` draft PR.
