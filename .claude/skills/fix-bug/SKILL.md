---
name: fix-bug
description: Fix a reported defect in Project Strike with a regression test that fails before the fix and passes after. Used by `./strike fix "<bug>"`.
---
# fix-bug

**When:** observed wrong behaviour (bug report, crash cluster, failing nightly scenario caused by product code).

## Steps
1. `./strike status`; work on your `fix/*` worktree only.
2. Reproduce. Find the smallest reproduction: a unit test, an integration test, or a StrikeTestLab scenario
   (seeded). If it can't be reproduced after a real attempt, write what you tried and stop with `needs-owner`.
3. Write the regression test **first**; run it and capture the failing output (it goes in the PR).
4. Root cause: write one sentence naming the cause (not the symptom). Fix it where every caller routes through.
5. Run the test again (pass), then `just lint`, `just test`, `./strike verify pr`.
6. `reviewer` subagent on the diff + failing/passing output. Address findings.
7. PR with report; `gh pr merge --auto --squash`.

## Definition of done
Regression test fails on the base, passes on the branch; root cause stated; no test removed or weakened;
gates pass or are honestly not executed.

## PR report
Summary = symptom + root cause. Tests added = regression test name + the failing run before the fix
(command + output excerpt) + passing run after.
