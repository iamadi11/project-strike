---
name: verify
description: Run a quality-gate tier locally (`./strike verify pr|nightly|release`) and report every gate's real status. Use before opening/updating a PR and whenever asked whether something passes.
---
# verify

## Steps
1. Make sure the tree is what you mean to verify (`git status`; commit or note uncommitted changes — the report SHA
   is suffixed `-dirty` when the tree is dirty).
2. Run `./strike verify <tier>` (= `python3 tools/ci/run_gates.py --tier <tier>`). PR tier needs the PR body for
   G0.pr-report: `STRIKE_PR_BODY_FILE=<file> ./strike verify pr`. It compares against `origin/dev` by default
   (`STRIKE_BASE_REF` to override).
3. Read `reports/gates/<tier>-<sha>.md` and the per-gate logs in `reports/gates/logs/` for anything not `pass`.
4. Report the table verbatim. For each non-pass: `fail` → cause from the log; `not_executed` → which tool/device/
   runner was missing.

## Rules
`not_executed` is a failure, never "skipped". Never claim a result you didn't run. Never edit `quality/gates.yaml`,
`tools/ci/**`, the Justfile or thresholds to make a gate pass.

## Definition of done
The real report file exists and its verdict is quoted exactly, with every non-pass explained.
