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

- **Baselines (m275):** 14 shared-accessor hits, 37 rebound-callee, 0 orphan-export (baseline retired by #1297), 17 uncalled-member-export, 0 uncalled-free-function.
- **Closed cleanup inventories (m277):** 94 missing comment lines (78 at m263; the 16 new are a counting error but for one lost comment, both on #1340), 407 bare-integer sites, 46 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,896 rows / 5,240 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274), counted again at merge 277. TGP is 0.27% above its anchor, which projects to 1.140x; every play save is 1.5% to 2.3% below its anchor. Nothing is near its band. **No speed pass is owed:** the libraries that make the anchors stale (`libcurl` and four Kerberos ones) run no instruction in any counted loop, so they block only the printed projection. Profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 277 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,643,615,992 | +0.27% | 1.167 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 24,034,759,451 | −2.28% | 1.104 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 23,060,174,213 | −2.13% | 1.100 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,147,345,390 | −1.81% | 1.151 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,856,951,469 | −1.52% | 1.131 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,643,304,245 | −2.06% | 1.114 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The largest cost nothing owned, a map descriptor rebuilt on every slope and tile query (2.9% of Opus and Grok), goes with #565 ([sites](https://github.com/fetch-laboratories/openttd-rust/issues/275)).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 277) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,564 | 3,273 | Phase 2 (#716) for pool and map bodies; phase 4 startup; phase 5 drawing (about 3,300) and command facades |
| Simulation storage | 13,724 | 8,656 | 1,370 | Nearly all headers: phase 2 retires about a fifth, the rest goes with its last C++ reader (phase 5) |
| Save/load | 13,388 | 7,516 | 1,266 | Phase 2 for pool and map chunks and afterload; the gamelog, settings and game-script text chunks (`GLOG`, `OPTS`, `PATS`, `GSTR`) in phase 4, and the codec's C++ with them |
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
| 1 | Phase 2: storage (#716) | All pools with their save/load and afterload parts, the script APIs that waited on them (#1345), #736 pool fixtures, `COMMAND_SOURCE` (#634), and the map (#565), which waits on no pool. About 8,000 to 10,000 original lines ([basis](history/navigation.md)) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no Rust-used field behind a native service | **Current** |
| 2 | Phase 4: support | ~31,900 lines (support, graphics/viewport, the gamelog and `GSTR` chunks with the save codec's last C++, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next. Planned when fewer than three ready owners remain ([trigger](planning.md#goal-and-phases)), without the browser build ([ADR 0044](adr/0044-supported-targets-no-releases.md)). Holds #1320, #1321 and #1347 |
| 3 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines of its own areas (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and about 11,000 phase 2 leaves: type and map headers, command facades, simulation drawing | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) under the implementer limit the user gives the new session: the review-tool fix and **#1350** (build speed) take the first two slots. Start planners for the ready-to-plan entries at once; they hold no implementer slot ([slots](team.md#slots)).
2. Finish phase 2's pools and map; its exit runs the all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every phase-2 pool brief (#656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and phase-3 `*-fixture.hpp` headers inside the pool port. Add no fixture header for a moved record; extend an existing one.
4. Plan phase 4 when its [trigger](planning.md#goal-and-phases) fires. It has not: six unstarted items of phases 2 and 4 wait on no open PR.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 2 fills the slots ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Planned and reviewed, in dispatch order:
1. **#1350** (build speed): in #1352, unfinished.
2. The tools batch **#1340**, after its [review-tool fix](https://github.com/fetch-laboratories/openttd-rust/issues/1340#issuecomment-8004361246), in the first slot that frees after #1337 and #1350 ([answers](https://github.com/fetch-laboratories/openttd-rust/issues/1340#issuecomment-7957559446)).
3. **#1349** (fewer C++ rebuilds from shared headers), once #1342 merges and before the ports that edit those headers ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1349)).
4. **#656 PR 2b**, once #1342 merges; its second part waits for #1343 ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/656#issuecomment-8003601430)).
5. **#565 PR 1** (the map's storage and chunks), waiting on nothing.
6. **#635 PR 2** (subsidies and the industry builder), once #1337 merges.
7. **#1345 part 1** (the engine script API), waiting on nothing; it merges before parts 2 and 4 are dispatched.
8. **#907 PR 3** (`PLYR`, the manager face, the allow list), waiting on nothing; not beside #1351 or #907 PR 4 ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/907#issuecomment-8003442401)).
9. **#635 PR 3** (towns), once #1343 merges: the first trial of [several implementers on one work order](team.md#several-implementers-on-one-work-order), three parts after a shared commit.

Ready to plan now, in this order (each waits on nothing, or on one open draft whose plan is reviewed, [rule](team.md#ready-queue-and-pipelining)):
1. **#634 PR 2b**, behind #1343.
2. **#1348** (one Rust archive instead of two, incremental builds), after #1350; small.
3. **#1346** (remove the browser build, with the held Linux half of #1333), once #1340 is dispatched and before phase 4's first port.

Queued behind other work (plan when the predecessor is in review):
- **#1351** (what `AfterLoadGame`, the old loader and persistent storage keep once the pools are gone), after #656 PR 4 and #634 PR 2b.
- **#656 PRs 3 and 5** (planned together, as two PRs that run at the same time after PR 2b), **#656 PR 4**, **#634 PRs 3–5**, **#635 PRs 4 and 5** (PR 4 also waits on #634 PR 2b), **#907 PR 4** and **#1345 parts 2–5** (part 2 first; then 3, 4 with the cargo class, and 5 can run at the same time), each on the predecessor its issue's table names.
- **#1320** (the NewGRF sound bodies #1227 leaves in C++) and **#1321** (settings descriptors and tables, with the settings leaves pool ports leave) and **#1347** (the bundled JSON library, 14,452 lines), with phase 4's owners when phase 4 is planned.

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Steering 46 (2026-12-22, after merge 277), the full review that Steering 45 was not; findings and figures are in the [steering log](history/steering.md). Active actions for root on resume:

1. **#1337 is reviewed and read; it waits only for the review-tool fix** ([checkpoint](#resume-checkpoint)).
2. **Merge the drafts in the order #1337, #1342, #1341, #1343.** It saves one conflicting base update and its review.
3. **Local compute is the largest cost:** 68% and 58% of slot time in the two port sessions. #1350 goes first, beside #1337; #1349 is planned at once. Once #1350 merges, each open draft takes the base before its next preflight.
4. **Two review rounds, three at most** ([ADR 0059](adr/0059-at-most-three-review-rounds.md), [rule](workflow.md#review)). #1337 has used two, so the review in item 1 is its last. #1340 goes early because the tool does not know the limit yet.
5. Fill slots under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md): two implementers unless the user lifts the limit for the session. Build-speed PRs count against it.
6. Ask the user only what [who decides](../AGENTS.md#who-decides) names.

Provisional for Steering 47 to judge:
- **#1350:** on its own tree at one load, an unchanged repeat of the probe step costs under half the CPU-seconds of an empty cache; over the first 20 full runs that reach the step at least 70% of its compiles are hits; and the first `evidence-rust` test in the Linux queue jobs (46 to 74 s now, limit 120 s) has a median under 45 s over five runs.
- **#1170:** the passing preflight median is under 380 s over 30 runs (485 s now).
- **#1277:** close it if none of the ten ports after #1340 merges takes a third records review, and no PR passes three rounds (8 of the last 20 ports did).
- **Base-update reviews:** 0 of 10 found a Major. If the next 10 find none, narrow what triggers one.
- **The build-speed exception:** what its PRs saved in CPU-seconds against the tooling lines and slot time they took.
- **#736:** tracked `tools/` C++ (15,778) is below 12,000 once #634 PR 5, #635 PR 4 and #656 PR 5 merge. Those owners hold about 5,975 of its lines, so the earlier line of 15,432 would have passed with most of them kept.
- **The 8,000-line question** is steering's own figure; correct it if it bites wrongly.
- **Fidelity:** all 20 ports of merges 256 to 277 have been read. No further audit is due until an area's first ports merge, the review rules or model change, or a divergence reaches `rust-migration`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1350, #1349 and #1348 (build speed), #1340 (tools batch for merges 276 to 287), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #1058 (`CargoSpec::array`, planned as #638 PR 5).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request.

The session ran from 17:55Z to about 18:50Z on 2026-12-23 and merged nothing; the tip is still merge 277 plus docs commits. The merge queue is empty. The user set no agent limit for that session beyond what the host carries, usually four implementers; a new one dispatches under the limit the user gives it. Agents were told to stop and push, so read each PR's status comment and head first (GitHub wins). Live state is also in root's [status comment on #3](https://github.com/fetch-laboratories/openttd-rust/issues/3#issuecomment-6841013328).

| Work | State | Next action |
| --- | --- | --- |
| **Review-tool fix** (#1340 items 6 and 7; draft [#1353](https://github.com/fetch-laboratories/openttd-rust/pull/1353), head `d39e0c0993`, worktree `t3-674051b9-2542a0079ccce791`; [scope](https://github.com/fetch-laboratories/openttd-rust/issues/1340#issuecomment-8004361246)) | Written; its Python tests have never run. `ci.py enqueue` demands reviews that `ci.py reviewer` refuses to start, and three of its four review checks have no override | First to resume, since it holds back #1337: run the `test-ci-*.py` files, replay #1337, update the docs, preflight, review. The override does not reach the merge group's check of cleanup records |
| **#1337** (#635 PR 1, industries; ready, head `d573ec1827`, worktree `t3-3a341584-11da0952c3019576`) | Finished. Preflight and Quick pass at head, `native` passed one records-and-comment commit below. All three rounds used, the last accepted. Root [read what was left](https://github.com/fetch-laboratories/openttd-rust/pull/1337#issuecomment-8004244007) and found nothing to fix | Queue it once the review-tool fix has merged. Push nothing to it and start no review |
| **#1350** (build speed; [#1352](https://github.com/fetch-laboratories/openttd-rust/pull/1352), worktree `t3-b45cbbf5-ed3c0ee9bde849da`) | Written, preflight 61 of 61 at `229532ec27`. The repeated compile check costs 149 CPU-seconds alone but 419 inside a full preflight; unexplained until a second run. No review yet | Status comment, then finish and merge early: every open draft gains from it |
| **#1342** (#656 PR 2a, vehicle records; worktree `t3-4baff89b-a73a22b049c21d68`) | Preflight, CTest, ABI probe and 10 scenarios passed at `0485551ffe`. Both first-round reviews reported findings; all seven are fixed at `33f32be84d`, whose C++ has never been built. `native` at the old head is unread | Second port to merge. Finish the fixes, attribute the speed count, one re-check |
| **#1341** (#1058, `CargoSpec`; worktree `t3-ed827834-aafbfac5bef88450`) | Preflight 61 of 61 and CTest pass at `ae2a5c4762`. No review round used and no speed result; `native` is unread. The bridge spec table has no owner issue: file one | Third port to merge. Run the first round, fix, then one base update before the re-check |
| **#1343** (#634 PR 2a, shared station record; draft, head `db2d858ec7`, worktree `t3-9bca52d7-57fcf107d2823332`; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-7952494199)) | Not touched in that session. Built on #1337's branch at `9a9ea7df5b`. 6,968 changed lines. The head's C++ has never been fully compiled and the scenarios have not run; its [status comment](https://github.com/fetch-laboratories/openttd-rust/pull/1343#issuecomment-7960884346) lists the open checks | Last to merge: it conflicts with #1341 in 13 files and #1342 in 14. Take the base after they merge, then check fixes, the native build and scenarios |
| Waiting on the user | Nothing | The user dropped the browser build and approved [housekeeping](root-workflow.md#housekeeping) for every session on 2026-12-22 |
| Platform cadence | Passed at merge 275 (run 51080623223) | Next at merge 285 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake at merge 275; tip counted again at merge 277; anchors at m235 (`674fbd1dbc`) | Next stocktake after merge 287; no speed pass is owed |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/retained-network-693`.
