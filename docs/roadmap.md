# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The fork is at merge 520 (`1d31173ce0`, #1723). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 520 |
| --- | ---: |
| Original C++ remaining / retired | 83,874 / 200,481 (70.50%) |
| Fork source glue (incl. generated records) | 18,381 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,814 / 1,644 |
| Measured fork C++ series | 116,713 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 117,352 |
| Rust `.rs` code / oracle text | 448,506 / 36,877 |
| Tooling code lines | 147,029 |
| Exports / callback slots | 1,893 / 402 |

- **Pace, merges 470–520:** 51 merges in 24 running hours (`2.12/h`), retiring +33,957 original lines (+1,415/h; +1,181/h organic excluding bundled `opengl`) and −36,798 fork C++ (−1,533/h).
- **Closed cleanup inventories (m520; m516 in brackets):** 252 (252) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 60 (61) bare-integer sites outside export shims (one is a false hit: the number of tracks of a MIDI file, `midi.rs`) and 289 (293) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,399 lines / 45,235 words.
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 516 (`09edc19b65`), six of six scenarios equal. Since merge 505 candidate Ir moved by −0.16% to +0.95%: up in five of six, the cause not looked for. Nothing is near its band (all six sit 5.2% to 9.2% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 516 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,500,165,376 | −5.17% | 1.104 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,396,428,115 | −8.94% | 1.029 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,525,900,623 | −8.65% | 1.027 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,943,858,292 | −6.63% | 1.095 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,462,395,354 | −7.19% | 1.058 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,716,835,162 | −9.24% | 1.039 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 520) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,120 | 1,138 | Phase 5: facades (#1448, #1501), NewGRF debug resolvers (#1518); console callers in phase 6 (#736) |
| Simulation storage | 13,724 | 5,149 | 868 | Phase 5: headers and pool shells (#1502), command headers (#1501); script-included headers in phase 6 |
| Save/load | 13,388 | 93 | 66 | Faces left by #1406, with their last C++ callers (#1502, phase 6) |
| Script API | 14,908 | 6,877 | 1,488 | GUI (#1518) in phase 5; script declarations, `ai/`/`game/` and VM shims (6,001 orig + 1,488 glue) in phase 6 |
| Network | 12,713 | 2,054 | 392 | Networking is Rust; multiplayer windows (#1519) in phase 5; script-kept headers in phase 6 |
| NewGRF | 10,785 | 678 | 285 | GUI and its resolvers in phase 5 (#1518) |
| Support | 21,617 | 4,483 | 981 | Phase 5 platform and GUI callers (#1448, #1519, #1521–#1522); script/console-kept headers in phase 6 |
| Graphics and viewport | 10,985 | 591 | 336 | Phase 5 drivers (#1522) and window headers (#1448) |
| Data tables | 17,295 | 1,593 | 47 | Phase 5 (#1448, #1516, #1518, #1522) |
| GUI | 52,179 | 23,579 | 1,269 | Phase 5 (#1510–#1519); `src/widgets/*.h` (393) and `window_type.h` (156) in phase 6 |
| Platform | 11,941 | 4,199 | 202 | Phase 5 (#1521–#1522); `main`/`WinMain` exception frame in phase 6 (#1578) |
| Vendored | 55,148 | 32,323 | 0 | `fmt` (12,020) and `catch2` (11,529) with their last C++ user in phase 6; Squirrel (8,774) in phase 6 ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |
| Upstream tests & fork test glue | 2,248 | 1,135 | 1,162 | Phase 6 (#736); Catch2 retires with the last C++ test |
| Boundary layer | 0 | 0 | 10,147 | Each side's owner in phase 5; final exit in phase 6 |
| **Source total** | **284,355** | **83,874** | **18,381** | **102,255 compiled (+14,458 tools/ABI + 639 `COMMAND_SOURCE` = 117,352; plus 14,432 build-generated non-ABI C++)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / ~93 port PRs (63 port PRs + 18 scenario PRs merged at m520; ~22 unstarted window/driver PRs after #1724/#1725 + 7 cleanup PRs in `#1501`/`#1502`/`#1448`, ~25–35 running hours). Closed: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`, `#1509`. Finished, ready to close: `#1523` (PRs 1–3 merged). Under way: `#1501 PRs 1–2`, `#1448 PR 1`, `#1511 PRs 1–2b`, `#1512 PRs 1–3`, `#1514 PR 4`, `#1515 PRs 1–2`, `#1516 PR 1a`, `#1519 PR 1`, `#1521 PRs 1–2a`, `#1522 PR 1`; not yet started: `#1510`, `#1517`, `#1518`, `#1502` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: `#736` evidence, Squirrel & final retirement ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)) | ~55–65k C++ lines in two tracks: (a) Squirrel-independent `#736` evidence (`12,814` `tools/` C++ + `639` `COMMAND_SOURCE` + `2,297` `src/tests/` + `11,529` `catch2` + `1,644` ABI checks = `28,923`); (b) Squirrel (`8,774`), script/`ai/`/`game/` (`7,489`), `src/widgets/` (`393`), `fmt` (`12,020`), script-kept headers, `main`/`WinMain` and final boundary + `14,432` build-generated C++ | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578); user question [#1726](https://github.com/fetch-laboratories/openttd-rust/issues/1726) open for ADR 0006 |

**Root's first navigation actions (once resumed):** close `#1523` after checking `residue_holders.py owed 1523`; keep [#1726](https://github.com/fetch-laboratories/openttd-rust/issues/1726) open for the user before phase 5's last wave (and if the phase-6 planning trigger fires before an answer arrives, plan `#736` test/console retirement on `#1578` first).

*(Phase 2 [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368; phase 4 [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430. `COMMAND_SOURCE` (639 lines in `tools/simulation/stations.py`) retires with `#736` in phase 6.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1522 PR 2** (main loop, SDL), as 2-s, its scenarios (about 750, waits on nothing), 2a (2,600; less to do after #1519 PR 2) and 2b (3,600). Unread corrections of 2b: decisions 4, 7 and 12 of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1522#issuecomment-8254329718). `simulate --threaded` runs before and after 2b; it passed at merge 516.
- **#1515 PR 3** (livery and manager face windows), as 3-s, its scenarios (waits on nothing), and 3, after them. Unread corrections: no rows in `kept-fixture-exports.txt`, and the three functions stay; one parent group with a colour of its own, and the competitor's livery view by switching company while the window is open; `FaceVar::GetSprite` with its assertion and `ASPECT_TOGGLE_SIZE`.
- **#1519 PR 2** (client list, chat), as 2-s, four scenarios with a scripted peer that joins the game's own server (about 1,000, waits on nothing), and 2 (3,300), after 2-s. Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1519#issuecomment-8257999079).

Each needs its plan (scenarios can be written any time; list builders need not wait for other owners, #1513):
- **#1511 PR 4** (depot; 3,600–4,000) after #1511 PR 3. **#1512 PR 4** (timetable), then **PR 5** (orders), best after #1511 PR 3.
- **#1514 PRs 2** (industry chain, subsidies) after PR 1, **and 3** (towns) any time. **#1515 PR 4** (company view, finances) after PR 3.
- **#1516 PRs 1b** (coverage texts, join window), **2** (link graph) and **3** (small map). **#1519 PR 3** (content, bootstrap, survey; 4,400).
- **#1521 PR 2b** (`win32_m.cpp`, `dmusic.cpp`; ~4,000; [handoff](https://github.com/fetch-laboratories/openttd-rust/issues/1521#issuecomment-8242011637)). **#1522 PRs 3–4** (Windows, Allegro).
- **First PRs of #1510, #1517 and #1518** (from `openttd-gui`, #1595, per #1507's table).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network itself is Rust; its windows are #1519.
- **#736 test evidence:** a fixture retires along the way whenever a Rust test or scenario observes the same behaviour ([delete freely](porting.md#evidence)). All remaining C++ console adapters, `COMMAND_SOURCE`, `src/tests/` and `Catch2` (`28,923` code lines at merge 520) retire in phase 6 ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578#issuecomment-8262160505)) as its Squirrel-independent track.

## Latest steering actions

Steering 49 (after merge 469, `c27484351a` / `a0b043307c`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Fathom cases to check:** `#1661` (CI waits; its fix is #1664; the feature powerset is bounded since #1686), `#1441` (close-time handoffs; #1668), `#1442` (between its bars at `9/35`; re-check after the next ~30 concurrent ports; #1715 gave the shared lists a shape that merges more often), and `#1705` and `#1710` (network scenarios that read or act too early; #1709, #1721), each with its number to watch.
- **`simulate --threaded` is no deep check (user decision, 2026-12-31):** any agent may run it ([deep checks](deep-checks.md#policy)).
- **ADR 0002 save scope settled (user decision, 2026-12-30):** OpenTTD 14.x and 15.x saves stay in scope; pre-14.x (TTO/TTD/TTDPatch and OpenTTD 0.6–13.x) is out of scope, with already-ported Rust legacy loaders queued for post-rewrite deletion in `#1662`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability), #1719 (next tools batch).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1710, #1705, #1661, #1442, #1441), #939 (rules-to-checks candidates), #1726 (user question on ADR 0006 Squirrel / ADR 0057 / #1662 before phase 6 planning).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request.

Live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment and GitHub. The implementers of both open PRs are stopped; both checkouts are clean and pushed. Root has read the commits that follow each last review: no new review is needed.

| Item | State | Next action |
| --- | --- | --- |
| #1724 (#1514 PR 1: industry windows) | Ready, head `3fc77e8cb5`; preflight and Quick passed, re-check accepted at `e604e30007`; `native` run [53010470078](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53010470078) was unfinished at the pause | Read that run; if green, `python3 tools/ci.py enqueue 1724` |
| #1725 (#1511 PR 3: refit and vehicle view windows) | Ready, head `6e7c0949bb`; preflight passed, re-check accepted at `e07ea004c9`; Quick run [53011796415](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53011796415) and `native` run [53011791697](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53011791697) were unfinished at the pause | Read both runs; if green, `python3 tools/ci.py enqueue 1725`, after a base update only if #1724 has landed and conflicts |
| **Implementers** | **The user asked root (2026-12-31) to start no new implementers; every slot is clear** | Start none until the user says so |
| Cadences | Platform passed at 511 ([52982576896](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52982576896)); housekeeping done at 519; stocktake done at 516 | Platform at 521, housekeeping at 524, stocktake at 528 (with the cause of the small slowdown since merge 505) |
| Tools batch (holds no port slot) | [#1719](https://github.com/fetch-laboratories/openttd-rust/issues/1719), not picked: the `elrail` images, and an idea against the conflicts left in `gui_api.rs` | Pick when implementers start again |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Steering evidence: `.local/steering-47/`, `.local/steering-48/`, `.local/steering-49/`.
