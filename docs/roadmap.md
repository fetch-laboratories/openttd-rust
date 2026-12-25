# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The tip is merge 326 (`cdbdacf95e`); the counts are of the stocktake at merge 323 (`e360230aba`). Phase 2 is current; phases 1 and 3 have exited.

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

- **Baselines (m326):** 3 shared-accessor hits, 4 rebound-callee, 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m323):** 61 missing comment lines, 67 bare-integer sites outside export shims and 506 in them, 42 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,616 rows / 4,334 diagnostics).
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

| Area (merge 323) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 7,754 | 2,588 | Phase 2 (#716) for the type tables, airports and the last of `AfterLoadGame`; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 7,336 | 1,031 | Nearly all headers, which go with their last C++ reader (phase 5) |
| Save/load | 13,388 | 2,902 | 574 | Phase 2 for the last of afterload (#1351); the gamelog, settings and game-script text chunks (`GLOG`, `OPTS`, `PATS`, `GSTR`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 7,333 | 1,506 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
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
| 1 | Phase 2: storage (#716) | Rust owns every simulation pool and the map. Left: the rail and road type tables (#1436), the airport state machines and last pool services (#1437), the old loader (#1351), and the fixtures of #736 with `COMMAND_SOURCE` (#634) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no Rust-used field behind a native service | **Current** |
| 2 | Phase 4: support | ~31,900 lines (support, graphics/viewport, the gamelog and `GSTR` chunks with the save codec's last C++, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Begun beside phase 2; plan: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2 |
| 3 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Carry the open PRs of the [resume checkpoint](#resume-checkpoint) to their merges, #1446 (#1445) first; then, once the hold is lifted, the [ready queue](#ready-queue) in its order.
2. Finish phase 2: #1351 PR 2, #1436 and #1437, and the open fixture PRs. For the exit, recount, give the simulation lines and tables that pass to phase 5 (about 13,500 and 11,100) named owners, and only then run the all-member deep check ([deep checks](deep-checks.md#policy)). First run `simulate --sanitize` on the 17 scenarios added since merge 210: they have never run sanitized, and `crash-log-survey` aborts its games on purpose.
3. Dispatch phase 4's owners in the order of [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) into the slots phase 2 leaves free.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

**Hold, by the user's instruction:** root starts no new port until the user lifts it, so that the open ones clear. The issues' planners named corrections that no reviewer has read: name them to the PR's behaviour reviewer.

Planned and reviewed, waiting on nothing but the hold, in this order:
1. **#1437 PR 1** (airport state machines; about 4,500 changed lines).
2. **#1397 PR 1** (language compiler; 3,500 to 4,200). Its first commits go to #1396 PR 1, which leads to #1402. #1433 makes the same move of `control_codes.rs`; the one that queues second resolves it.

Planned and reviewed, waiting on open PRs:
1. **#1351 PR 2** (the old loader's tables with no pool, and `PersistentStorage`; about 3,900 changed lines), once #1416 has merged. #1432 shares the most files with it and goes first.
2. **#1436** (rail and road type tables; 4,300 to 5,000), once #1416, #1420 and #1426 have merged.
3. **#1321 PR 1a** (game settings; about 4,400), once #1420 and #1432 have merged, in a gap between ports: it overlaps most of them. It heads the settings chain (#1321, #1406, #1400 PR 2).
4. **#1347 PR 2** (signatures, social plugins and town data; 3,500 to 4,500 changed lines, deletes 14,478 bundled lines), once #1422 is in review and #1420 has merged.
5. **#1395 PRs 2 and 3** (the other blitters; 4,000 to 4,500 and 5,000 to 5,800), one after the other behind PR 1 (#1431).

To plan, in this order; unreviewed drafts are comments on the issues:
1. **#1437 PR 2** (the last pool services and `_current_company`), once #1416, #1420 and #1426 have merged: with #1436 and PR 1, phase 2 cannot exit without it.
2. **#1394 PRs 2 and 3** (base media, file lists), once #1422 is in review; then **#1400 PR 1** and **#1399 PR 1**, which nothing early waits on.
3. **#1321 PR 1b** (client settings, about 2,000), behind PR 1a.

Tools: **#1445** (retry pinned downloads, PR #1446) merges before anything else, because the fault removes finished PRs from the queue.

Behind them, as [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)'s table says: #1401 (sprites), #1402 (fonts), #1403 (drawing primitives), #1404 (viewport), #1405 (screenshots), #1406 (save codec), #1320 and #1321.

Phase plans & standing maintenance:
- Full phase plans: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). #1447 holds the simulation drawing that phase 2 leaves for phase 5, and #1448 what only C++ windows still need. Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 47 (after merge 326); findings and figures are in the [steering log](history/steering.md).
- **Phase 2 is not finished** when #1351 PR 2 merges: #1436 and #1437 hold what no issue held.
- **#1420** needs a test of the real house and station animation step before it merges.

For the next steering to judge:
- **Fathom cases:** #1438, #1440, #1441 and #1442 have landed, each judged by its own number.
- **Partners:** seven PRs could not decide whether they help; compare again by size.
- **Ownership gaps:** when #1436 and #1437 close, no Rust-read simulation field is behind a service.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #710 and #724 (host reliability).
- **Process & maintenance:** #1449 (next tools batch; items picked at the stocktake after merge 335), #1067 (fathom tracker; open: #1438, #1440, #1441, #1442), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

### Paused at the user's request

The merge queue is empty, every branch below is pushed and no agent or job runs here. GitHub wins where it differs; each PR's status comment has the details. The rows are in merge order, which needs the fewest conflicting base updates.

| PR | State | Next action |
| --- | --- | --- |
| #1428 (test fix, #1425) | Everything passed; removed twice by a failed download (#1445) | Once #1446 has merged: `enqueue --override` with `--retry` naming both runs, [as the PR says](https://github.com/fetch-laboratories/openttd-rust/pull/1428#issuecomment-8051228380) |
| #1416 (#635 PR 6) | Build, CTest and 9 of 10 scenarios passed; two rounds used | Town-founding scenarios, last round, preflight, `native`, queue |
| #1420 (#565 PR 3) | Build passed; two rounds used | Base update after the four above, then the [animation test](https://github.com/fetch-laboratories/openttd-rust/pull/1420#issuecomment-8045660990) and the four failing checks (scenarios `generate-heightmap-and-cancellation` and `engines-types-definitions`, Python complexity, new residue), last round, preflight, `native` |
| #1426 (#634 PR 5) | Build, CTest and ten scenarios passed; first review's fixes are in | Put the three defects back to prove the new tests, compile the consoles; base update after #1416 and #1420; re-check, preflight, `native` |
| #1422 (#1394 PR 1a) | Build passed; the 17 direct cases match | Base update after #1418 and #1428; console adapters, the scenario, rewrite the PR body, first reviews |
| #1433 (#1394 PR 1b), on #1422 | Unfinished; its C++ has not been compiled | Compile the C++, write the tests and the scenario; take #1422 again only once it is queued ([taking a PR ahead](workflow.md#integration)) |
| #1431 (#1395 PR 1) | Written; pixel tests pass; never built | Base update after #1418, then its first native build, scenarios, console adapters, first reviews |
| #1432 (#1398), on #1418 | Unfinished; the Rust side does not compile yet | `cargo check`, then the C++ side, tests and scenarios |

The seven unfinished ports fill the seven [slots](team.md#slots). Start them in this order, as the implementer limit allows: #1416, #1420, #1422, #1431, #1426, #1433, #1432.

| Work | State | Next action |
| --- | --- | --- |
| Platform cadence | Passed at merge 325 (run 51649119185) | Next at merge 335 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts at merge 323. Last profiled at merge 326 (`.local/steering-47/speed/`) | Next stocktake after merge 335 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/steering-47/`, `.local/retained-network-693`.
- Finished builds of open PRs, which housekeeping would reclaim after two idle hours: `t3-fef9a0c7-5cc89aa70defcf4a` (#1416), `t3-c40c82e8-cfcd966bb57e5afd` (#1420), `t3-d6f248d9-c18702163847da4a` (#1426), `t3-b0e097e8-87dbaabfa379f232` (#1422), `t3-c7d84c6d-dd510acb0b02dff0` (#1431).
