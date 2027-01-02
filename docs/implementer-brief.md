# Implementer brief

Read this brief, your work order's implementation plan (in the issue body your spawn message names), the tracker's `## Rules` and linked comments, the named original bodies, [porting](porting.md), [workflow](workflow.md) and [background jobs](team.md#background-jobs).

## Following the plan

Carry out the plan in a PR closing its issue. Do the work yourself: start no agent besides your PR's reviewers (any editing or building helper counts as an [implementer](team.md#slots)). If the tree contradicts the plan or a decision is wrong, take the better course and record the departure and reason in the PR body; ask root first only if it changes what the work order delivers.

## Finishing a pass or port

A Rust game-code change is ready for review when nothing remains on the [porting review's list](review-brief.md#a-porting-review). Before the first checkpoint, find [design faults](porting.md#design-faults) in your files and include their repair in the PR's size. Before marking the PR ready:

- Run `python3 tools/code-standards-inventory.py FILE...` on each new or finished Rust file and settle every line; meet [code standards](porting.md#code-standards) before preflight.
- Run `python3 tools/code-standards-inventory.py --compare origin/rust-migration` and put its table in the status comment. Settle each new or grown row, or cite the allowing rule in the PR body; use item-scoped `#[expect(unsafe_code, reason = "...")]` (no JSON record needed, and no record admits another `unsafe_code` form; any other non-exempt suppression needs a [cleanup record](rust-migration.md#cleanup-records)).
- Run the fixtures calling the changed functions (comparison probes and ABI probes under `tools/migration/windows-abi/`). Preflight only compiles them; only a run catches a fixture relying on a replaced service read.
- Count no speed, even where the plan asks ([speed](speed.md#policy)).
- Write each test and scenario observation in the plan's Evidence. Work you leave, such as an observation in-scope fixtures cannot build (on the sub-issue of #156 that fits it) or a stay the plan did not place, goes in a comment on the open issue that will do it, linked from the PR's Residue; `ci.py enqueue` refuses an item without one.
- For an ownership port, run `python3 tools/port-metrics.py` for the PR body's Metrics section and keep the owning Rust module's `//!` doc comment current.

## Messaging root

Send `t3_thread_send` to root's thread only when the queue merges or removes the PR (one line: PR, head, outcome), when `ci.py enqueue` stops at the review-round limit for root to read what is left, for a root-only question, or for a stop you cannot pass. Waiting turn ends do not reach root ([background jobs](team.md#background-jobs)). On a permanent stop, report what you delivered, what stays in C++, exact commands, limits and the next action.

## Starting reviewers

**Review before the full checks** (for a port). Reviewers read code and take about 10 minutes; a native build and a full preflight take an hour on a busy host, and every fix after them repeats both. So when the code is complete, `cargo check`, Clippy, `tools/platform-clippy.py` (Windows and 32-bit Linux), `tools/lint-ratchet.py ruff`, `tools/lint-policy.py` and the unit tests of the changed modules pass, the changed C++ compiles as single objects and the code standards inventory is settled, push a [checkpoint](workflow.md#commits-and-pushes) and start both first-stage reviewers on the draft, with the native build beside them. Then fix their findings and the build's together and finish the cleanup records. Check `python3 tools/ci.py state PR` before any base update or full preflight ([integration](workflow.md#integration)): if `state` names conflicting PRs ahead (`queued` or accepted earlier), run the re-check on your own base without a base update, full preflight, `ready` or `native`, then wait via its `land-wait` command once accepted and take one base update. Build before preflight too: it reads the build's warnings and fails on one in a changed C++ file that MSVC also gives, such as an unused parameter. When no conflicting PR is ahead, run CTest, the scenarios and the full preflight and mark the PR ready, with the re-check beside them, and request `native` once the head is stamped. Only a port likely to fail in `native` requests it earlier, before the local build (`--unstamped 'before the local build'`): each such run is paid. Name every commit since the reviewed head in the re-check. `ci.py reviewer` runs a mechanical and fix-commit audit (`tools/fix_audit.py`) before `porting` (refusing mechanical unsafe/allocation blockers) and before `recheck` (printing flagged sites and Stage-1 Majors on the first call, then requiring `--audited "checked: ..."` once settled, #1729). A port that deletes or changes a C++ member or export also compiles every console adapter in `tools/simulation/` for both roles first: CTest builds none of them, `orphan-exports.py` reads no macros (`FIXTURE_GET` and `FIXTURE_SET` paste accessor names together), and `rails.py` and `signals.py` compile original sources against our headers. A PR that removes a witness or counter searches `tools/simulation/` for its name and runs one scenario of each adapter that reads it before its first `native`. New Rust tests: run `python3 tools/test-kernel-state.py` too (one second); it reads each file on its own and refuses a `thread_local!` without its own `#[cfg(test)]`.

Otherwise, when [ready](#finishing-a-pass-or-port), start `ci.py request PR --profile native --wait` and `ci.py ready PR --wait` in the background and launch reviewers immediately without waiting on either; record `native` when it arrives and fix any failure in parallel.

Use the `delegate_task` call printed by `python3 tools/ci.py reviewer PR KIND` verbatim so it uses the [role table](team.md#roles-and-models)'s review model (`--model` and `--effort` replace it where the user named others for the session) and fixed message under [review](workflow.md#review). `KIND` is `behaviour`, `porting`, `recheck --commits <SHAs>`, or `base`/`simulation`/`records --commits <SHAs>` (for `base`, the merges and the commits that adopt what they brought).

`ci.py reviewer` enforces the three-round and stage review limits ([ADR 0059](adr/0059-at-most-three-review-rounds.md)). `--override REASON` (logged; for root or an agent root authorizes) passes a stage limit, never the three rounds. Use `--again [NAME]` after a failed dispatch and `--release NAME` after an exit with no report.


Each reviewer's final message (URL and disposition) wakes you. If a tool call is cancelled as that message arrives, read the message, rerun the call and continue unless told to stop ([spawning](team.md#spawning)).
