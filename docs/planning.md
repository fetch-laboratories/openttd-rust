# Planning

## Goal and phases

- Measure distance to the destination, a Rust-only game ([ADR 0001](adr/0001-full-rust-rewrite.md)), by the remaining original and fork C++ in game, tools and tests, including generated code.
- The roadmap sizes these overlapping phases with exit criteria:
  1. Port simulation logic: map generation, landscape and tile loops, towns, industries, vehicles, cargo, economy, link graph, pathfinding and commands that change them.
  2. Move simulation storage: every pool and the map.
  3. Port readers of simulation data: save/load, script API and NewGRF.
  4. Port support code: core, strings, settings, viewport and graphics.
  5. Port the GUI, simulation drawing, networking and platform backends.
  6. Replace or port Squirrel, and delete the last C++.
- Execution order: phase 2, then phases 4, 5 and 6 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited. A pool's save/load chunks and single-pool afterload conversions move with that pool in phase 2.
- Plan only the next phase in the execution order (active phase plans are linked from [the roadmap](roadmap.md)), and decide nothing about a later one unless it affects the current or the next. Once the current phase's last wave of owners is dispatched, or when the current and next phases together hold fewer than three unstarted ownership items that wait on no open PR, root plans the newly adjacent phase in full from current base so it is ready before the ready queue runs dry without planning prematurely at the phase's start.
- A phase exits when its ownership is complete and every remaining body, shell, facade and generated declaration has a named later phase that removes it; an estimate or a forwarding facade is not completed ownership. Recount and place the remainder at each phase exit, each owner in an issue of its own (a tracker comment does not bring it up when its predecessor merges), and plan the newly adjacent phase before the ready queue runs dry.
- The final exit retires all remaining fork C++, generated declarations and native glue, and removes C++ compilation and link targets from the candidate game, tools and tests, with needed evidence ported to Rust or the harness.
- The first issue of each of phases 3 to 6 names the evidence for what the harness cannot see, such as network packets or script API results.
- Replace each other library in `src/3rdparty` along the way: its last C++ user's owner deletes it, so each phase plan names the libraries its owners free. Use a maintained Rust crate when it reproduces observed behavior; otherwise port it. Build a C++ bridge to free a library sooner only when it deletes more C++ than it adds. Plan no Squirrel port ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)).

## Selection

- Fill a free slot with the highest-ranked ready item of the earliest stage in the execution order with ready work.
- In phases 1 and 2, port support code only when a selected component needs it. A port keeping data in C++ behind one setter per field is support code.
- Rank by stage, then by what each item removes, protects or saves: fork C++ removed and state still owned by C++, the speed profile's largest net costs, fidelity risk the harness cannot see, recurring costs such as CI time, and integrated design faults. Ease of scoping does not affect rank.
- Tools and CI work is one batch per [stocktake](root-workflow.md#cadences) interval, in one PR (provisional). At the stocktake root picks its items from those with a measured cost in the window just ended, counted in failed runs, agent calls or minutes of waiting, and opens the batch's issue. The batch also retires the merged [cleanup records](rust-migration.md#cleanup-records) files with `python3 tools/lint-policy.py --retire-records`, so no port PR carries their deletion. Root dispatches the batch within its interval and ranks it against ports by its items' measured cost, as any other item. Apart from build-speed work, a second tools PR in the interval needs a defect that fails other PRs' runs or pushes; while the batch is undispatched, root adds such a defect to it, with its count, in place of that second PR. A new check or gate names the failures it would have caught in that window. A process check, meaning any check but CI at head, has a logged override that root can use, and a check that demands a step first asks the code that allows that step, so that no PR can be stopped with nothing left to do. A [fathom](skills/fathom/SKILL.md)'s fix is its own PR outside the batch ([slots](team.md#slots)).
- Build-speed work runs outside the batch (provisional): #1350, #1349 and #1348, each a PR whose only purpose is to use less CPU time in local builds, tests or preflight. Each holds an implementer slot and ranks ahead of ports not yet dispatched. Under the limit of two implementers one runs at a time, so that a port keeps the other slot; with the limit lifted, several may run on disjoint files.
  - The issue gives the CPU-seconds a run costs now and how many runs a recent session made. Count CPU-seconds, not wall time: with four implementers the host has no idle CPU, so wall time measures the other agents. CPU-seconds rise with load too (one compile took 3.4 alone and 6.2 beside seven others), so compare only figures taken at one load.
  - The PR measures before and after back to back on one tree at one load. Drop an item that saves under 20% of its step or under 5% of the whole build or preflight.
  - This exception ends when those three issues close; later build-speed items join the batch.
- Keep one roadmap work order for ports, maintenance, testing and housekeeping. Upstream unit-test coverage alone does not select a component; do not fall back to utility kernels or `deferred-improvement` issues.
- Select concurrent owners with disjoint state changes. A genuine data or lifetime dependency waits for its owning port.

## Sizing

- Size work in counts, such as lines, files or functions, not durations.
- Size each owner to repay its fixed issue, review and Full cost: fold an item too small for that, and any batch item under about 150 counted C++ lines, into an item of the same phase that shares its files or data.
- Count a diff as the PR will: both sides of each rewritten body, the new tests and probes, the cleanup records and the callers in other files. Plans that left those out came in at a median 1.8 times their estimate over 24 PRs.
- Split an owner across PRs when planning, only at a clean boundary, and only when one PR's diff would exceed about 5,000 changed lines (provisional) or wait on a real state dependency. An implementer that passes the estimate records the size and carries on; it asks root only past 8,000 lines (provisional; root let the PR stand each time it was asked). Keep concurrent owners on disjoint state and files so they do not trigger reviewed base-update conflicts.

## Issue placement and deferral

- Place every open issue in the roadmap: in the work order, selected or queued behind the recorded condition that brings it up for selection; on a tracker's checklist; or excluded with what brings it back, such as an owned issue's result or the `deferred-improvement` policy.
- Create an issue before leaving a component out of the work order. Root places every unplaced issue, the user's included, at startup and each time it plans, and re-checks every exclusion condition; `python3 docs/skills/steer/issues.py` lists them. Return an excluded or paused item when its condition is met.
- A historical mention or completed checklist entry does not place remaining work. Close an issue when its remaining scope finishes.
- A deferral names an owned issue whose result can lift it; waiting on another deferred or unscheduled item is circular.

## Cost decisions

- Estimate and decide every owner's cost by net fork C++ removed, counting C++ under `tools/` and `src/tests`, not original lines retired.
- Decide an ownership port's cost at its first concrete boundary or evidence checkpoint from its fork-C++ change and tooling: make a bounded repair or explain the necessary cost specifically. Run the whole-fork metric there and at the integrating head only.
- The roadmap shows each owner's issue estimate beside its measured change; a revised bound cites its evidence and sits next to the estimate. Do not add separate approval gates or replan solely to force a line ratio; fix source and boundary defects.
- Infrastructure (CI, caches and evidence plumbing) states its expected tooling size in its issue and prefers platform defaults such as LRU eviction and concurrency groups to custom controllers.
- Root decides infrastructure cost at the first draft as for an ownership port; a change that raises paid CI cost needs the user's approval ([ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)). An overrun alone parks nothing. Infrastructure review fixes only defects that can change a game comparison or speed decision; hypothetical defects go in PR limits.
