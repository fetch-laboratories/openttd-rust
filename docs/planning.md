# Planning

## Goal and phases

- Measure distance to the destination, a Rust-only game ([ADR 0001](adr/0001-full-rust-rewrite.md)), by the remaining original and fork C++ in game, tools and tests, including generated code.
- The roadmap sizes these overlapping phases with exit criteria:
  1. Port simulation logic: map generation, landscape and tile loops, towns, industries, vehicles, cargo, economy, link graph, pathfinding and commands that change them.
  2. Move simulation storage: every pool and the map.
  3. Port readers of simulation data: save/load, script API and NewGRF.
  4. Port support code: core, strings, settings, viewport and graphics.
  5. Port the GUI, simulation drawing, networking and platform backends.
  6. Retire C++ test/console evidence ([#736](https://github.com/fetch-laboratories/openttd-rust/issues/736), Catch2), resolve Squirrel ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)), and delete the last C++.
- Execution order: phase 5, then phase 6 (phases 1–4 have exited).
- Plan only the next phase in the execution order (active phase plans are linked from [the roadmap](roadmap.md)), and decide nothing about a later one unless it affects the current or the next; work left to a later phase is a comment on its issue (phase 6: [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)), from which its plan starts. If a `may change: user` ADR gates the next phase, open its `question` issue before the current phase's last wave so the answer can arrive before planning triggers. Once the current phase's last wave of owners is dispatched, or when the current and next phases together hold fewer than three unstarted ownership items that wait on no open PR, root plans the newly adjacent phase in full from current base (starting with its unblocked track, such as `#736` C++ test/console retirement in phase 6, if a user ADR decision is still pending) so it is ready before the ready queue runs dry without planning prematurely at the phase's start.
- A phase exits when its ownership is complete and every remaining body, shell, facade and generated declaration has a named later phase that removes it; an estimate or a forwarding facade is not completed ownership. Recount and [place](#issue-placement-and-deferral) the remainder at each phase exit, each owner in an issue of its own, and plan the newly adjacent phase before the ready queue runs dry.
- The final exit retires all remaining fork C++, generated declarations and native glue, and removes C++ compilation and link targets from the candidate game, tools and tests, with needed evidence ported to Rust or the harness.
- The first issue of each of phases 3 to 6 names the evidence for what the harness cannot see, such as network packets or script API results.
- Replace each other library in `src/3rdparty` along the way: its last C++ user's owner deletes it, so each phase plan names the libraries its owners free. Use a maintained Rust crate when it reproduces observed behavior; otherwise port it. Build a C++ bridge to free a library sooner only when it deletes more C++ than it adds. Plan no Squirrel port without a user decision ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md); open question [#1726](https://github.com/fetch-laboratories/openttd-rust/issues/1726)).

## Selection

- Fill a free slot with the highest-ranked ready item of the earliest stage in the execution order with ready work.
- Rank by stage, then by what each item removes, protects or saves: fork C++ removed and state still owned by C++, the speed profile's largest net costs, fidelity risk the harness cannot see, recurring costs such as CI time, and integrated design faults. Ease of scoping does not affect rank.
- Tools and CI work is one batch per [stocktake](root-workflow.md#cadences) interval, in one PR, except for a fault that [holds merges or a slot](root-workflow.md#keeping-work-flowing). At the stocktake root picks its items from those with a measured cost in the window just ended, counted in failed runs, agent calls or minutes of waiting, and opens the batch's issue. The batch also retires the merged [cleanup records](rust-migration.md#cleanup-records) files with `python3 tools/lint-policy.py --retire-records`, so no port PR carries their deletion. Root dispatches the batch within its interval and ranks it against ports by its items' measured cost, as any other item. A second tools PR in the interval needs a defect that fails other PRs' runs or pushes; while the batch is undispatched, root adds such a defect to it, with its count, in place of that second PR. A new check or gate names the failures it would have caught in that window. A [fathom](skills/fathom/SKILL.md)'s fix is its own PR outside the batch ([slots](team.md#slots)).
- Measure build-speed items in CPU-seconds, not wall time, which measures the other agents. CPU-seconds rise with load too, so take before and after back to back on one tree at one load. Drop an item that saves under 20% of its step or under 5% of the whole build or preflight.
- Keep one roadmap work order for ports, maintenance, testing and housekeeping. Upstream unit-test coverage alone does not select a component; do not fall back to utility kernels or `deferred-improvement` issues.
- Select concurrent owners with disjoint state changes. A genuine data or lifetime dependency waits for its owning port.

## Sizing

- Size work in counts, such as lines, files or functions, not durations.
- Size each owner to repay its fixed issue, review and Full cost: fold an item too small for that, and any batch item under about 150 counted C++ lines, into an item of the same phase that shares its files or data. When several small independent leaf items or cleanup sweeps finish in parallel, root may combine their reviewed branches into one [batch PR](root-workflow.md#integration) rather than paying separate Full runs.
- Count a diff as the PR will: both sides of each rewritten body, the new tests and probes, the cleanup records and the callers in other files.
- Split an owner across PRs when planning, only at a clean boundary, and only when one PR's diff would exceed about 5,000 changed lines or wait on a real state dependency. An implementer that passes the estimate records the size and carries on. Keep concurrent owners on disjoint state and files so they do not trigger reviewed base-update conflicts.

## Issue placement and deferral

- Place every open issue in the roadmap: in the work order, selected or queued behind the recorded condition that brings it up for selection; on a tracker's checklist; or excluded with what brings it back, such as an owned issue's result or the `deferred-improvement` policy.
- Create an issue before leaving a component out of the work order. Root places every unplaced issue, the user's included, at startup and each time it plans, and re-checks every exclusion condition; `python3 docs/skills/steer/issues.py` lists them. Return an excluded or paused item when its condition is met.
- Work left for later is held only where its owner's planner reads: the body of, or a comment on, the open issue that will do it. Whoever leaves the work (a plan's decision on what stays, a PR's residue, a ruling) writes that comment, naming the items and their files, or opens the issue when none fits. A line on the giver's side (a PR's Stays in C++ included), a historical mention, a tracker box or comment (but a later phase's issue), a phase name, an owner with no issue number or a cleanup record holds nothing. Close an issue when its remaining scope finishes. Its closer reads only its own comments, so first run `python3 tools/residue_holders.py owed N`, which lists the PR items, open issues' lines and tree lines that still name it; place each item it leaves undone as above (or fix the record, row or table), and say where in the closing comment's `Owed:` line. The Bash hook refuses `gh issue close` without that line, and `ci.py enqueue` prints the list for a PR that closes the issue.
- A deferral names an owned issue whose result can lift it; waiting on another deferred or unscheduled item is circular.

## Cost decisions

- Estimate and decide every owner's cost by net fork C++ removed, counting C++ under `tools/` and `src/tests`, not original lines retired.
- Decide an ownership port's cost at its first concrete boundary or evidence checkpoint from its fork-C++ change and tooling: make a bounded repair or explain the necessary cost specifically. Run the whole-fork metric there and at the integrating head only. Do not add separate approval gates or replan solely to force a line ratio; fix source and boundary defects.
- Infrastructure (CI, caches and evidence plumbing) states its expected tooling size in its issue and prefers platform defaults such as LRU eviction and concurrency groups to custom controllers.
- Root decides infrastructure cost at the first draft as for an ownership port; a change that raises paid CI cost needs the user's approval ([ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)). An overrun alone parks nothing. Infrastructure review fixes only defects that can change a game comparison or speed decision; hypothetical defects go in PR limits.
