# Implementer brief

Read this brief, your work order's implementation plan (in the issue body your spawn message names), the tracker's `## Rules` and linked comments, the named original bodies, [porting](porting.md), [workflow](workflow.md) and [background jobs](team.md#background-jobs).

## Following the plan

Carry out the plan in a PR closing its issue. Do the work yourself: start no agent besides your PR's reviewers (any editing or building helper consumes a [slot](team.md#slots); only root starts [partners](team.md#several-implementers-on-one-work-order)). If the tree contradicts the plan or a decision is wrong, take the better course and record the departure and reason in the PR body; ask root first only if it changes what the work order delivers.

## Finishing a pass or port

A Rust game-code change is ready for review when nothing remains on the [porting review's list](review-brief.md#a-porting-review). Before the first checkpoint, find [design faults](porting.md#design-faults) in your files and include their repair in the PR's size. Before marking the PR ready:

- Run `python3 tools/code-standards-inventory.py FILE...` on each new or finished Rust file and settle every line; meet [code standards](porting.md#code-standards) before preflight.
- Run `python3 tools/code-standards-inventory.py --compare origin/rust-migration` and put its table in the status comment. Settle each new or grown row, or cite the allowing rule in the PR body; use item-scoped `#[expect(unsafe_code, reason = "...")]` (no JSON record needed; any non-exempt suppression, such as `#[allow(unsafe_code)]` or reasonless `#[expect(unsafe_code)]`, needs a [cleanup record](rust-migration.md#cleanup-records)).
- Run the fixtures calling the changed functions (comparison probes and ABI probes under `tools/migration/windows-abi/`). Preflight only compiles them; only a run catches a fixture relying on a replaced service read.
- Run here only the few scenarios that directly exercise the changed bodies ([local simulations](workflow.md#checks)); the rest of the plan's Evidence is observed by the `native` run.
- Write each test and scenario observation in the plan's Evidence. If one cannot be built from in-scope fixtures, record the departure in the PR body and list the gap on #156.
- For an ownership port, run `python3 tools/port-metrics.py` for the PR body's Metrics section and keep the owning Rust module's `//!` doc comment current.

### Speed check

Where the plan includes a speed check, count instructions at base and head:

- Start `python3 tools/migration.py simulate SCENARIO... --pass-count` (only the plan's scenarios) in the background when marking the PR ready, without waiting to start reviewers. Skip a base count already taken at the same commit (yours or root's retained stocktake profile; see [speed](speed.md)).
- Copy both Callgrind outputs out of `.local/simulation/` (it retains only the ten newest runs) until merge. Attribute any count rise to functions from both outputs in the PR body—staying under the bound is not an explanation—and fix worthwhile rises in the active fix round.
- Re-count only at the final head when a fix or base update touched the measured path, beside final preflight; enqueue once both pass. Wait on a count nowhere else.

## Messaging root

Send `t3_thread_send` to root's thread only when the queue merges or removes the PR (one line: PR, head, outcome), when `ci.py enqueue` stops at the review-round limit for root to read what is left, for a root-only question, or for a stop you cannot pass. Waiting turn ends do not reach root ([background jobs](team.md#background-jobs)). On a permanent stop, report what you delivered, what stays in C++, exact commands, limits and the next action.

## Starting reviewers

**Review before the full checks** (provisional, for a port). Reviewers read code and take about 10 minutes; a native build and a full preflight take an hour on a busy host, and every fix after them repeats both. So when the code is complete, `cargo check`, Clippy and the unit tests of the changed modules pass, the changed C++ compiles as single objects and the code standards inventory is settled, push a [checkpoint](workflow.md#commits-and-pushes) and start both first-stage reviewers on the draft, with the native build beside them. Then fix their findings and the build's together, take the base update, finish the cleanup records, and only then run CTest, the scenarios and the full preflight, mark the PR ready and request `native`, with the re-check beside them. Name every commit since the reviewed head in the re-check. Record in the status comment how many full preflights and native builds the PR took.

Otherwise, when [ready](#finishing-a-pass-or-port), start `ci.py request PR --profile native --wait` and `ci.py ready PR --wait` in the background and launch reviewers immediately without waiting on either; record `native` when it arrives and fix any failure in parallel.

Use the `delegate_task` call printed by `python3 tools/ci.py reviewer PR KIND` verbatim so it uses the [role table](team.md#roles-and-models)'s review model and fixed message under [review](workflow.md#review). `KIND` is `behaviour`, `porting`, `recheck --commits <SHAs>`, or `base`/`simulation`/`records --commits <SHAs>` (for `base`, the merges and the commits that adopt what they brought).

`ci.py reviewer` enforces the three-round and stage review limits ([ADR 0059](adr/0059-at-most-three-review-rounds.md)). `--override REASON` (logged; for root or an agent root authorizes) passes any limit. Use `--again [NAME]` after a failed dispatch and `--release NAME` after an exit with no report.

`ci.py enqueue` enforces those review gates, base-update coverage, acceptances, and post-review exempt `#[expect(unsafe_code)]` body edits, and only names a review that `ci.py reviewer` allows. Pass `--no-recheck REASON` only for rule-exempt fixes (changed exempt `unsafe_code` bodies still need a `records` review when a round remains, [integration](workflow.md#integration)); once all three rounds are used, root reads what is uncovered and queues with `--override REASON`.

Each reviewer's final message (URL and disposition) wakes you. If a tool call is cancelled as that message arrives, read the message, rerun the call and continue unless told to stop ([spawning](team.md#spawning)).
