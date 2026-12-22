# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot and counts at merge 277 (`860be5a5cd`, 2026-12-22). Zero rollbacks since merge 32. Phases 1 and 3 and the cleanup stage have exited; phase 2 is current. The last stocktake was at merge 275; its baselines and inventories are below the table.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 277 |
| --- | ---: |
| Original C++ remaining / retired | 207,585 / 76,770 (27.00%) |
| Fork source glue (incl. generated records) | 25,442 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,778 / 2,928 |
| Measured fork C++ series | 251,733 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 859 |
| Candidate C++ upper bound | 252,592 |
| Rust `.rs` code / oracle text | 262,891 / 26,052 |
| Tooling code lines | 110,717 |
| Exports / callback slots | 1,747 / 1,425 |

- **Baselines (m275):** 14 shared-accessor hits, 40 rebound-callee, 0 orphan-export (baseline retired by #1297), 19 uncalled-member-export, 0 uncalled-free-function.
- **Closed cleanup inventories (m275):** 94 missing comment lines (78 at m263; the 16 new are a counting error but for one lost comment, both on #1340), 409 bare-integer sites, 46 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,896 rows / 5,240 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274). The merge-275 tip profile counts no gameplay scenario above its anchor: Opus −2.35%, Grok −2.20%, P2016 −1.68%, P1996 −1.31%, P2000 −1.21%, TGP −0.21%, drawing level. So no projection rose and none is in its band ([speed](speed.md)). The anchors' identity is stale after host library updates (`libcurl` at merge 255; the merge-275 report also lists the `libkrb5` libraries), so a profile needs `--stale-anchor` and gives counts without projections until a quiet speed pass re-anchors. That pass is still owed: the user declined it at the 2026-12-22 wind-down, so run it in a window with no implementer building; base/head `--pass-count` comparisons need no anchor and go on.

| Scenario | Anchor Ir (m235) | Wall ratio | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 1.1335x | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 1.2034x | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 1.2091x | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 1.2585x | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 1.3022x | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 1.2534x | 1.2562x | 1.52x |
| Drawing (diagnostic) | 2,153,468,583 | 1.0058x | 1.0052x | |

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 277) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,564 | 3,273 | Phase 2 (#716) for pool and map bodies; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 8,656 | 1,370 | Nearly all headers: phase 2 retires about a fifth, the rest goes with its last C++ reader (phase 5) |
| Save/load | 13,388 | 7,516 | 1,266 | Phase 2 for pool and map chunks and afterload; `gamelog_sl` and settings in phase 4; the codec's C++ with its last C++ chunk |
| Script API | 14,908 | 10,445 | 1,339 | Phase 2 for pool APIs (#1345, #635); GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 9,416 | 1,015 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,691 | 350 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 19,775 | 619 | Phase 4 |
| Graphics and viewport | 10,985 | 10,940 | 31 | Phase 4 |
| Data tables | 17,295 | 12,263 | 56 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,416 | 816 | Phase 5 |
| Platform | 11,941 | 11,933 | 2 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | `nlohmann` (14,452) from phase 4 (#1347); `fmt`, `opengl`, `catch2` and three small ones (29,605) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,139 | 3,540 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 11,765 | Each side's owner; final exit |
| **Source total** | **284,355** | **207,585** | **25,442** | **233,027 compiled (+18,706 tools/ABI + 859 `COMMAND_SOURCE` = 252,592)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 3: readers (#669) | First wave merged (#1227 closed at merge 267); pool-waiting owners [named on #716](https://github.com/fetch-laboratories/openttd-rust/issues/716) | Met; the user moved the deep check to phase 2's exit | **Exited at merge 267** |
| 2 | Phase 2: storage (#716) | All pools with their save/load and afterload parts, the script APIs that waited on them (#1345), #736 pool fixtures, `COMMAND_SOURCE` (#634), and the map (#565), which waits on no pool. About 8,000 to 10,000 original lines ([basis](history/navigation.md)) | Rust owns every pool and map; no Rust-used field behind a native service | **Current** |
| 3 | Phase 4: support | ~31,900 lines (support, graphics/viewport, `gamelog_sl`, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next. Planned when fewer than three ready owners remain ([trigger](planning.md#goal-and-phases)), without the browser build ([ADR 0044](adr/0044-supported-targets-no-releases.md)). Holds #1320, #1321 and #1347 |
| 4 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 5 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) under the implementer limit the user gives the new session: #1337 and **#1350** (build speed) take the first two slots, then the other three drafts, then the ready queue. Start planners for the ready-to-plan entries as agent slots free ([slots](team.md#slots)).
2. Finish phase 2's pools and map; its exit runs the all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every Phase-2 pool brief (#638, #906, #637/#497, #717, #656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and Phase-3 `*-fixture.hpp` headers inside the pool port.
4. Plan phase 4 when its [trigger](planning.md#goal-and-phases) fires, which the next dispatch from the three ready entries does.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 2 fills the slots ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Planned and reviewed:
1. **#1350** (build speed: cache preflight's probe compiles, unit tests without LTO, CPU-seconds in the run log), at once, beside anything ([rule](planning.md#selection)).
2. The tools batch **#1340**, next free slot after the drafts (`content-protocol` misses on the free runners, what a base review covers; [answers](https://github.com/fetch-laboratories/openttd-rust/issues/1340#issuecomment-7957559446)).

Ready to plan at once, for build speed: **#1349** (fewer C++ rebuilds from shared headers, the largest cost in local builds; dispatch waits for #1342, which edits two of the headers) and **#1348** (one Rust archive instead of two, incremental builds; small, after #1350).

Ready to plan once #1340 is dispatched: **#1346** (remove the browser build, with the held Linux half of #1333), before phase 4's first port.

Ready to plan, waiting on nothing (in order):
1. **#907 PR 3** (`PLYR` and the manager face): #907 PR 1 and #906 PR 1 are merged.
2. **#565 PR 1** (the map's storage and chunks; [split](https://github.com/fetch-laboratories/openttd-rust/issues/565#issuecomment-7962321414)).
3. **#1345 part 1** (the engine script API): #637 is closed.

Ready to plan once an open draft moves:
- **#656 PR 2b** and **#634 PR 2b**, each once its 2a is in review; **#635 PRs 2 and 3** (subsidies with the industry builder; towns) once #1337 merges.

Queued behind other work (plan when the predecessor is in review):
- **#656 PRs 3–5**, **#634 PRs 3–5**, **#635 PR 4**, **#907 PR 4** and **#1345 parts 2–5**, each on the predecessor its issue's table names.
- **#1320** (the NewGRF sound bodies #1227 leaves in C++) and **#1321** (settings descriptors and tables, with the settings leaves pool ports leave) and **#1347** (the bundled JSON library, 14,452 lines), with phase 4's owners when phase 4 is planned.

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **Tools batch:** **#1340**, opened at the merge-275 stocktake, planned; its probe-compile item moved to #1350. The Linux half of #1333 goes with #1346.
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Steering 45 (2026-12-22, after merge 277); findings and figures are in the [steering log](history/steering.md). Active actions for root on resume:

1. **Build speed goes first and is no longer held to one tools PR at a time** ([rule](planning.md#selection)). Dispatch #1350 beside #1337, plan #1349 at once, and give each its own PR.
2. Once #1350 merges, have each open draft take the base before its next preflight, so that it uses the cache.
3. Fill slots under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md): two implementers unless the user lifts the limit for the session. Build-speed PRs count against it.
4. Take the quiet speed pass the anchors need in a window with no implementer building.

Provisional for Steering 46 to judge:
- **#1350:** the probe step's median CPU-seconds is under 515 (half of 1,030) over the first 20 full runs that reach it ([#1170](https://github.com/fetch-laboratories/openttd-rust/issues/1170#issuecomment-7965565226)).
- **The build-speed exception:** what its PRs saved in CPU-seconds against the tooling lines and slot time they took. End it if they did not repay that.
- **#1277:** close it if none of the ten ports after #1340 merges takes a third records review.
- **#736:** tracked `tools/` C++ (15,778) is below 15,432 once #634 PR 5, #635 PR 4 and #656 PR 5 merge.
- **Fidelity:** no further audit is due until an area's first ports merge, the review rules or model change, or a divergence reaches `rust-migration`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1350, #1349 and #1348 (build speed), #1340 (tools batch for merges 276 to 287), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #860 (process record), #1058 (`CargoSpec::array`, planned as #638 PR 5).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request.

The session ran from 06:00Z to 17:30Z on 2026-12-22 and stopped at merge 277. The merge queue is empty and no reviewer or planner is running. The limit of four implementers was for that session: a new one dispatches under the limit the user gives it. Live state is root's [status comment on #3](https://github.com/fetch-laboratories/openttd-rust/issues/3#issuecomment-6841013328); a new root resumes from `gh pr list` and each PR's status comment.

| Work | State | Next action |
| --- | --- | --- |
| **#1337** (#635 PR 1, industries; draft, head `65eefa0cc7`, worktree `t3-3a341584-11da0952c3019576`; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/635#issuecomment-7951592522)) | 9,369 changed lines, about 600 net fork C++ removed. Reviews answered, the last findings by comments alone. Build, CTest 194 of 194 and preflight 61 of 61 passed at head. `native` failed at `fafa5fc145` on four `stations-commands` scenarios, a fixture fault fixed in `358917fee9` | First to resume, since #1343 waits on it: the four steps in [root's note](https://github.com/fetch-laboratories/openttd-rust/pull/1337) at the end of the PR (check the last base merge, PR body, ready and `native`, queue) |
| **#1341** (#1058, `CargoSpec`; draft, head `b31e7c0bbc`, worktree `t3-ed827834-aafbfac5bef88450`) | Rust checks and the lint debt ratchet pass at head; the last full preflight, before the final edit, passed 60 of 61. No conflict | Preflight, ready, `native`, both reviews |
| **#1342** (#656 PR 2a, vehicle records; draft, head `0485551ffe`, worktree `t3-4baff89b-a73a22b049c21d68`; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/656#issuecomment-7956823469)) | All 10 planned scenarios equal; ABI probe, 317 CTest cases, Rust tests and the compile check pass | Preflight, ready with the speed check, `native`, both reviews |
| **#1343** (#634 PR 2a, shared station record; draft, head `db2d858ec7`, worktree `t3-9bca52d7-57fcf107d2823332`; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-7952494199)) | Built on #1337's branch at `9a9ea7df5b`. 6,968 changed lines, past the ruling's 6,000 with `rect` and `delete_ctr` still in it. The head's C++ has never been fully compiled and the scenarios have not run; its [status comment](https://github.com/fetch-laboratories/openttd-rust/pull/1343#issuecomment-7960884346) lists the open checks | Root first decides, from the lines it would save, whether `rect` and `delete_ctr` move to PR 2b; then check fixes and the native build; no review or `native` before #1337 merges. Shares two loading bodies in `station_service.rs` with #1342 |
| Planned, not started | #1350 (build speed) and the tools batch #1340 | #1350 at once; #1340 in the next free slot after the drafts, ahead of new ports ([ready queue](#ready-queue)) |
| Waiting on the user | Nothing | The user dropped the browser build and approved [housekeeping](root-workflow.md#housekeeping) for every session on 2026-12-22 |
| Platform cadence | Passed at merge 275 (run 51080623223) | Next at merge 285 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts and tip profile taken at merge 275; anchors at m235 (`674fbd1dbc`) stale by a host library update | Quiet speed pass to re-anchor, in a window with no implementer building; next stocktake after merge 287 |
| Phase-3 exit | Done at merge 267; owners named on #716 | None; the all-member deep check is at phase 2's exit |
| Running jobs and CI | None. Quick passed at the last docs push | Read each PR's status comment |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/retained-network-693`.
- Preserved worktrees/branches: `t3-f6bd08df`, `t3-f4cf7a0b`, `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, `t3-431c84b4`, `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`.
