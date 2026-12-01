<!--
Every PR into `dev` must contain the filled report block below (checked by G0.pr-report).
Write real commands and real output. "Not executed" must be honest: say what didn't run and why.
Keep the markers and the ### headings exactly as they are.
-->

<!-- strike-report:start -->
### Summary
<!-- What changed and why, in 1–3 sentences. -->

### Contract
<!-- docs/contracts/<feature>.yaml and the acceptance IDs covered (AC-1, ...), or "n/a — <reason>". -->

### Plan
<!-- Files/crates touched, approach, risks considered. -->

### Tests added
<!-- New/changed tests and which acceptance criteria they cover. Bug fixes: link the failing run before the fix. -->

### Commands and results
<!-- Exact commands you ran and their real results, e.g.
`just test-unit` → 42 passed, 0 failed -->

### Gates run
<!-- `./strike verify pr` verdict and per-gate status (paste the table). -->

### Not executed
<!-- Every gate/check that did not run, and why (missing SDK, no device, ...). "None" if everything ran. -->

### Performance impact
<!-- Effect on baselines (tick time, size, FPS, memory) with numbers, or "none expected — <reason>". -->

### Risks
<!-- What could break, gameplay-parity/protocol/save impact, rollback/kill-switch notes. -->
<!-- strike-report:end -->
