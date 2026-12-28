# Review brief

Your spawn message names the PR review: behaviour or porting (whole PR or named commits), re-check, base review, or records review. Follow that section only; parallel behaviour and porting reviewers leave each other's section alone. Pre-code plan reviews follow the standalone [plan review brief](plan-review-brief.md).

## Before reviewing

1. Read [porting](porting.md), [review](workflow.md#review) and this brief from `origin/rust-migration` (`git show origin/rust-migration:docs/review-brief.md`), since an older PR head may carry outdated rules.
2. Read the stream issue's `## Rules`, linked issue comments, the implementation plan in the owning issue's body, the PR body (including flagged points), the branch's cleanup records file and earlier review reports.
3. Check out the reviewed head and read the pinned original via `python3 tools/migration.py original show|grep` ([reading the original](rust-migration.md#repository-and-reference)).

For PR reviews, **The plan** and **Recorded exceptions** apply to both behaviour and porting: an unrecorded departure from the implementation plan is a finding, while a reviewed plan decision is settled unless live code disproves a stated factual premise (a missed existing owner, unsearched duplicate, or missed contract-coupled sibling counts as a false factual premise). Recording a departure in the PR body does not settle it—rule on each one by naming the allowing rule, ruling or owning issue, or report it as a finding.

## Report only

Do not commit, push, request Full or merge.

## A behaviour review

Verify each changed body does what the original does.

- **Same operations, same order.** Read every changed body beside its original callee by callee (not only against earlier Rust): guards, fatal paths, assertions, widths, return values, service/command calls, random draws, partial effects on early return and lifetimes. Manually compare every error string and parameter for commands, loads and scripts.
- **Alone.** Where the PR gets no porting review (`ci.py reviewer <PR> --check` names its first stage), judge its new and changed `unsafe_code` items too, as [a records review](#a-records-review) does.
- **Evidence.** For each changed body, think of the most likely wrong port of it: a dropped call, a wrong boundary, a swapped argument, a draw too many. If the cited checks would let one pass that a player could meet, that is a finding; the remedy is the first that fits in [porting's order](porting.md#evidence), not a new scenario by default. That a path is reached proves nothing.
- **Non-game-code PRs.** Review alone. The plan and the tool's prior behaviour stand for the original: check each planned case, failure, signal and race, and verify tests break if behaviour drops (Ruff checks Python style). Also rule on recorded exceptions and cleanup records as a porting reviewer would.

## A porting review

Verify each changed body reaches what it uses per [porting](porting.md).

- **Each call, access and comment.** Compare every changed body beside its original against [boundary](porting.md#boundary), [design faults](porting.md#design-faults), [callees and shared accessors](porting.md#callees-and-shared-accessors), [map access](porting.md#map-access), [original vocabulary](porting.md#original-vocabulary) and [comments](porting.md#comments):
  - Search `rust/` for the Rust port or shared definition of every original helper, virtual method, accessor, constant or type; forbid hand-written equivalents, direct field reads, raw integers or C++ services.
  - For each C++ service call, inspect its body and call-site count: flag single-site services (unless [design faults](porting.md#design-faults) allows calling unported original code in an ownership port), reads of Rust-owned fields, callbacks into Rust, or duplicates.
  - Compare record-lookup counts (station, vehicle, town, map view) against the original: once per entry, not per field or call.
  - Comments state what the code does and carry the original body's explanatory comments.
- **Every line in scope.** Flag any porting departure in lines scoped by [code standards](porting.md#code-standards). Run `python3 tools/code-standards-inventory.py FILE...` through its totals line and judge each row; the list is not the whole check. The porting reviewer's report judges in writing every missing comment line that the PR body declares: accepted with its reason, or a finding.
- **Cleanup records.** Checks enforce form, not truth ([cleanup records](rust-migration.md#cleanup-records)). Judge each non-exempt JSON record (growth exception, non-exempt suppression, carry pair) and any exempt `#[expect(unsafe_code)]` item directly. If allowed by [porting](porting.md) with a non-placeholder owner and condition, tightening wording (`reason`, `retiring_owner`, `retirement_condition`, `existing_alternatives`, `source_contract`) or the retiring owner/phase is one non-blocking `Minor` (`Record wording:`) line above the closing disposition (keeps acceptance). Missing or stale `growth-ratchet.py` line counts on an unstamped draft are likewise a non-blocking `Minor` note (preflight enforces the exact counts before ready/queue, so do not burn a review round on them). Disallowed exceptions, wrong carry pairs, placeholder/omitted owners, or misstated operations/safety obligations are Major findings.

## A re-check

Read only fixing commits (not the PR again) against the named reports ([review](workflow.md#review)), and the conflict resolutions of any base update since them. An accepted re-check or any closure check is the PR's last review (except, within the [three rounds](workflow.md#review), pending cleanup records or post-review changed `unsafe_code` items, which take a [records review](#a-records-review)).

- State for each earlier finding whether its fixing commit resolves it or the implementer's citation allows it. Name on the closing disposition line each base-update merge SHA whose conflict resolutions you read so `ci.py enqueue` credits the coverage.
- Run `python3 tools/ci.py acceptances <PR> --head <reviewed SHA>`, which lists both pending JSON cleanup records and any exempt `#[expect(unsafe_code)]` items whose body changed since the last unsafe-reviewing report (`porting`, a sole `behaviour`, `recheck`, or accepted `records`). Judge each as in [a records review](#a-records-review), emitting a fenced `cleanup-acceptance` block (full 40-digit reviewed head SHA) for each pending JSON record that holds (exempt items need no fence).
- Raise new Major findings only in lines changed by fixing commits, in judged pending records/changed `unsafe_code` items (including obligations Rust adds beyond the original), or for behaviour differences on producible game input anywhere.
- Anything else is a non-blocking `Minor` note above the closing disposition (keeps acceptance; fixed without further review or recorded as residue) or dropped per [severity calibration](#severity-calibration).

## A base review

Covers a conflicting base update (`base` in your task): its conflict resolutions, and the commits named with it, as a behaviour reviewer would ([integration](workflow.md#integration)). `ci.py enqueue` counts only what the report states:

- **Commits.** Name on the closing line the SHA of each merge whose resolutions you read and of each commit you read that moves the branch onto what a named merge brought, or readied it for that merge (an adoption commit). It must not sit after your reviewed commit. Leave out a review fix, which needs a re-check: `enqueue` does not count a commit marked `Found-by: review`.
- **`unsafe_code` items.** Run `python3 tools/ci.py acceptances <PR> --head <reviewed SHA>` and judge the listed items as [a records review](#a-records-review) does, whatever commit changed them. List each that holds in the report's `cleanup-acceptance` block, beside any JSON record, as `{"kind": "unsafe_item", "site": "<site as printed>"}`, with `head` the full reviewed SHA. An item you do not list stays pending, and so does one changed after your reviewed commit. `ci.py` reads this list in every accepted report, whatever its kind.

## A records review

Covers pending non-exempt cleanup records or `unsafe_code` items changed after the last unsafe-reviewing report ([review](workflow.md#review)); it does not re-review the fixes.

- At the PR's current head (never a superseded commit), run `python3 tools/ci.py acceptances <PR> --head <reviewed SHA>` (lists both pending JSON cleanup records and any exempt `#[expect(unsafe_code)]` items whose body changed since the last `porting`, sole `behaviour`, `recheck`, or accepted `records` report). Judge every listed item (pending JSON records and changed exempt `#[expect(unsafe_code)]` items) under [cleanup records](#a-porting-review) and [where `unsafe` sits](porting.md#where-unsafe-sits) (necessity, minimal scope, added obligations beyond the original).
- Raise other Major findings only for behaviour differences on producible game input; anything else is a non-blocking `Minor` note above the closing disposition or dropped.
- Report as a porting review, emitting a `cleanup-acceptance` block for any pending JSON record that holds (no fence needed for exempt `#[expect(unsafe_code)]` items); name the judged items on the bodies-compared line.

## Severity calibration

Accepting a clean PR with `No findings.` (or non-blocking `Minor` notes only) is a successful review; never hunt for obscure edge cases to justify `findings to remediate`. A synthetic reproduction proves technical reachability, **not** materiality — never escalate an issue to **Major** solely because a crafted test or impossible setup can trigger it.

Classify every candidate issue by its **realistic trigger** and **material impact** in this repo's operating domain:

- **Major (blocking — produces `findings to remediate`):** Either a verified [porting](porting.md), cleanup-record, or unrecorded-plan-departure rule violation on lines in scope, or a defect with **both**:
  1. **Realistic trigger** — reachable via producible game input (gameplay, saves, scripts, NewGRFs, multiplayer, live C++/Rust callers), normal workflows or documented CLI/API usage (for tools/CI/harness), ordinary operational faults (network/CI/process errors, crashes/restarts, omitted defaults, replay/resume), or a regression test/check that cannot fail on the defect it claims to guard.
  2. **Material impact** — wrong game behaviour, RNG or state-write order divergence, crash or Rust UB/aliasing beyond the original, resource/data/artifact loss, silent bypass, broken supported workflow, or a dead regression test.
- **Minor (non-blocking — keeps `accepted` when no Major exists):** Real but low-impact issues, reuse/clarity/test-shape polish, `Record wording:` / PR-body / status-comment text tweaks, or tooling CLI/config surface ambiguity (unsupported option combinations accepted silently, defensive validation hardening against unusual non-adversarial inputs, or minor metadata/parity drift that does not break supported workflows or game comparisons). Report as concise one-line `Minor` notes above the closing disposition.
- **Drop (do not report as Major or Minor):**
  - **Contrived or pathological inputs:** failures requiring adversarial/nonsensical setups, formats/states/pointers actual game code or callers never emit, degenerate ULP/float boundaries outside original behaviour, or impossible directory/repo layouts.
  - **Synthetic fault injection and speculative micro-races:** faults requiring an OS/syscall error injected between two adjacent operations (`EIO`/`ENOSPC` on a tiny metadata write or `fsync`), simultaneous unrelated faults, millisecond races on idle state outside the repo's real concurrency model, environmental faults excluded by [boundary](porting.md#boundary) (allocation failures, debug/log I/O errors), hypothetical failures in internal tooling that cannot change a comparison, CI or speed result ([cost decisions](planning.md#cost-decisions)), or scope inflation beyond the work order's invariants.

## What is not a finding

- **Unrelated untouched code:** pre-existing code outside the PR's scope (file an issue if serious). This does **not** exempt sibling files that duplicate the PR's new logic or break/drift under a contract, layout or default this PR changes.
- Subjective naming, formatting or style preferences not backed by [porting](porting.md) or a linter.
- **Already-settled design decisions** from a reviewed plan, unless live code disproves a stated factual premise (a missed existing owner, unsearched duplicate or missed contract-coupled sibling counts as a false factual premise).
- Choosing safe `fn` vs `unsafe fn` for a function relying only on the module's game-precondition contract ([where `unsafe` sits](porting.md#where-unsafe-sits)), or reordering reads with no write, call or RNG draw between them ([fidelity](porting.md#fidelity)).
- Asking for new tests on non-behavioral fixes (prose, comments, renames) or repeating a rule's full matrix at higher layers when a cheaper canonical test or scenario already covers it.
- Findings that conflict with a recorded rule.

## Policy questions

Resolve from recorded stream decisions, `docs/adr/` and docs, citing the source. Unanswered questions go in the report; tell the implementer, who asks root.

## Checks

Confirm suspected differences with the narrowest check: `python3 tools/migration.py exec -- cargo test ... NAME` for the tests that show one, or named scenarios. Do not repeat what every head gets from preflight, Quick and `native`: a whole-crate `cargo test`, `rust-checks`, Clippy, `orphan-exports.py`, `growth-ratchet.py` (#1452). Run long jobs in the background ([background jobs](team.md#background-jobs)). Keep `TMPDIR` and build output under your worktree's `.local` (you may borrow a matching-stamp build read-only; cite its commit).

## Report

Post one PR comment using the PR template's review skeleton, starting `Reviewed commit: <sha>` and attributed per [AGENTS.md](../AGENTS.md#every-agent). Write under `.local` and post/update with `python3 tools/ci.py report <PR> --agent <your name> --body-file FILE` (no hand-written `gh api`).

- Findings only (omit unchanged code and passing checks; write `No findings.` when none exist). Non-blocking `Minor` notes (including PR-body, `Record wording:` and status-comment text points) are one line each above the closing disposition and do not withhold acceptance.
- Each Major finding (1–3 sentences): severity (`Major`), `file:line` at reviewed head, what rule/spec/behaviour it departs from, **`Trigger:`** (required for every Major — how producible game input, a live caller or a realistic operational failure hits this in practice; for a pure porting/records rule violation on lines in scope, name the violated rule and call site; downgrade to `Minor` or drop if only reachable via a synthetic/adversarial setup), check/reading that found it, and concrete remedy.
- Re-check: one line per earlier finding (`resolved in <sha>`, or what remains).
- One line per allowed recorded exception (exception and allowing source).
- Behaviour/porting reviews name every changed body compared with its original (uncompared bodies are not reviewed; say so).
- Porting, solo behaviour, re-check, closure check, base and records reviews accepting any pending non-exempt JSON cleanup record add the fenced `cleanup-acceptance` block ([cleanup records](rust-migration.md#cleanup-records)) to this same report (exempt `#[expect(unsafe_code)]` items are judged directly in the report with no fence, except in [a base review](#a-base-review), which lists them).
- End with the closing disposition line (must be the last non-empty, unfenced, non-attribution line for `ci.py report`): `accepted, <scope>` (no Major findings) or `findings to remediate, <scope>` (one or more Major findings), e.g. `accepted, whole PR porting` or `findings to remediate, whole PR behaviour`. Post when source review finishes; do not wait for CI.

Final line: `PR <url>, head <SHA>, checks and reviews <state>`, then report URL and disposition (or job ID if waiting).
