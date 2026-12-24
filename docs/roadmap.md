# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The tip is merge 325 (`b73a8000f9`); the counts are of the stocktake at merge 323 (`e360230aba`). Phase 2 is current; phases 1 and 3 have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 323 |
| --- | ---: |
| Original C++ remaining / retired | 196,583 / 87,772 (30.87%) |
| Fork source glue (incl. generated records) | 22,333 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,929 / 2,176 |
| Measured fork C++ series | 234,021 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 856 |
| Candidate C++ upper bound | 234,877 |
| Rust `.rs` code / oracle text | 296,540 / 26,491 |
| Tooling code lines | 114,519 |
| Exports / callback slots | 2,075 / 901 |

- **Baselines (m288):** 4 shared-accessor hits, 19 rebound-callee, 17 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m323):** 61 missing comment lines, 67 bare-integer sites outside export shims and 506 in them, 42 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,616 rows / 4,334 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274), counted again at merge 311. Nothing is near its band and no speed pass is owed. P2016's ratio is merge 299's: its two reference counts at merge 311 differed by more than a ratio allows. The anchors are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 311 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,547,301,872 | −3.38% | 1.124 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 23,214,616,929 | −5.62% | 1.066 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 22,301,293,992 | −5.35% | 1.064 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,013,711,053 | −4.98% | 1.112 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,611,789,989 | −5.04% | 1.088 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,184,911,010 | −5.61% | 1.077 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The largest cost nothing owned, a map descriptor rebuilt on every slope and tile query (2.9% of Opus and Grok), goes with #565 ([sites](https://github.com/fetch-laboratories/openttd-rust/issues/275)).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 323) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 7,754 | 2,588 | Phase 2 (#716) for pool and map bodies; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 7,336 | 1,031 | Nearly all headers: phase 2 retires about a fifth, the rest goes with its last C++ reader (phase 5) |
| Save/load | 13,388 | 2,902 | 574 | Phase 2 for pool and map chunks and afterload; the gamelog, settings and game-script text chunks (`GLOG`, `OPTS`, `PATS`, `GSTR`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 7,333 | 1,506 | Phase 2 for pool APIs (#1345, #635); GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 9,373 | 1,037 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,687 | 349 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 19,551 | 716 | Phase 4 |
| Graphics and viewport | 10,985 | 10,907 | 55 | Phase 4 |
| Data tables | 17,295 | 11,817 | 74 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,110 | 1,076 | Phase 5 |
| Platform | 11,941 | 11,853 | 56 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | `nlohmann` (14,452) from phase 4 (#1347); `fmt`, `opengl`, `catch2` and three small ones (29,605) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,129 | 2,505 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,766 | Each side's owner; final exit |
| **Source total** | **284,355** | **196,583** | **22,333** | **218,916 compiled (+15,105 tools/ABI + 856 `COMMAND_SOURCE` = 234,877)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 2: storage (#716) | All pools with their save/load and afterload parts, the script APIs that waited on them (#1345), #736 pool fixtures, `COMMAND_SOURCE` (#634), and the map (#565), which waits on no pool. About 8,000 to 10,000 original lines ([basis](history/navigation.md)) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no Rust-used field behind a native service | **Current** |
| 2 | Phase 4: support | ~31,900 lines (support, graphics/viewport, the gamelog and `GSTR` chunks with the save codec's last C++, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Begun beside phase 2; plan: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2 |
| 3 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) and start planners for the ready-to-plan entries.
2. Finish phase 2: the open fixture PRs bring tracked `tools/` C++ below #736's 12,000 lines, and #1351 PR 2 is its last code port. Its exit runs the all-member deep check ([deep checks](deep-checks.md#policy)).
3. Dispatch phase 4's owners in the order of [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) into the slots phase 2 leaves free.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

Planned and reviewed, in dispatch order:
1. **#1347 PR 2** (signatures, social plugins and town data; 3,500 to 4,500 changed lines, deletes 14,478 bundled lines), once #1422 is in review and #1420 has merged.
2. **#1395 PRs 2 and 3** (the other blitters; 4,000 to 4,500 and 5,000 to 5,800), one after the other behind PR 1 (#1431). #1403 waits on PR 3.

Ready to plan now; unreviewed drafts are comments on the issues:
- **#1351 PR 2** (the old loader's tables with no pool, and `PersistentStorage`; about 2,100 changed lines, 1,000 fewer in C++), dispatched after #1416 and #1418.
- **#1396** (strings) with **#1397** (language compiler, `GSTR`), **#1399 PR 1** (console, debug) and **#1400 PR 1** (startup, timers, random streams).
- **#1394 PRs 2 and 3** (base media, file lists), once #1422 is in review.

Behind them, as [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)'s table says: #1401 (sprites), #1402 (fonts), #1403 (drawing primitives), #1404 (viewport), #1405 (screenshots), #1406 (save codec), #1320 and #1321.

Phase plans & standing maintenance:
- Full phase plans live on [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4), [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Steering 46 (after merge 277); findings and figures are in the [steering log](history/steering.md). For the next steering to judge:
- **#1170:** the passing preflight median is under 380 s over 30 runs.
- **#1277:** close it if none of the ten ports after #1340 took a third records review, and no PR passed three rounds.
- **Base-update reviews:** 0 of 10 found a Major. If the next 10 find none, narrow what triggers one.
- **Fidelity:** no further audit is due until an area's first ports merge, the review rules or model change, or a divergence reaches `rust-migration`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1411 (tools batch), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

### Paused at the user's request

The merge queue is empty, every branch below is pushed and no agent or job runs here. GitHub wins where it differs; each PR's status comment has the details.

| PR | State | Next action |
| --- | --- | --- |
| #1430 `cd95dfad77` (race of `crash-log-survey`) | Reviews, preflight and Quick passed; `native` run 51648989265 pending | If green, queue it **first**: until it merges, the race (`"current_company": 18 against 255`) can remove any PR from the queue |
| #1418 `40882b9744` (#1351 PR 1) | Reviews, preflight and Quick passed; `native` passed | Queue it |
| #1428 `36fb366126` (test fix, #1425) | Review, preflight and Quick passed; `native` passed | Queue it |
| #1416 `43a8e21d08` (#635 PR 6) | Build, CTest and 9 of 10 scenarios passed at `c19dd409ad`; two review rounds used | Confirm the town-founding scenarios, last review round, full preflight, `native`, queue |
| #1420 `4a3ab96445` (#565 PR 3) | Re-check accepted, build passed. Scenarios `generate-heightmap-and-cancellation` and `engines-types-definitions` and two preflight steps (Python complexity, new residue) fail in its harness and tests | Fix those four, rerun what failed or did not finish, preflight, `native`, queue. It and #1416 overlap in text |
| #1426 `2e5cba3df8` (#634 PR 5) | Build, CTest and ten scenarios passed; first review's fixes are in | Put the three defects back to prove the new tests, compile the consoles, re-check, preflight, `native`, queue after #1416 and #1420 |
| #1424 `bc71495033` (tools, #1411 items 8 and 9) | Reviews accepted | Full preflight when no port waits for a slot, `native`, queue |
| #1422 `5016afaa11` (#1394 PR 1a) | Build passed; the 17 direct cases match | Console adapters, the scenario in full, first reviews |
| #1431 `7489662f7a` (#1395 PR 1) | Written; pixel tests pass; the candidate has not been built | Native build, candidate scenarios, console adapters, first reviews |
| #1433 `c24726540c` (#1394 PR 1b), on #1422 | Unfinished; its C++ has not been compiled | Merge #1422's head, compile the C++, write the tests and the scenario |
| #1432 `78ccdaf050` (#1398), on #1418 | Unfinished; the Rust side is written and does not compile yet | `cargo check`, then the C++ side, tests and scenarios |

| Work | State | Next action |
| --- | --- | --- |
| Platform cadence | Passed at merge 315 (run 51622179435); merge 325's run 51649119185 is pending | Next at merge 335 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts at merge 323. Last profiled at merge 311 (`.local/stocktake-311/`) | Next stocktake after merge 335 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/retained-network-693`.
