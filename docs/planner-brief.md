# Planner brief

Root has selected a work order, the ready-queue entry your spawn message names. You write its implementation plan: the decisions an implementer at medium effort carries out without redoing your analysis. Root chose the work and its order; you settle how it is done.

Read the entry and its issue with every comment on it (work others left to it is there), the `## Rules` section of the tracker above it and the comments they link; [porting](porting.md); [sizing](planning.md#sizing); then the original bodies and the Rust files in scope, and the file lists of the open PRs.

## The plan

Write the plan into the issue's body under `## Implementation plan`, below root's opening line, which you keep, and attribute it. Correct the plan there in place. It records decisions and their reasons. The original is the specification ([ADR 0002](adr/0002-original-game-is-the-specification.md)): cite its bodies by file and function, and leave the code to the implementer.

- **Base.** The commit you planned against.
- **Done.** What a reviewer can observe when the work is finished, and the checks that show it.
- **Decisions.** What moves or changes, and in what order; where each boundary goes; what stays in C++, each item [placed](planning.md#issue-placement-and-deferral) by a comment on the issue that removes it; which callers are held and how. Give each decision its reason, and name an approach you rejected when an implementer would likely try it. For stateful lifecycles in tooling/harness code, name an explicit state/transition owner rather than bolting on flags, and model non-atomic external uncertainty explicitly. Leave the commit split to the implementer.
  - A plan grants no exception to [porting](porting.md). A decision that would leave a departure from it, such as a kept one-call-site carrier, a C++ service where a Rust port exists or a deferred [design fault](porting.md#design-faults), goes under open questions with the rule it departs from.
- **Existing owners and siblings.** Repo search results across `rust/`, `src/`, `tools/` and tests naming which existing Rust owner, shared accessor, constant/wrapper or contract module to reuse or extract, and which sibling consumers, callers or fixtures (`tools/migration/windows-abi/`, comparison probes, kept `#736` fixtures) must stay in sync. Before you write that no Rust form of a callee exists, search `rust/` for it. Name the [shared primitives](porting.md#code-standards) the work uses: `record_accessors!`, `impl_enum_bitset!`, `pool_record!`/`pool_id!`, `saveload::chunks::chunk!`, `service_table!` (required for each new or touched service table), and in tests `isolate_test!` and `map_func::fixture::install`/`without_tiles`.
- **Files.** The file set, and where it overlaps the open PRs' actual edits, which `python3 tools/retrospective.py readiness <open PRs>` lists.
- **Size.** Counts under [sizing](planning.md#sizing). If the work exceeds one PR, say where it splits and plan the first PR only.
- **Parallel parts.** For a PR over about 3,000 changed lines, say whether [several implementers](team.md#several-implementers-on-one-work-order) can write it at once. If so, name the shared first commit (records, types, table headers that every part uses), then two or three parts with their file lists, sizes and narrow checks. No file is in two parts, and no part calls a signature another part changes. If the work does not cut that way, say what ties it together in one line; do not bend the design to make parts.
- **Evidence.** The fixtures and comparisons the implementer runs, and what each new test must show. Mark the scenarios to run locally, at most ten and named in full ([local simulations](workflow.md#checks)); CI's `native` run observes the others.
  - Name a new test only for a body or decision the work moves into Rust that no scenario or kept test observes, and name the fixture that produces it: one that exists, or that fits in the files the work finishes. Where no such fixture exists, put the gap on the sub-issue of #156 that fits it in place of the test and say so. Count the tests in Size.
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
