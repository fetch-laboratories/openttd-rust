# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The tip and the counts are merge 345 (`0ba0b30ad0`). Phase 2 is current; phases 1 and 3 have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 345 |
| --- | ---: |
| Original C++ remaining / retired | 191,149 / 93,206 (32.78%) |
| Fork source glue (incl. generated records) | 21,196 |
| Tracked `tools/` C++ / ABI non-record C++ | 9,900 / 2,160 |
| Measured fork C++ series | 224,405 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 225,125 |
| Rust `.rs` code / oracle text | 305,696 / 27,255 |
| Tooling code lines | 111,173 |
| Exports / callback slots | 1,922 / 876 |

- **Baselines (m345):** 3 shared-accessor hits, 4 rebound-callee, 14 uncalled-member-export, 0 uncalled-function and 1 uncalled-free-function (`AB()`, #1449).
- **Closed cleanup inventories (m345):** 109 missing comment lines, 58 bare-integer sites outside export shims and 413 in them, 39 export-only >7-param functions (`migration/clippy-debt.json`: 1,410 rows / 3,759 diagnostics). The missing comment lines rose from 61 at merge 323.
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 326, six of six scenarios equal. Nothing is near its band and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 326 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,571,370,629 | −2.47% | 1.135 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 23,206,347,630 | −5.65% | 1.066 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 22,288,783,930 | −5.41% | 1.063 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,015,557,465 | −4.93% | 1.112 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,641,616,469 | −4.62% | 1.093 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,256,348,379 | −5.06% | 1.081 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. #1388 did not lower the play counts: the map view that `get_slope_pixel_z` (`movement.rs`) builds on every call, 2.9% of Opus and Grok at merge 277, is still there (#275).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 345) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 7,504 | 2,358 | Phase 2 (#716) for the type tables, airports and the last of `AfterLoadGame`; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 6,445 | 933 | Nearly all headers, which go with their last C++ reader (phase 5) |
| Save/load | 13,388 | 2,044 | 360 | Phase 2 for the last of afterload (#1351); the gamelog, settings and game-script text chunks (`GLOG`, `OPTS`, `PATS`, `GSTR`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 7,323 | 1,512 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 9,349 | 1,010 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,603 | 363 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 17,757 | 1,022 | Phase 4 |
| Graphics and viewport | 10,985 | 10,281 | 118 | Phase 4 |
| Data tables | 17,295 | 11,490 | 74 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,169 | 968 | Phase 5 |
| Platform | 11,941 | 11,829 | 84 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | `nlohmann` (14,452) from phase 4 (#1347); `fmt`, `opengl`, `catch2` and three small ones (29,605) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,524 | 1,853 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,541 | Each side's owner; final exit |
| **Source total** | **284,355** | **191,149** | **21,196** | **212,345 compiled (+12,060 tools/ABI + 720 `COMMAND_SOURCE` = 225,125)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 2: storage (#716) | Rust owns every simulation pool and the map. Left: the rail and road type tables (#1436), the airport state machines and last pool services (#1437), the old loader (#1351), and the fixtures of #736 (`COMMAND_SOURCE` stays in `stations.py` until phase 5) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no field of a pool or the map that Rust uses is behind a native service. State with a phase 4 owner (settings, `_random`, timers, signs) does not count | **Current** |
| 2 | Phase 4: support | ~31,900 lines (support, graphics/viewport, the gamelog and `GSTR` chunks with the save codec's last C++, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Begun beside phase 2; plan: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2 |
| 3 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Carry the ports of the [resume checkpoint](#resume-checkpoint) to their merges, and dispatch the [ready queue](#ready-queue) into the slots they free.
2. Finish phase 2: #1351 PR 2, #1436 and #1437. For the exit, recount, give the simulation lines and tables that pass to phase 5 (about 13,500 and 11,100) named owners, and only then run the all-member deep check ([deep checks](deep-checks.md#policy)). First run `simulate --sanitize` on the 17 scenarios added since merge 210: they have never run sanitized, and `crash-log-survey` aborts its games on purpose.
3. Dispatch phase 4's owners in the order of [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) into the slots phase 2 leaves free.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

Planned and reviewed, waiting on nothing but a slot, in this order. No reviewer has read their last corrections: name them to the PR's behaviour reviewer.
1. **#1399 PR 1** (console, debug output, NewGRF profiler; about 4,550).

Planned and reviewed, waiting on a port that is open:
1. **#1437 PR 2** (the last pool services and `_current_company`; about 4,200 lines over 115 Rust files), once PR 1 and #1400's random streams have merged, in a gap between simulation ports. Phase 2 cannot exit without it. No reviewer has read its last corrections.
2. **#1395 PR 3** (the other blitters; 5,000 to 5,800), behind PR 2.
3. **#1394 PR 2** (base media, music, the rest of the NewGRF scan; about 5,200, with room for one partner), once #1347 PR 2 has merged. It frees #1320. No reviewer has read its last corrections.
4. **#1321 PR 1a** (game settings; about 4,400), in a gap between ports, since it overlaps most of them. It heads the settings chain (#1321, #1406, #1400 PR 2). No reviewer has read its last corrections: name them to the PR's behaviour reviewer.
5. **#1400 PR 1** (timers, cache check, high scores, CPU test; about 3,300; two implementers can write it), once #1351 PR 2 and #1437 PR 2 have merged. No reviewer has read its last corrections.
6. **#1396 PR 1** (string formatting; 3,400 to 4,100), once #1397 PR 1 has merged. It changes two workflow files, so root reviews and requests its [bootstrap Full](root-workflow.md#ci-administration) before it queues. It leads to #1402. No reviewer has read its last corrections.

To plan next: **#1394 PR 3** (file lists, script checksum, `3rdparty/md5`; about 3,300) once PR 2 is in review, and **#1321 PR 1b** (client settings, about 2,000) behind PR 1a.

Behind them, as [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)'s table says: #1401 (sprites), #1402 (fonts), #1403 (drawing primitives), #1404 (viewport), #1405 (screenshots), #1406 (save codec), #1320 and #1321.

Phase plans & standing maintenance:
- Full phase plans: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). #1447 holds the simulation drawing that phase 2 leaves for phase 5, and #1448 what only C++ windows still need.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 47 (after merge 326); findings and figures are in the [steering log](history/steering.md).
- **Phase 2 is not finished** when #1351 PR 2 merges: #1436 and #1437 hold what no issue held.

For the next steering to judge:
- **Fathom cases:** #1438, #1440, #1441 and #1442 have landed, each judged by its own number.
- **Partners:** seven PRs could not decide whether they help; compare again by size.
- **Ownership gaps:** when #1436 and #1437 close, no Rust-read simulation field is behind a service.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #710 and #724 (host reliability).
- **Process & maintenance:** #1449 (tools batch, dispatched), #1067 (fathom tracker; open: #1438, #1440, #1441, #1442), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

### Open ports

An agent holds each; the PR's status comment has its state. They fill the seven [slots](team.md#slots).

| Port | Waits on |
| --- | --- |
| #1437 PR 1 (airport state machines) | Nothing; shares `newgrf_airport.rs` with #1351 PR 2 |
| #1436 (rail and road type tables) | Nothing |
| #1351 PR 2 (old loader, `PersistentStorage`, with #1473) | Nothing |
| #1397 PR 1 (language compiler) | Nothing |
| #1395 PR 2 (blitters) | Nothing |
| #1347 PR 2 (signatures, plugins, town data) | Nothing |
| #1400's random streams | Nothing; before #1437 PR 2 |

| Work | State | Next action |
| --- | --- | --- |
| Platform cadence | Passed at merge 337 (run 51717546438) | Running at merge 345; next at merge 355 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts at merge 345; its profile was stopped at one of six scenarios, starved by the ports' builds | Profile in halves from `.local/worktrees/root-stocktake-345` when the build slots are quiet; the reference counts need two new runs. Next stocktake after merge 357 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/steering-47/`, `.local/retained-network-693`.
