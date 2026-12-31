# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 505 (`b42db6f0ed`, #1704). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 505 |
| --- | ---: |
| Original C++ remaining / retired | 90,958 / 193,397 (68.01%) |
| Fork source glue (incl. generated records) | 19,060 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,788 / 1,678 |
| Measured fork C++ series | 124,484 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 125,123 |
| Rust `.rs` code / oracle text | 436,914 / 36,877 |
| Tooling code lines | 143,583 |
| Exports / callback slots | 1,972 / 415 |

- **Pace, merges 494–505:** 12 merges in 5.3 running hours, seven of them ports; about 2,500 original lines an hour, half of them the bundled `opengl` with its back-end (1,800 in merges 482–493).
- **Closed cleanup inventories (m505; m493 in brackets):** 252 (247) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 61 (61) bare-integer sites outside export shims (one is a false hit: the number of tracks of a MIDI file, `midi.rs`) and 304 (313) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,396 lines / 44,741 words.
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 505 (`b42db6f0ed`), six of six scenarios equal. Since merge 493 candidate Ir moved by −0.42% to +0.40%. Nothing is near its band (all six sit 5.0% to 9.8% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 505 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,504,252,842 | −5.02% | 1.105 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,185,769,483 | −9.80% | 1.019 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,346,439,868 | −9.41% | 1.018 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,912,620,037 | −7.37% | 1.086 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,433,866,572 | −7.60% | 1.053 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,657,985,490 | −9.69% | 1.034 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 505) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,184 | 1,161 | Phase 5: window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,234 | 883 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
| Save/load | 13,388 | 93 | 67 | The faces left by #1406, with their last C++ callers |
| Script API | 14,908 | 6,877 | 1,488 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 3,131 | 460 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 680 | 297 | GUI and its resolvers in phase 5 (#1518) |
| Support | 21,617 | 4,765 | 1,012 | Phase 5 platform and GUI callers |
| Graphics and viewport | 10,985 | 600 | 343 | Phase 5 drivers (#1522) |
| Data tables | 17,295 | 1,595 | 47 | #1448 in phase 5 |
| GUI | 52,179 | 29,093 | 1,546 | Phase 5 (#1508–#1519) |
| Platform | 11,941 | 4,199 | 202 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 32,323 | 0 | `fmt`, `catch2` and two small ones (23,549) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,184 | 1,162 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,392 | Each side's owner; final exit |
| **Source total** | **284,355** | **90,958** | **19,060** | **110,018 compiled (+14,466 tools/ABI + 639 `COMMAND_SOURCE` = 125,123)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 93 PRs (58 port PRs merged at merge 507, incl. phase 2 & 4 leaves, +14 standalone scenario PRs). Closed: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`. Under way, with their merged PRs: `#1501 PRs 1–2`, `#1448 PR 1`, `#1509 PR 1`, `#1511 PRs 1–2b`, `#1512 PRs 1–2`, `#1515 PRs 1–2`, `#1521 PRs 1–2a`, `#1522 PR 1`, `#1523 PRs 1–3` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its exit holds, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1512 PR 3** (purchase window; one PR of 3,200–3,500; waits on nothing). Unread corrections: `Engine::GetCost` goes and its export stays with a kept row; two calls of `eng_list_sort_partial` on the whole list; `gui-purchase` buys an engine before any wagon and sends `CmdMoveRailVehicle`.
- **#1514 PR 1** (industry funding, view, directory), as 1-s, its scenarios (450–600, waits on nothing), and 1 (4,700–5,200; past 3,900 before the directory, that becomes 1b), after 1-s and #1708. Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1514#issuecomment-8254242658).
- **#1522 PR 2** (main loop, SDL), as 2-s, its scenarios (about 750, waits on nothing), 2a (2,600) and 2b (3,600). Unread corrections of 2b: decisions 4, 7 and 12 of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1522#issuecomment-8254329718). Asked of the user, holding nothing: whether `simulate --threaded` may run before and after 2b.
- **#1515 PR 3** (livery and manager face windows), as 3-s, its scenarios (waits on nothing), and 3, after them. Unread corrections: no rows in `kept-fixture-exports.txt`, and the three functions stay; one parent group with a colour of its own, and the competitor's livery view by switching company while the window is open; `FaceVar::GetSprite` with its assertion and `ASPECT_TOGGLE_SIZE`.

Each needs its plan (scenarios can be written any time; list builders need not wait for other owners, #1513):
- **#1511 PR 3** (refit, vehicle view; beside #1512 PR 3; no longer ports `vehicle_clicked`), then **PR 4** (depot) after both.
- **#1512 PR 4** (timetable) after #1509 PR 2, then **PR 5** (orders).
- **#1514 PRs 2** (industry chain, subsidies) after PR 1, **and 3** (towns) any time. **#1515 PR 4** (company view, finances) after PR 3.
- **#1516 PRs 1b** (coverage texts, join window), **2** (link graph) and **3** (small map). **#1519 PRs 2** (client list, chat) and **3** (content, survey).
- **#1521 PR 2b** (`win32_m.cpp`, `dmusic.cpp`; ~4,000; [handoff](https://github.com/fetch-laboratories/openttd-rust/issues/1521#issuecomment-8242011637)). **#1522 PRs 3–4** (Windows, Allegro).
- **First PRs of #1510, #1517 and #1518** (from `openttd-gui`, #1595, per #1507's table); #1508 PR 3, which two of them waited for, has merged.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network itself is Rust; its windows are #1519.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 49 (after merge 469, `c27484351a` / `a0b043307c`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Fathom cases to check:** `#1661` (CI waits; its fix is #1664; the feature powerset is bounded since #1686), `#1441` (close-time handoffs; #1668) and `#1442` (between its bars at `9/35`; re-check after the next ~30 concurrent ports; #1699 changes the lists that caused 12 of 32 conflicting base merges in merges 482–505). Being worked on: `#1705` (`network-protocol-loopback` fails by a new race each time one is fixed).
- **ADR 0002 save scope settled (user decision, 2026-12-30):** OpenTTD 14.x and 15.x saves stay in scope; pre-14.x (TTO/TTD/TTDPatch and OpenTTD 0.6–13.x) is out of scope, with already-ported Rust legacy loaders queued for post-rewrite deletion in `#1662`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability), #1699 and #1707 (tools batch after merge 505).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1705, #1661, #1442, #1441), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Root runs since merge 469; live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment and GitHub.

| Item | State | Next action |
| --- | --- | --- |
| Cadences | Platform passed at 501 ([52951844998](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52951844998)); housekeeping done at 504; stocktake of 505 is this commit | Housekeeping at 509, platform at 511, stocktake at 517 |
| Merge order | #1708, then item 1 of #1699, then as each is green | Root reads resolutions that come after a last review round |
| Open port work | #1514 PR 4 (#1708), #1519 PR 1, #1516 PR 1a-s and 1a, #1509 PR 2 with its scenarios | Start the next port when fewer than four implementers are active |
| Tools batch (holds no port slot) | [#1699](https://github.com/fetch-laboratories/openttd-rust/issues/1699), [picked at this stocktake](https://github.com/fetch-laboratories/openttd-rust/issues/1699#issuecomment-8254014063) with #1707 (a flaky terminal test), under way | Root names the moment for its item 1, which touches every window port once |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Steering evidence: `.local/steering-47/`, `.local/steering-48/`, `.local/steering-49/`.
