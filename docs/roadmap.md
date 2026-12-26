# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The counts are merge 394 (`004e89ce44`). Phase 2 is current: its last port has merged and its memory check (#1533) is left; phases 1 and 3 have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 394 |
| --- | ---: |
| Original C++ remaining / retired | 141,178 / 143,177 (50.35%) |
| Fork source glue (incl. generated records) | 21,625 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,623 / 1,977 |
| Measured fork C++ series | 177,403 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 178,123 |
| Rust `.rs` code / oracle text | 357,307 / 33,189 |
| Tooling code lines | 124,954 |
| Exports / callback slots | 2,049 / 640 |

- **Baselines (m358):** 3 shared-accessor hits, 4 rebound-callee, 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m394):** 168 missing comment lines (counted in one function at a time, so a comment that moved into a helper with its lines counts; the porting reviewer judges each), 55 bare-integer sites outside export shims and 317 in them, 11 export-only >7-param functions (`migration/clippy-debt.json`: 1,265 rows / 3,345 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); #1533's memory check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 382, six of six scenarios equal. Nothing is near its band and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 382 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,516,485,540 | −4.55% | 1.110 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,754,928,022 | −7.49% | 1.045 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,879,211,086 | −7.15% | 1.044 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,017,778,747 | −4.88% | 1.114 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,588,729,038 | −5.38% | 1.087 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,075,184,257 | −6.46% | 1.070 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. #1388 did not lower the play counts: the map view that `get_slope_pixel_z` (`movement.rs`) builds on every call, 2.9% of Opus and Grok at merge 277, is still there (#275).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 394) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 6,058 | 1,574 | Phase 4 startup (#1400); phase 5 drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,947 | 947 | Phase 5: headers and pool shells (#1502), command headers (#1501); phase 4 startup and timers (#1400) |
| Save/load | 13,388 | 1,114 | 172 | The settings chunks (`OPTS`, `PATS`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 6,946 | 1,497 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 8,174 | 1,184 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,018 | 330 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 7,415 | 1,097 | Phase 4 |
| Graphics and viewport | 10,985 | 1,372 | 563 | Phase 4 |
| Data tables | 17,295 | 7,428 | 47 | #1447 and #1448 in phase 5; the rest with phase 4's owners |
| GUI | 52,179 | 48,323 | 1,663 | Phase 5 |
| Platform | 11,941 | 7,987 | 114 | Phase 5 |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,469 | 1,738 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,699 | Each side's owner; final exit |
| **Source total** | **284,355** | **141,178** | **21,625** | **162,803 compiled (+14,600 tools/ABI + 720 `COMMAND_SOURCE` = 178,123)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 2: storage (#716) | Rust owns every simulation pool and the map. The recount is done and every line left has an owner. Every port has merged, the last at merge 368 (#1527). Left: the memory check (#1533) (`COMMAND_SOURCE` stays in `stations.py` until phase 5) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no field of a pool or the map that Rust uses is behind a native service. State with a phase 4 owner (settings, `_random`, timers, signs) does not count, nor do the sprites and viewport bounds that phase 5's drawing writes (#1447) | **Current** |
| 2 | Phase 4: support | ~24,000 lines (support, graphics/viewport, the settings chunks with the save codec's last C++, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Begun beside phase 2; plan: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2 |
| 3 | Phase 5: GUI, drawing, networking, platform | 99,459 lines in 25 owners and 77 PRs, the leaves of phases 2 and 4 included | Per [planning](planning.md#goal-and-phases) | Planned: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505). #1506, #1520 and #1501 PRs 1 and 2 have merged (PR 3 waits for the last C++ caller); #1507 PR 1b merged at m384; phase 4's ready items keep precedence |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Carry the ports of the [resume checkpoint](#resume-checkpoint) to their merges, and dispatch the [ready queue](#ready-queue) into the slots they free.
2. Close phase 2: run the memory check of [#1533](https://github.com/fetch-laboratories/openttd-rust/issues/1533) on the tip once its trial has shown what to run, and fix or file what it finds. The user chose it on 2026-12-25 over the all-member deep check, which does not run.
3. Dispatch phase 4's owners in the order of [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) into the slots phase 2 leaves free.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

No reviewer has read the last corrections of the plans below: name them to the PR's behaviour reviewer.

Running beside the ports, without a slot: **#1533** (memory check: root's final run on merge 394 is going, in `.local/worktrees/root-memory-check`; its agent adds a small Valgrind part for reads of memory never written, the one kind that nothing else sees; phase 2 closes after both) and **#1507 PR 1a** (the layout of every window descriptor compared in both games; #1537), which is ready and waits for the user's answer on a few seconds of paid CI ([ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)).

Planned and reviewed, waiting only for a slot:
1. **#730 PR 2** (network: client list, chat, RCON, timers; 4,300 to 5,000), beside PR 1. PR 5 takes the 19 console commands and four hooks left of #1399, which is closed.

Planned and reviewed, waiting on an open port:
- **#1507 PR 4b** (mouse and wheel; 3,350), on 4a's shared commit: next free slot. **PR 5b** (lists, edit boxes, menus, `signs_gui.cpp`; 2,750) after 4a and 5a. The twelve window owners start after 5b; their scenarios can be written at any time.
- **#1447 PR 2b** (dispatch of tile drawing, foundations, clear land, trees, void, water; 3,300 to 3,900) and **PR 3a** (catenary; 2,300 to 2,900), side by side, on the scenes of PR 2a (merged at m391). PR 3b (rail; 2,300 to 2,900) after both.
- **#1400 PR 2a** (start and exit scenario, `InitializeGame`, simulation timers, the shared (#1487), world and NewGRF loading tables; about 3,800), after #1405 (#1559); its scenario can start now. **PR 2b** (options, start, exit, fatal errors, autosave timer, session table; about 4,500), after 2a and #1406 PR 2: it ends phase 4.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file. A PR of the drawing chain (#1402 PR 2, #1403, #1404) runs them and adds steps for what it changes.

Behind them, as [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)'s table says: #1405 (screenshots), #1406 (save codec) and #1400 PR 2 (startup).

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5), [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). The network plans may start beside phase 4 in #1505's order: #730, then #1199 and #668 after its PR 4 ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1505)). #1447 holds the simulation drawing that phase 2 leaves for phase 5, and #1448 what only C++ windows still need.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 47 (after merge 326); findings and figures are in the [steering log](history/steering.md).

For the next steering to judge:
- **Fathom cases:** #1438, #1440, #1441 and #1442 have landed, each judged by its own number.
- **Partners:** seven PRs could not decide whether they help; compare again by size.
- **Ownership gaps:** when #1437 closes, no field of a pool or the map that Rust reads is behind a service.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #1533 (phase 2's memory check), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #710 and #724 (host reliability).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 wait for #1507 PR 5b, #1521, #1522 and #1523 PR 2 (the Windows API, fonts and program entry) for their plans ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1438, #1440, #1441, #1442), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

### Open ports

An agent holds each; the PR's status comment has its state. There are six [slots](team.md#slots): all are taken. A build waited 14 minutes at merge 390.

| Port | Waits on |
| --- | --- |
| #1507 PR 3b (placing, descriptors, the last slots of 3a; `t3/1507-pr3b-placing-descriptors`) | Nothing: PR 3a merged at m395 (#1554). Its evidence and platform run, then review |
| #1507 PR 4a (keys, hotkeys, window timers, `UpdateWindows`; 3,250) and PR 5a (the trait of a Rust window, descriptors, `viewport_gui.cpp`; 3,250), side by side | 4a rebases onto 3b's `818c55eafe`, then 5a onto 4a's shared commit; they merge after 3b, which follows #1554 by the same agent |
| #730 PR 1 (network: connecting, server names; 2,700 to 3,600), which ends #693's retries | Nothing |
| #1406 PR 2 (save filters, save thread, load and save control; about 6,650, of which 2,050 are plain deletions; one PR) | Part A (filters, libraries) needs nothing; the rest is written on #1559. It changes two workflow files: root reads them and requests its bootstrap Full |
| #1405 (screenshots, image import; 4,700 to 5,300; it closes the issue; #1559) | Its merge of m395, then the closure check and the bootstrap Full that root requests |

| Work | State | Next action |
| --- | --- | --- |
| Platform cadence | Passed at merge 385 ([51937423623](https://github.com/fetch-laboratories/openttd-rust/actions/runs/51937423623)) | Runs at merge 395 ([51974431474](https://github.com/fetch-laboratories/openttd-rust/actions/runs/51974431474)); next at 405 ([every 10th](root-workflow.md#cadences)) |
| Tools batch | [#1553](https://github.com/fetch-laboratories/openttd-rust/issues/1553): both items picked, dispatched to its agent; it holds no slot | Next pick at the stocktake after merge 406 |
| Speed set & stocktake | Counts at merge 394; profile at merge 382, the next runs on merge 394 after the memory check (`.local/worktrees/root-stocktake-345`) | Next stocktake after merge 406 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Memory check of #1533: `.local/worktrees/root-memory-check`.
- Speed & stocktake: `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/steering-47/`, `.local/retained-network-693`.
