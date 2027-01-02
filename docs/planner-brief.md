# Planner brief

Root has selected a work order, the ready-queue entry your spawn message names. You write its implementation plan: the decisions an implementer at medium effort carries out without redoing your analysis. Root chose the work and its order; you settle how it is done.

Read the entry and its issue with every comment on it (work others left to it is there), the `## Rules` section of the tracker above it and the comments they link; [porting](porting.md); [sizing](planning.md#sizing); then the original bodies and the Rust files in scope, and the file lists of the open PRs.

## The plan

Write the plan into the issue's body under `## Implementation plan`, below root's opening line, which you keep, and attribute it. Correct the plan there in place. It records decisions and their reasons. The original is the specification ([ADR 0002](adr/0002-original-game-is-the-specification.md)): cite its bodies by file and function, and leave the code to the implementer.

- **Base.** The commit you planned against.
- **Done.** What a reviewer can observe when the work is finished, and the checks that show it.
- **Decisions.** What moves or changes, and in what order; where each boundary goes; what stays in C++, each item [placed](planning.md#issue-placement-and-deferral) by a comment on the issue that removes it; which callers are held and how. Give each decision its reason, and name an approach you rejected when an implementer would likely try it. For stateful lifecycles in tooling/harness code, name an explicit state/transition owner rather than bolting on flags, and model non-atomic external uncertainty explicitly. Leave the commit split to the implementer.
  - A plan grants no exception to [porting](porting.md). A decision that would leave a departure from it, such as a kept one-call-site carrier, a C++ service where a Rust port exists or a deferred [design fault](porting.md#design-faults), goes under open questions with the rule it departs from.
- **Existing owners and siblings.** Run `python3 tools/plan-check.py delete` (with `--delete`, `--retire-symbol`, `--retire-export`, `--retire-scenario`, and `--check-symbol` for every cited Rust symbol/visibility) to catch broken `#include`s, surviving callers, cascade orphans (free functions, C++ member wrappers, alias globals, exported statics, fixture helpers), stale `kept-fixture-exports.txt` rows, and scenario-list floors before review. Name which existing Rust owner, shared accessor, constant/wrapper, [shared primitives](porting.md#code-standards) or contract module to reuse or extract, and which sibling consumers (`tools/migration/windows-abi/`, probes, `#736` fixtures) stay in sync. Before you write that no Rust form of a callee exists, search `rust/` for it.
- **Files.** The file set, and where it overlaps the open PRs' actual edits, which `python3 tools/retrospective.py readiness <open PRs>` lists.
- **Size.** Counts under [sizing](planning.md#sizing) (use `plan-check.py delete`'s physical line totals). If the work exceeds one PR, say where it splits and plan the first PR only.
- **Evidence.** For each behaviour moved — and every distinct check in any retired console adapter or test — name the most likely wrong port and the check that notices it in [porting's order](porting.md#evidence), verified in live code to observe that exact branch/field (never backfill `test_kit`/`test_tables` mock game-state tests). Run `python3 tools/plan-check.py save <sav>...` for every save a new or edited scenario uses (never assume `NGRF`, `command_pause_level`, `PLYR`, `MAPH`, or mid-load vehicles). Mark local scenarios, at most ten and named in full ([local simulations](workflow.md#checks)); CI's `native` run observes the others. Keep plans compact at the decision/contract level: read the definition of every helper, setting or flag you cite rather than pre-writing uncompiled fixture or script wiring.
  - Name no speed count, Callgrind run or build of the base: the stocktake counts speed ([speed](speed.md#policy)). On a hot path, decide what it must not allocate or call.
  - Name a new test only where no kept check notices that wrong port; put unobservable gaps on the fitting `#156` sub-issue, count tests in Size, and name retired checks.
- **Open questions.** What only root can settle, or `none`.

## Limits

- You write the plan and nothing else: every file stays as it is, and you start no build, simulation or CI run, and no agent but the plan's reviewer. Measure with `plan-check.py` and the inventory/metrics tools.
- If the entry should not be done as selected (already delivered, blocked, or costing more than it removes), say so under open questions in place of a plan.

## Plan review

Have the plan reviewed before you report to root. Nobody downstream checks a decision again: the implementer carries it out and the PR's reviewers take it as given.

- Start one reviewer with T3 `delegate_task` and `isolation: "worktree"`, on the **Plan review** row of the [role table](team.md#roles-and-models) (`high` for every plan), with that model, its provider and its effort named in the call, and this fixed message and nothing more:
  > Review the plan in <issue URL> under `git show origin/rust-migration:docs/plan-review-brief.md`. You are /root/plan-review-<issue number>, on <the Plan review row's model> at <its effort> effort.
- Correct the plan in place for each verified Major finding (Minor notes are non-blocking; adopt helpful polish without starting another round). A finding that turns on a question no recorded rule answers, or one you dispute, goes under open questions with the reviewer's point and yours.
- One review is enough; start a second only if you rewrote a decision or architecture (adding a missed caller, orphan, or check is an in-place fix needing no Round 2). Before starting Round 2, re-run `plan-check.py` on the revised set and verify every newly introduced helper, save premise, or protocol step against live files and the pinned original. Two is the hard cap, whatever the second finds: correct the plan for verified Major findings, start no third, never loop chasing `plan accepted`, and say in your report which corrections no reviewer has read. A finding of the second review that asks for more scope, or for more detail than an implementer at medium effort needs, is answered in one line of the plan and not carried out.

Your last line to root is the issue's URL, the plan review's report URL and the plan's open questions.
