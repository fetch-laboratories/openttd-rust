# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot and counts at merge 299 (`498a1a2f95`, 2026-12-24). Zero rollbacks since merge 32. Phases 1 and 3 and the cleanup stage have exited; phase 2 is current. The last stocktake was at merge 299; its baselines and inventories are below the table.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 299 |
| --- | ---: |
| Original C++ remaining / retired | 203,837 / 80,518 (28.32%) |
| Fork source glue (incl. generated records) | 24,199 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,895 / 2,534 |
| Measured fork C++ series | 246,465 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 857 |
| Candidate C++ upper bound | 247,322 |
| Rust `.rs` code / oracle text | 268,022 / 26,142 |
| Tooling code lines | 114,307 |
| Exports / callback slots | 1,724 / 1,099 |

- **Baselines (m288):** 4 shared-accessor hits, 19 rebound-callee, 17 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m299):** 53 missing comment lines (since #1356, which counts a comment that moved to another Rust file), 442 bare-integer sites, 43 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,632 rows / 4,382 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274), counted again at merge 299. TGP is 3.80% below its anchor and every play save 4.9% to 5.7% below; all six fell since merge 287, by 1.86% to 2.70%. Nothing is near its band. **No speed pass is owed:** the libraries that make the anchors stale (`libcurl` and four Kerberos ones) run no instruction in any counted loop, so they block only the printed projection. Profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 299 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,536,345,094 | −3.80% | 1.120 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 23,208,876,856 | −5.64% | 1.066 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 22,297,300,769 | −5.37% | 1.063 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,013,899,275 | −4.97% | 1.114 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,618,983,680 | −4.94% | 1.091 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,221,944,346 | −5.32% | 1.077 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The largest cost nothing owned, a map descriptor rebuilt on every slope and tile query (2.9% of Opus and Grok), goes with #565 ([sites](https://github.com/fetch-laboratories/openttd-rust/issues/275)).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 299) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,302 | 2,987 | Phase 2 (#716) for pool and map bodies; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 7,998 | 1,053 | Nearly all headers: phase 2 retires about a fifth, the rest goes with its last C++ reader (phase 5) |
| Save/load | 13,388 | 5,670 | 1,287 | Phase 2 for pool and map chunks and afterload; the gamelog, settings and game-script text chunks (`GLOG`, `OPTS`, `PATS`, `GSTR`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 10,003 | 1,519 | Phase 2 for pool APIs (#1345, #635); GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 9,387 | 1,016 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,691 | 350 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 19,716 | 653 | Phase 4 |
| Graphics and viewport | 10,985 | 10,908 | 53 | Phase 4 |
| Data tables | 17,295 | 12,150 | 74 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,138 | 1,047 | Phase 5 |
| Platform | 11,941 | 11,904 | 2 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | `nlohmann` (14,452) from phase 4 (#1347); `fmt`, `opengl`, `catch2` and three small ones (29,605) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,139 | 3,190 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,968 | Each side's owner; final exit |
| **Source total** | **284,355** | **203,837** | **24,199** | **228,036 compiled (+18,429 tools/ABI + 857 `COMMAND_SOURCE` = 247,322)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 2: storage (#716) | All pools with their save/load and afterload parts, the script APIs that waited on them (#1345), #736 pool fixtures, `COMMAND_SOURCE` (#634), and the map (#565), which waits on no pool. About 8,000 to 10,000 original lines ([basis](history/navigation.md)) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no Rust-used field behind a native service | **Current** |
| 2 | Phase 4: support | ~31,900 lines (support, graphics/viewport, the gamelog and `GSTR` chunks with the save codec's last C++, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next. Planned in full on 2026-12-24: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2, without the browser build ([ADR 0044](adr/0044-supported-targets-no-releases.md)) |
| 3 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) under the implementer limit the user gives the session: build speed (#1350) has merged. Start planners for the ready-to-plan entries at once; they hold no implementer slot ([slots](team.md#slots)).
2. Finish phase 2's pools and map; its exit runs the all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every phase-2 pool brief (#656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and phase-3 `*-fixture.hpp` headers inside the pool port. Add no fixture header for a moved record; extend an existing one.
4. Plan phase 4 when its [trigger](planning.md#goal-and-phases) fires. It has not: six unstarted items of phases 2 and 4 wait on no open PR.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 2 fills the slots ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Planned and reviewed, in dispatch order:
1. **#635 PR 4** (`CITY`, the old loader's towns, the town conversions), dispatched 2026-12-24 on #1379's head; it merges after #1379.
2. **#907 PR 4** (the old loader's companies, the company loops, `SLV_87`; 1,300 to 1,800 changed lines; closes #907), dispatched 2026-12-24 on #1389's head; it merges after #1389 and before #1351.
3. **#565 PR 2** (127 tile and map services; about 4,800 changed lines, a lead and one partner), dispatched 2026-12-24 on #1375's head. After it the map meets phase 2's exit criterion.
4. **#1345 part 5** (stations, airports, the station, waypoint, depot and tile lists; 4,200 to 5,000 changed lines), dispatched 2026-12-24.
5. **#1345 part 3** (orders, dates, base, NewGRF; 2,900 to 3,500) and **#1345 part 4** (groups, cargo, company, object type; 3,000 to 3,700), dispatched 2026-12-24; the three parts run beside each other.
6. **#656 PR 5c** (the last vehicle consoles; 4,200 to 5,000 changed lines, 1,440 fewer in `tools/`), dispatched 2026-12-24 on #1387's queued head, and **#565 PR 3** (the last map fixtures; 4,300 to 5,000, 1,250 fewer), once #1388 has; beside each other and the next two.
7. **#634 PR 5** (the station fixtures; 3,900 to 4,600 changed lines, 825 fewer in `tools/`), once #1387 and #1388 have merged, and **#635 PR 6** (the town, industry and subsidy fixtures; 3,200 to 4,000, 605 fewer), once #1388 and #1389 have; beside each other and #656 PR 5c. With 5c they bring `tools/` C++ to about 11,700, below #736's 12,000.
8. **#1351 PR 1** (the `AfterLoadGame` sequence; about 5,400 changed lines, 1,180 fewer in C++), once #1387, #1388, #1389 and #1390 have merged; it overlaps #1391 in `station.rs` and `station.cpp`.
9. **#1394 PRs 1a and 1b** (phase 4: files, tars and scans, 4,400 to 5,100 changed lines; INI files, 1,600 to 2,000), waiting on nothing, beside each other; they free #1321, #1401 and #1405. PRs 2 and 3 get a plan once 1a is in review.
10. **#1347 PR 1** (phase 4: the JSON module, survey, crash log and admin conversion; 2,900 to 3,600 changed lines), waiting on nothing. PR 2 deletes the bundled library (14,478 lines) and gets a plan once PR 1 is in review.

Ready to plan now: phase 4's **#1395**, **#1398**, **#1397** with **#1396**, and **#1399 PR 1**, when the entries above run low. Refill from the list below as predecessors reach review ([rule](team.md#ready-queue-and-pipelining)).

Queued behind other work (plan when the predecessor is in review):
- **#1351 PR 2** (the old loader's tables with no pool, and `PersistentStorage`; about 2,100 changed lines, 1,000 fewer in C++), after #635 PR 6; it needs a plan of its own.
- **Phase 4** ([#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 16 owners, 28 PRs), behind phase 2's owners. Waiting on nothing, in the order of planning: **#1347** (JSON), **#1394** (files, INI, base media), **#1395** (blitters), **#1398** (gamelog), **#1397** (language compiler, `GSTR`) with **#1396** (strings), **#1399 PR 1** (console, debug). The tracker's table has the rest.

Phase plans & standing maintenance:
- Full phase plans live on [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4), [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Steering 46 (2026-12-22, after merge 277), the full review that Steering 45 was not; findings and figures are in the [steering log](history/steering.md). Active actions for root on resume:

1. **#1337 is merged** (merge 279).
2. **The four drafts have merged** (#1337, #1341, #1342, #1343). A draft stacks on the one before it instead of waiting for the merge: #1342 took its base update and re-check on #1341's branch while #1341 was in review, #1343 did the same on #1342's, and #635 PR 3 started from #1343's queued head.
3. **Local compute is the largest cost:** 68% and 58% of slot time in the two port sessions. #1350 has merged: a warm full preflight took 139 s and 558 CPU-seconds, against a median of 485 s before. Each open draft takes the base before its next preflight. #1348 has merged: one Rust edit costs 145 CPU-seconds to rebuild, not 260. #1349 has merged; the three build-speed issues are closed.
4. **Two review rounds, three at most** ([ADR 0059](adr/0059-at-most-three-review-rounds.md), [rule](workflow.md#review)). Enforced by `ci.py reviewer` and `ci.py enqueue` (#1353).
5. Fill slots under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md): two implementers unless the user lifts the limit for the session. Build-speed PRs count against it.
6. Ask the user only what [who decides](../AGENTS.md#who-decides) names.

Provisional for Steering 47 to judge:
- **Review before the full checks** ([rule](implementer-brief.md#starting-reviewers), 2026-12-23): keep it if ports under it take one full preflight and one round of native builds after the first review, with no more review rounds than before. #1355 took 105 of its 172 minutes in two such rounds.
- **#1350:** on its own tree at one load, an unchanged repeat of the probe step costs under half the CPU-seconds of an empty cache; over the first 20 full runs that reach the step at least 70% of its compiles are hits; and the first `evidence-rust` test in the Linux queue jobs (46 to 74 s now, limit 120 s) has a median under 45 s over five runs.
- **#1170:** the passing preflight median is under 380 s over 30 runs (485 s before #1352; 282 s over the first 15 runs of the session of 2026-12-23).
- **#1277:** close it if none of the ten ports after #1340 merges takes a third records review, and no PR passes three rounds (8 of the last 20 ports did).
- **Base-update reviews:** 0 of 10 found a Major. If the next 10 find none, narrow what triggers one.
- **The build-speed exception:** what its PRs saved in CPU-seconds against the tooling lines and slot time they took.
- **#736:** tracked `tools/` C++ (15,778) is below 12,000 once #634 PR 5, #635 PR 6 and #656 PR 5c merge. Those owners hold about 5,975 of its lines, so the earlier line of 15,432 would have passed with most of them kept.
- **The 8,000-line question** is steering's own figure; correct it if it bites wrongly.
- **Fidelity:** all 20 ports of merges 256 to 277 have been read. No further audit is due until an area's first ports merge, the review rules or model change, or a divergence reaches `rust-migration`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1408 (choose a build's jobs when it gets its slot; dispatched 2026-12-24, agents pass `--jobs 4` until then), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates). For the next tools batch, no issue yet: `ci.py queue-wait` and the other waits retry a dropped connection (one timeout ended the wait for #1385 while it was still queued); why bare-integer sites (405 to 442) and missing comment lines (41 to 53) rose from merge 287 to 299; the scratch-pool gate of `code-standards-inventory.py` accepts a static that the original has too, by name, so that `OldOrderPool` (`order_sl.rs`) and `OldWaypoints` (`waypoint_sl.rs`) need no type alias to pass it; a preflight's parallel steps share one Cargo folder, and #1372's first run failed on a library that was gone from it.

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Running since 2026-12-23. The user set no agent limit for this session beyond what the host carries, usually four building agents, and asked for several implementers on the larger work orders.

The tip is merge 309 (`2e10dd1f0d`, #1387: the fixtures that drove only the Rust vehicles, #656 PR 5b). Merges 299 to 308: #1379 (the vehicles of old savegames, #656 PR 4), #1386 (the vehicle script API and its lists, #1345 part 2), #1375 (the station chunks, conversions and old loader, #634 PR 4), #1366 (vehicles are created, crashed, routed and deleted in Rust, #656 PR 5a), #1384 (the whole-tree gates parse a commit once, #1371), #1372 (the script API for towns, industries and subsidies, #635 PR 5), #1374 (the company chunk, the manager face and the allow list, #907 PR 3), #1381 (`enqueue` refuses a PR that conflicts with a queued one; the flaky pool test), #1373 (station names, spec lists and goods data, #634 PR 3) and #1385 (a rerun of the failed preflight steps completes the stamp). Merges 294 to 297: #1377 (a stacked PR may queue behind the one it stacks on), #1369 (bridge specifications), #1370 (tools batch) and #1368 (the engine script API). Merge order of the open ports: #1389 (#635 PR 4), then #1390 (#907 PR 4) and #1388 (#565 PR 2), both stacked on it. Beside them on the tip: #1391, #1392 and #1407 (#1345 parts 5, 3 and 4) and #656 PR 5c. Read each PR's status comment and head first (GitHub wins). Live state is also in root's [status comment on #3](https://github.com/fetch-laboratories/openttd-rust/issues/3#issuecomment-6841013328).

| Work | State | Next action |
| --- | --- | --- |
| Waiting on the user | Nothing | The user dropped the browser build and approved [housekeeping](root-workflow.md#housekeeping) for every session on 2026-12-22 |
| Platform cadence | Passed at merge 305 (run 51572491732) | Next at merge 315 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake and tip profile at merge 299 (`.local/stocktake-299/`); anchors at m235 (`674fbd1dbc`) | Next stocktake after merge 311; no speed pass is owed |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/retained-network-693`.
