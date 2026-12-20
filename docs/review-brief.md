# Review brief

Your spawn message names the review: behaviour or porting (whole PR or named commits), re-check, records review, or plan review. Follow that section only; parallel behaviour and porting reviewers leave each other's section alone.

## Before reviewing

1. Read [porting](porting.md), [review](workflow.md#review) and this brief from `origin/rust-migration` (`git show origin/rust-migration:docs/review-brief.md`), since an older PR head may carry outdated rules.
2. Read the stream issue's `## Rules`, linked issue comments, the implementation plan in the closed issue's body, the PR body (including flagged points), the branch's cleanup records file and earlier review reports.
3. Check out the reviewed head and read the pinned original via `python3 tools/migration.py original show|grep` ([reading the original](rust-migration.md#repository-and-reference)).

For PR reviews, **The plan** and **Recorded exceptions** apply to both behaviour and porting: an unrecorded departure from the implementation plan is a finding (while a reviewed plan decision is not unless the code disproves a stated fact); and recording a departure in the PR body does not settle it—rule on each one by naming the allowing rule, ruling or owning issue, or report it as a finding.

## Report only

Do not commit, push, request Full or merge.

## A behaviour review

Verify each changed body does what the original does.

- **Same operations, same order.** Read every changed body beside its original callee by callee (not only against earlier Rust): guards, fatal paths, assertions, widths, return values, service/command calls, random draws, partial effects on early return and lifetimes. Manually compare every error string and parameter for commands, loads and scripts.
- **Evidence.** A changed path newly left unreached or unobserved by cited scenarios and tests is a finding.
- **Non-game-code PRs.** Review alone. The plan and the tool's prior behaviour stand for the original: check each planned case, failure, signal and race, verify tests break if behaviour drops, and check Python [code standards](porting.md#code-standards). Also rule on recorded exceptions and cleanup records as a porting reviewer would.

## A porting review

Verify each changed body reaches what it uses per [porting](porting.md).

- **Each call, access and comment.** Compare every changed body beside its original against [boundary](porting.md#boundary), [design faults](porting.md#design-faults), [callees and shared accessors](porting.md#callees-and-shared-accessors), [map access](porting.md#map-access), [original vocabulary](porting.md#original-vocabulary) and [comments](porting.md#comments):
  - Search `rust/` for the Rust port or shared definition of every original helper, virtual method, accessor, constant or type; forbid hand-written equivalents, direct field reads, raw integers or C++ services.
  - For each C++ service call, inspect its body and call-site count: flag single-site services (unless [design faults](porting.md#design-faults) allows calling unported original code in an ownership port), reads of Rust-owned fields, callbacks into Rust, or duplicates.
  - Compare record-lookup counts (station, vehicle, town, map view) against the original: once per entry, not per field or call.
  - Comments state what the code does and carry the original body's explanatory comments.
- **Every line in scope.** Flag any porting departure in lines scoped by [code standards](porting.md#code-standards). Run `python3 tools/code-standards-inventory.py FILE...` through its totals line and judge each row; the list is not the whole check.
- **Cleanup records.** Checks enforce form, not truth ([cleanup records](rust-migration.md#cleanup-records)). Judge each growth/lint exception, carry pair and suppression. If allowed by [porting](porting.md) with a non-placeholder owner and condition, tightening wording (`reason`, `retiring_owner`, `retirement_condition`, `existing_alternatives`, `source_contract`) or the retiring owner/phase is one `Record wording:` line under the disposition (keeps acceptance). Disallowed exceptions, wrong carry pairs, placeholder/omitted owners, or misstated operations/safety obligations are findings.

## A re-check

Read only fixing commits (not the PR again) against the named reports ([review](workflow.md#review)). An accepted re-check or any closure check is the PR's last review (except pending cleanup records or changed `unsafe_code` items, which take a [records review](#a-records-review)).

- State for each earlier finding whether its fixing commit resolves it or the implementer's citation allows it.
- Run `python3 tools/ci.py acceptances <PR> --head <reviewed SHA>`, judge every pending cleanup record and unaccepted `unsafe_code` item as in [a records review](#a-records-review), and include the fenced `cleanup-acceptance` block (full 40-digit reviewed head SHA) for each that holds.
- Raise new findings only in lines changed by fixing commits, in judged pending records/`unsafe_code` items (including obligations Rust adds beyond the original), or for behaviour differences on producible game input anywhere.
- Anything else is one line under the disposition (neither changes it nor withholds acceptance; fixed without further review or recorded as residue).

## A records review

Restores acceptance lost when a fix touched a cleanup record or `unsafe_code` item ([review](workflow.md#review)); it does not re-review the fixes.

- At the PR's current head (never a superseded commit), run `python3 tools/ci.py acceptances <PR> --head <reviewed SHA>` and judge every changed **and** remaining pending record or unaccepted `unsafe_code` item under [cleanup records](#a-porting-review) and [where `unsafe` sits](porting.md#where-unsafe-sits) (necessity, minimal scope, added obligations beyond the original).
- Raise other findings only for behaviour differences on producible game input; anything else is one line under the disposition.
- Report as a porting review with its `cleanup-acceptance` block; name the judged items on the bodies-compared line.

## A plan review

Checks an `## Implementation plan` in an issue body before coding starts (against its named Base commit). Do not review the follow-on PR or redesign an acceptable plan. Read [porting](porting.md), [planner brief](planner-brief.md) and [sizing](planning.md#sizing).

Evaluate each decision, then Done, Files, Size and Evidence:
- **Rules.** Would any decision leave a porting violation in finished files (design fault, wrong C++ service, duplicate accessor, orphan, dropped assertion/comment, over-limit params)? Anything deferred, left in C++ or excepted needs an allowing rule, ruling or owning issue; a plan grants no exception.
- **Facts.** Verify claims (counts, callers, line numbers, existing Rust forms, original behaviour, touched files) by search/read; false claims are findings.
- **Feasibility.** Check buildability and lint gates (`migration/lints/clippy.toml`, [quick cleanup checks](rust-migration.md#quick-cleanup-checks)).

Post one issue comment starting `Reviewed plan: #<issue> at <commit>`, attributed as required, via `python3 tools/ci.py report --issue <issue> --agent <your name> --body-file FILE` (file under `.local`; no hand-written `gh api`). Include:
- **Findings.** 1–3 sentences each (decision/section, defect, command/result, remedy).
- **Claims tested.** One line per claim (claim, command, result), plus untestable claims.
- Disposition: `plan accepted` or `findings to remediate`.

Final line: report URL and disposition.

## Policy questions

Resolve from recorded stream decisions, `docs/adr/` and docs, citing the source. Unanswered questions go in the report; tell the implementer, who asks root.

## Checks

Confirm suspected differences with the narrowest check (`python3 tools/migration.py exec -- cargo test ...`, `rust-checks`, or named scenarios). Run long jobs in the background ([background jobs](team.md#background-jobs)). Keep `TMPDIR` and build output under your worktree's `.local` (you may borrow a matching-stamp build read-only; cite its commit).

## Report

Post one PR comment using the PR template's review skeleton, starting `Reviewed commit: <sha>` and attributed per [AGENTS.md](../AGENTS.md#every-agent). Write under `.local` and post/update with `python3 tools/ci.py report <PR> --agent <your name> --body-file FILE` (no hand-written `gh api`).

- Findings only (omit unchanged code and passing checks). Text-only points (PR body, `Record wording:`, status comment) are one line under the disposition and do not change it.
- Each finding (1–3 sentences): `file:line` at reviewed head, departure, check/reading that found it, suggested remedy.
- Re-check: one line per earlier finding (`resolved in <sha>`, or what remains).
- One line per allowed recorded exception (exception and allowing source).
- Behaviour/porting reviews name every changed body compared with its original (uncompared bodies are not reviewed; say so).
- Porting, solo behaviour, re-check, closure check and records reviews accepting any cleanup record/suppression add the fenced `cleanup-acceptance` block ([cleanup records](rust-migration.md#cleanup-records)) to this same report.
- End with disposition and review (e.g. `accepted, whole PR porting` or `findings to remediate, whole PR behaviour`). Post when source review finishes; do not wait for CI.

Final line: `PR <url>, head <SHA>, checks and reviews <state>`, then report URL and disposition (or job ID if waiting).
