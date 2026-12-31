# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 493 (`b9ad1a1a84`, #1692). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 493 |
| --- | ---: |
| Original C++ remaining / retired | 104,255 / 180,100 (63.34%) |
| Fork source glue (incl. generated records) | 19,819 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,860 / 1,751 |
| Measured fork C++ series | 138,685 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 139,324 |
| Rust `.rs` code / oracle text | 426,486 / 36,877 |
| Tooling code lines | 141,289 |
| Exports / callback slots | 2,038 / 461 |

- **Pace, merges 482–493:** 12 merges in 5.1 running hours, seven of them ports; about 1,800 original lines an hour (690 in merges 470–481).
- **Closed cleanup inventories (m493; m481 in brackets):** 247 (240) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 61 (60) bare-integer sites outside export shims (the new one is a false hit: the number of tracks of a MIDI file, `midi.rs`) and 313 (314) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,398 lines / 44,522 words.
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 493 (`b9ad1a1a84`), six of six scenarios equal. Since merge 481 candidate Ir moved by −0.36% to +0.23%. Nothing is near its band (all six sit 5.4% to 9.7% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 493 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,494,321,515 | −5.39% | 1.101 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,219,982,036 | −9.66% | 1.021 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,373,504,076 | −9.29% | 1.019 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,929,139,612 | −6.98% | 1.091 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,449,680,374 | −7.37% | 1.056 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,707,582,853 | −9.31% | 1.038 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 493) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,220 | 1,174 | Phase 5: window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,290 | 897 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
| Save/load | 13,388 | 93 | 67 | The faces left by #1406, with their last C++ callers |
| Script API | 14,908 | 6,916 | 1,490 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 4,405 | 670 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 682 | 298 | GUI and its resolvers in phase 5 (#1518) |
| Support | 21,617 | 5,594 | 1,076 | Phase 5 platform and GUI callers |
| Graphics and viewport | 10,985 | 604 | 345 | Phase 5 drivers (#1522) |
| Data tables | 17,295 | 1,765 | 47 | #1448 in phase 5 |
| GUI | 52,179 | 33,172 | 1,640 | Phase 5 (#1508–#1519) |
| Platform | 11,941 | 5,308 | 162 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,279 | 1,309 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,644 | Each side's owner; final exit |
| **Source total** | **284,355** | **104,255** | **19,819** | **124,074 compiled (+14,611 tools/ABI + 639 `COMMAND_SOURCE` = 139,324)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 93 PRs (51 port PRs merged at merge 494, incl. phase 2 & 4 leaves, +9 standalone scenario PRs). Closed: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`. Under way, with their merged PRs: `#1501 PRs 1–2`, `#1448 PR 1`, `#1508 PRs 1a–2`, `#1509 PR 1`, `#1511 PRs 1 and 2a`, `#1512 PR 1`, `#1513 PRs 1a–3`, `#1515 PR 1`, `#1521 PRs 1–2a`, `#1523 PRs 1–3` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its exit holds, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1515 PR 2** (league tables, goals, story book), as 2-s, its scenarios (600–750, waits on nothing; the author first tries a save that starts a game script on the original), and 2 (4,700–5,100), after 2-s. Unread corrections: the title of a script's league table stays encoded and is decoded each time it is shown, and `gui-game-script` renames the company meanwhile; `objectives-console.cpp` opens no question window.
- **#1508 PR 3** (text file and help windows), as its scenarios (about 350, waits on nothing) and the port (about 4,100), after them; the port closes #1508. Unread corrections: the survey preview opens its window before it makes the text; three more C++ functions to delete; one kept export; competing changelogs per language in `gui-text-files`.
- **#1509 PR 2** (main window, status bar, title menu, date, transparency, screenshots), as its scenarios (about 350, waits on nothing; first check whether the title screen's frames compare at all) and the port (about 4,500), after them. Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1509#issuecomment-8233295014).

Each needs its plan (scenarios can be written any time; list builders need not wait for other owners, #1513):
- **#1511 PRs 3–4**; PR 3 no longer ports `vehicle_clicked`. **#1512 PRs 3–5**. **#1514 PR 3**.
- **#1515 PR 3** (livery, manager face), then PR 4.
- **#1521 PR 2b** (`win32_m.cpp`, `dmusic.cpp`; ~4,000; [handoff](https://github.com/fetch-laboratories/openttd-rust/issues/1521#issuecomment-8242011637)).
- **First PRs of #1510, #1514, #1516–#1519 and #1522** (from `openttd-gui`, #1595, per #1507's table). #1518 PRs 1 and 3 wait for #1508 PR 3; its PR 2 does not.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network ends with #668 (#1691).
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 49 (after merge 469, `c27484351a` / `a0b043307c`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Fathom cases to check:** `#1661` (CI waits; its fix is #1664, but #1669 raised the feature powerset from 17 pairs to 60, about five minutes more for each run, until #1686 cut it to 18 with a limit; the step took 226 s in that merge group; #1687 records 37 feature sets, from 33), `#1441` (close-time handoffs; #1668) and `#1442` (between its bars at `9/35`; re-check after the next ~30 concurrent ports).
- **ADR 0002 save scope settled (user decision, 2026-12-30):** OpenTTD 14.x and 15.x saves stay in scope; pre-14.x (TTO/TTD/TTDPatch and OpenTTD 0.6–13.x) is out of scope, with already-ported Rust legacy loaders queued for post-rewrite deletion in `#1662`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability), #1690 (tools batch after merge 493).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1441), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Root runs since merge 469; live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment and GitHub.

| Item | State | Next action |
| --- | --- | --- |
| Cadences | Platform passed at 491 ([52911429612](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52911429612)); housekeeping done at 489; stocktake of 493 is this commit | Housekeeping at 494, platform at 501, stocktake at 505 |
| Merge order | #1691, then as each is green: #1693 (#1513 PR 4), #1512 PR 2, #1511 PR 2b | Root reads resolutions that come after a last review round |
| Open port work | #668 (#1691, closes it), #1513 PR 4 (#1693, closes it), #1512 PR 2, #1511 PR 2b | Start the next port when fewer than four implementers are active |
| Tools batch (holds no port slot) | [#1690](https://github.com/fetch-laboratories/openttd-rust/issues/1690), [picked at this stocktake](https://github.com/fetch-laboratories/openttd-rust/issues/1690#issuecomment-8247549379), not dispatched | Dispatch at the next free implementer place |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Steering evidence: `.local/steering-47/`, `.local/steering-48/`, `.local/steering-49/`.
