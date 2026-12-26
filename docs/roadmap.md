# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The tip and the counts are merge 370 (`c6b5567b61`). Phase 2 is current: its last port has merged and its memory check (#1533) is left; phases 1 and 3 have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 370 |
| --- | ---: |
| Original C++ remaining / retired | 160,154 / 124,201 (43.68%) |
| Fork source glue (incl. generated records) | 21,342 |
| Tracked `tools/` C++ / ABI non-record C++ | 10,915 / 1,968 |
| Measured fork C++ series | 194,379 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 195,099 |
| Rust `.rs` code / oracle text | 328,373 / 31,203 |
| Tooling code lines | 116,769 |
| Exports / callback slots | 2,031 / 666 |

- **Baselines (m358):** 3 shared-accessor hits, 4 rebound-callee, 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m370):** 137 missing comment lines (counted in one function at a time, so a comment that moved into a helper with its lines counts; the porting reviewer judges each), 56 bare-integer sites outside export shims and 412 in them, 38 export-only >7-param functions (`migration/clippy-debt.json`: 1,394 rows / 3,727 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); #1533's memory check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 356, six of six scenarios equal. Nothing is near its band and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 356 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,589,157,965 | −1.80% | 1.142 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 23,063,240,457 | −6.23% | 1.059 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 22,149,117,478 | −6.00% | 1.056 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,016,104,518 | −4.92% | 1.114 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,609,952,799 | −5.07% | 1.087 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,207,366,849 | −5.44% | 1.076 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. #1388 did not lower the play counts: the map view that `get_slope_pixel_z` (`movement.rs`) builds on every call, 2.9% of Opus and Grok at merge 277, is still there (#275).

## Phases

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 370) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 7,299 | 2,072 | Phase 4 startup (#1400); phase 5 drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 6,234 | 908 | Phase 5: headers and pool shells (#1502), command headers (#1501); phase 4 startup and timers (#1400) |
| Save/load | 13,388 | 1,724 | 290 | The settings chunks (`OPTS`, `PATS`) in phase 4, and the codec's C++ with them |
| Script API | 14,908 | 7,026 | 1,491 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 8,760 | 1,175 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,107 | 341 | Phase 4 for text, settings, sound (#1320) and profiling; GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 12,075 | 1,264 | Phase 4 |
| Graphics and viewport | 10,985 | 5,930 | 341 | Phase 4 |
| Data tables | 17,295 | 7,587 | 43 | #1447 and #1448 in phase 5; the rest with phase 4's owners |
| GUI | 52,179 | 51,054 | 1,050 | Phase 5 |
| Platform | 11,941 | 11,709 | 85 | Phase 5 |
| Vendored | 55,148 | 38,180 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,406) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,469 | 1,799 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,483 | Each side's owner; final exit |
| **Source total** | **284,355** | **160,154** | **21,342** | **181,496 compiled (+12,883 tools/ABI + 720 `COMMAND_SOURCE` = 195,099)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 2: storage (#716) | Rust owns every simulation pool and the map. The recount is done and every line left has an owner. Every port has merged, the last at merge 368 (#1527). Left: the memory check (#1533) (`COMMAND_SOURCE` stays in `stations.py` until phase 5) | Rust owns every simulation pool and the map (the three network pools are phase 5's); no field of a pool or the map that Rust uses is behind a native service. State with a phase 4 owner (settings, `_random`, timers, signs) does not count, nor do the sprites and viewport bounds that phase 5's drawing writes (#1447) | **Current** |
| 2 | Phase 4: support | ~24,000 lines (support, graphics/viewport, the settings chunks with the save codec's last C++, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Begun beside phase 2; plan: [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393), 36,335 lines with the bundled JSON's users and the leaves of phase 2 |
| 3 | Phase 5: GUI, drawing, networking, platform | 99,459 lines in 25 owners and 77 PRs, the leaves of phases 2 and 4 included | Per [planning](planning.md#goal-and-phases) | Planned: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505). #1506 and #1501 PR 1a have merged, #1501 PR 1b and #1520 run; phase 4's ready items keep precedence |
| 4 | Phase 6: Squirrel & final retirement | Squirrel with about 7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Carry the ports of the [resume checkpoint](#resume-checkpoint) to their merges, and dispatch the [ready queue](#ready-queue) into the slots they free.
2. Close phase 2: run the memory check of [#1533](https://github.com/fetch-laboratories/openttd-rust/issues/1533) on the tip once its trial has shown what to run, and fix or file what it finds. The user chose it on 2026-12-25 over the all-member deep check, which does not run.
3. Dispatch phase 4's owners in the order of [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) into the slots phase 2 leaves free.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

No reviewer has read the last corrections of the plans below: name them to the PR's behaviour reviewer.

Running beside the ports, without a slot: **#1533** (memory check: the tool change and the planted-fault trial; its final run takes a slot) and **#1507 PR 1a** (the layout of every window descriptor compared in both games).

Planned and reviewed, waiting only for a slot:
1. **#1523 PR 1a** (delete the macOS and BeOS files, which no longer compile; about 5,900 lines, nearly all deletions; [ADR 0044](adr/0044-supported-targets-no-releases.md)).
2. **#1447 PR 1** (which sprites NewGRFs give canals, rail, roads and vehicles; 4,000 to 4,800). It goes before #1448 PR 1 and adds the first scenarios that compare drawn NewGRF sprites.

Planned and reviewed, waiting on an open port:
- **#1523 PR 1b** (crash handling and the OS layer; about 4,700), after PR 1a.
- **#1404 PR 1b** (signs, text effects; about 3,000), which can be written from PR 1a's commit 702509c1e9 now; it takes the first free slot and merges after PR 1a and #1403 PR 2. **#1404 PR 2** (movement, highlighting) needs its own plan once PR 1a runs.
- **#1507 PR 1b** (window system core: widgets, containers, the Rust window's record and trait; about 5,000, for a lead and one partner), after #1403 PRs 1 and 2; its shared commit and the containers can be written before. Eleven window owners build on it.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file. A PR of the drawing chain (#1402 PR 2, #1403, #1404) runs them and adds steps for what it changes.

Behind them, as [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)'s table says: #1403 (drawing primitives), #1404 (viewport), #1405 (screenshots), #1406 (save codec), #1320 and #1321.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5), [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). The network plans #730, #1199 and #668 may start beside phase 4 in #1505's order ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1505)). #1447 holds the simulation drawing that phase 2 leaves for phase 5, and #1448 what only C++ windows still need.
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
- **Process & maintenance:** #1067 (fathom tracker; open: #1438, #1440, #1441, #1442), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

### Open ports

An agent holds each; the PR's status comment has its state. There are six [slots](team.md#slots): with seven ports open, the next port waits until #1320 and one more have merged, and until a build waits less than about 20 minutes.

| Port | Waits on |
| --- | --- |
| #1501 PR 1b (command posting), with a partner if its two parts hold | Nothing. Phase 5's windows wait for it, and #730 PR 1 goes after it. PR 2 (`Do` and the facades) comes right after, since it ends the last double path |
| #1520 PR B (HTTP; PR A merged as #1532) | #1320 (the same CI files); then root's bootstrap Full |
| #1402 PR 2 (text layout; #1534) | Its first review round. #1403 PR 2 waits for it |
| #1321 PR 2 (setting descriptors and tables, `OPTS`, `PATS`), with up to two partners once its shared commit is pushed | Nothing. It heads the settings chain (#1321 PR 3, #1399 PR 2, #1406, #1400 PR 2); #1400 PR 2 also converts the four large service tables, the shared one under #1487 |
| #1403 PR 1 (screen, cursor, shapes, sprites; #1535), then PR 2 (drawing text; about 1,400) by the same agent | #1320 and #1402 PR 2, with which PR 1 conflicts; then its last preflight and `native`. PR 2 is being written on a join with #1402 PR 2; #1507 PR 1b waits for it |
| #1404 PR 1a (viewport drawing, sprite sorting) | #1403 PR 1, on whose reviewed head it starts. #1405, #1447 PRs 2 to 7 and #1507 PR 3 wait for it |
| #1320 (sound, mixer, sound loaders; #1525) | Its last merge of `rust-migration`; then a second bootstrap Full |

| Work | State | Next action |
| --- | --- | --- |
| Platform cadence | Running at merge 365 | Next at merge 375 ([every 10th](root-workflow.md#cadences)) |
| Tools batch | [#1528](https://github.com/fetch-laboratories/openttd-rust/issues/1528) collects items | Pick when #1525 and #1520 PR B have merged, since two items change workflow files |
| Speed set & stocktake | Stocktake counts at merge 370, profile at merge 356 and owed for merge 370, in a slot that a port frees (`.local/worktrees/root-stocktake-345`). In a busy session run it in halves | Next stocktake after merge 382 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/steering-46/`, `.local/steering-47/`, `.local/retained-network-693`.
