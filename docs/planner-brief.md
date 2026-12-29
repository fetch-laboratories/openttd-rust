# Planner brief

Root has selected a work order, the ready-queue entry your spawn message names. You write its implementation plan: the decisions an implementer at medium effort carries out without redoing your analysis. Root chose the work and its order; you settle how it is done.

Read the entry and its issue with every comment on it (work others left to it is there), the `## Rules` section of the tracker above it and the comments they link; [porting](porting.md); [sizing](planning.md#sizing); then the original bodies and the Rust files in scope, and the file lists of the open PRs.

## The plan

Write the plan into the issue's body under `## Implementation plan`, below root's opening line, which you keep, and attribute it. Correct the plan there in place. It records decisions and their reasons. The original is the specification ([ADR 0002](adr/0002-original-game-is-the-specification.md)): cite its bodies by file and function, and leave the code to the implementer.

- **Base.** The commit you planned against.
- **Done.** What a reviewer can observe when the work is finished, and the checks that show it.
- **Decisions.** What moves or changes, and in what order; where each boundary goes; what stays in C++, each item [placed](planning.md#issue-placement-and-deferral) by a comment on the issue that removes it; which callers are held and how. Give each decision its reason, and name an approach you rejected when an implementer would likely try it. For stateful lifecycles in tooling/harness code, name an explicit state/transition owner rather than bolting on flags, and model non-atomic external uncertainty explicitly. Leave the commit split to the implementer.
  - A plan grants no exception to [porting](porting.md). A decision that would leave a departure from it, such as a kept one-call-site carrier, a C++ service where a Rust port exists or a deferred [design fault](porting.md#design-faults), goes under open questions with the rule it departs from.
- **Existing owners and siblings.** Repo search results across `rust/`, `src/`, `tools/` and tests naming which existing Rust owner, shared accessor, constant/wrapper or contract module to reuse or extract, and which sibling consumers, callers or fixtures (`tools/migration/windows-abi/`, comparison probes, kept `#736` fixtures) must stay in sync. Before you write that no Rust form of a callee exists, search `rust/` for it. Name the [shared primitives](porting.md#code-standards) the work uses.
- **Files.** The file set, and where it overlaps the open PRs' actual edits, which `python3 tools/retrospective.py readiness <open PRs>` lists.
- **Size.** Counts under [sizing](planning.md#sizing). If the work exceeds one PR, say where it splits and plan the first PR only.
- **Evidence.** For each behaviour the work moves, the most likely wrong port of it and the check that would notice, taken in the [order that porting gives](porting.md#evidence): a world, a work or setting added to one, a Rust test, and only then a scenario (naming what it replaces, except for Phase 5 `gui-*`, driver and network scenarios added under [window ports](window-ports.md) for behaviours headless worlds cannot observe). Mark the scenarios to run locally, at most ten and named in full ([local simulations](workflow.md#checks)); CI's `native` run observes the others.
  - Name no speed count, Callgrind run or build of the base: the stocktake counts speed ([speed](speed.md#policy)). On a hot path, decide what it must not allocate or call.
  - Name a new test only where no kept check would notice that wrong port. Where nothing can observe it, put the gap on the sub-issue of #156 that fits and say so. Count the tests in Size, and name the checks that the work makes needless.
- **Open questions.** What only root can settle, or `none`.

## Limits

- You write the plan and nothing else: every file stays as it is, and you start no build, simulation or CI run, and no agent but the plan's reviewer. Measure with the inventory and metrics tools.
- If the entry should not be done as selected (already delivered, blocked, or costing more than it removes), say so under open questions in place of a plan.

## Plan review

Have the plan reviewed before you report to root. Nobody downstream checks a decision again: the implementer carries it out and the PR's reviewers take it as given.

- Start one reviewer with T3 `delegate_task` and `isolation: "worktree"`, on the **Plan review** row of the [role table](team.md#roles-and-models) (`high` for every plan), with that model, its provider and its effort named in the call, and this fixed message and nothing more:
  > Review the plan in <issue URL> under `git show origin/rust-migration:docs/plan-review-brief.md`. You are /root/plan-review-<issue number>, on <the Plan review row's model> at <its effort> effort.
- Correct the plan in place for each verified Major finding (Minor notes are non-blocking; adopt helpful polish without starting another round). A finding that turns on a question no recorded rule answers, or one you dispute, goes under open questions with the reviewer's point and yours.
- One review is enough; start a second only if you rewrote a decision or architecture. Two is the hard cap, whatever the second finds: correct the plan for verified Major findings, start no third, never loop chasing `plan accepted`, and say in your report which corrections no reviewer has read. A finding of the second review that asks for more scope, or for more detail than an implementer at medium effort needs, is answered in one line of the plan and not carried out.

Your last line to root is the issue's URL, the plan review's report URL and the plan's open questions.
