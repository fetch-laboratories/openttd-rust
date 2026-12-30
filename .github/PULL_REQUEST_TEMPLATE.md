<!-- Target rust-migration. See docs/workflow.md#records. -->

<!-- GitHub closes an issue on merge when "close", "fix" or "resolve" (any form) precedes its number, even in "does not close #N". Write "Closes #N" only when this PR finishes the issue's remaining scope; otherwise "Part of #N". -->

Part of #<issue>. Roadmap item: <phase / issue>.

Agent: <agent path> | Model: <exact model> | Reasoning effort: <effort>

## Moved to Rust

<!-- Name the state and control flow Rust owns: types, functions and files as a list. The diff and commit titles show the rest, so do not narrate them or list mechanical callers one by one. -->

## Stays in C++

<!-- Name the remaining facade and callbacks. Explain why each is needed. An item that names the issue or phase removing it needs a link to that issue's comment, here or under Residue; ci.py enqueue refuses one without. -->

## Residue

<!-- Each item this PR leaves for later (a stay, an untested path, a divergence to fix), with its reason and a link to the comment on the open issue that will do it (docs/planning.md#issue-placement-and-deferral), or "None". ci.py enqueue refuses an item without such a link. -->

## Checks

<!-- List exact commands and results, one line each. Name the harness scenarios that exercise the component. -->

## Metrics

<!-- Paste python3 tools/port-metrics.py: keep original C++ retired, fork glue added and removed, and signed net glue separate. Conversions report net glue. If original retirement is no greater than net glue plus tooling added, explain why. Use --whole-fork for total retirement and simulation-source share. This measures source lines, not behavioral completion. -->

## Known limits

<!-- Notes that hand no work on, such as a quirk the original shares or a departure from the plan, or "None". Work for an issue or a phase goes under Residue. -->

<!--
Review report (reviewer posts it as a separate comment):
Reviewed commit: <sha>
Agent: <path> | Model: <exact model> | Reasoning effort: <effort>
Findings: <Major findings, 1-3 sentences each: severity, file:line, departure, Trigger (required for every Major), check/reading, remedy. A duplicate callback or an orphan body, export or declaration is a Major finding. Concise one-line Minor notes above Disposition keep acceptance. Write "No findings." when there are none.>
Disposition: <accepted | findings to remediate>, <whole PR behaviour | whole PR porting | re-check | the commits a scoped review covers>
A clean acceptance is these four lines (with `Findings: No findings.`). A re-check gives one line per finding: resolved in <sha>, or what remains.
Shared credentials require an attributed report, not a GitHub platform approval.
-->
