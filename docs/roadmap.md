# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The fork is at merge 552 (`0b531d8130`, #1758, `#1517 PR 1b`). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 552 |
| --- | ---: |
| Original C++ remaining / retired | 71,322 / 213,033 (74.92%) |
| Fork source glue (incl. generated records) | 17,492 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,848 / 1,569 |
| Measured fork C++ series | 103,231 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 103,870 |
| Rust `.rs` code / oracle text | 476,059 / 37,260 |
| Tooling code lines | 157,295 |
| Exports / callback slots | 1,816 / 350 |

- **Pace, merges 540–552:** 12 merges in 5.80 running hours (`2.07/h`, 60 m gap; 5.80 h wall), retiring +6,797 original lines (+1,172/h) and −7,384 fork C++ (−1,273/h), including 1 tools PR (#1756), 5 scenario PRs (#1757, #1760, #1761, #1763, #1765), and 6 ownership ports (#1747, #1748, #1753, #1754, #1759, #1758), closing #1511 and #1742. `found-by`: 23/25 non-exempt post-report commits carried the trailer (3 `Cleanup`/`Doc` exempt; 2 non-review CI/test fixes on #1748 and #1758).
- **Closed cleanup inventories (m552; m540 in brackets):** 274 (256) missing comment lines, 60 (60) bare-integer sites outside export shims and 281 (291) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,388 lines / 44,954 words.
- **Issues (`docs/skills/steer/issues.py`):** `52 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue` (return condition not yet met).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 552 (`0b531d8130`, `.local/stocktake-552/`), seven of seven scenarios equal (six anchored + `draw-padhattan-ridge-1996-giant` at `0.962x` original). All six anchored scenarios sit `5.89%` to `10.34%` below the merge-235 anchors (`+0.05%` to `+0.59%` vs m540; `draw-padhattan-ridge-1996-giant` `−0.03%`) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 552 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,481,143,981 | −5.89% | 1.095 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,053,312,307 | −10.34% | 1.013 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,223,245,651 | −9.93% | 1.012 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,896,929,229 | −7.74% | 1.082 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,417,636,447 | −7.83% | 1.051 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,685,471,925 | −9.48% | 1.036 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. On #275, `get_slope_pixel_z` is at parity (`+0.03%` Opus/Grok); the largest unowned single net cost against the original is `train_loco_handler` (`train.rs:3624`, `+3.17%` P2000 at m469), followed by `road::tick` (`+1.30%..+2.04%`) and `tile_loop_trees` (`+1.96%` TGP).

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 552) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,028 | 1,106 | Phase 5: facades (#1448, #1501), NewGRF debug resolvers (#1518); console callers in phase 6 (#736) |
| Simulation storage | 13,724 | 5,021 | 813 | Phase 5: headers and pool shells (#1502), command headers (#1501); script-included headers in phase 6 |
| Save/load | 13,388 | 93 | 64 | Faces left by #1406, with their last C++ callers (#1502, phase 6) |
| Script API | 14,908 | 6,877 | 1,488 | Script declarations, `ai/`/`game/` and VM shims (6,001 orig + 1,488 glue) + script windows in phase 6 (#1578) |
| Network | 12,713 | 1,243 | 340 | Networking is Rust; content/bootstrap/survey windows (#1519 PR 3) in phase 5; script-kept headers in phase 6 |
| NewGRF | 10,785 | 670 | 231 | Debug GUI and its resolvers in phase 5 (#1518 PR 2, #1764) |
| Support | 21,617 | 4,182 | 898 | Phase 5 platform and GUI callers (#1448, #1517, #1519, #1522); script/console-kept headers in phase 6 |
| Graphics and viewport | 10,985 | 545 | 332 | Phase 5 drivers (#1522) and window headers (#1448) |
| Data tables | 17,295 | 1,593 | 47 | Phase 5 (#1448, #1516, #1518, #1522) |
| GUI | 52,179 | 14,819 | 941 | Phase 5 (#1510, #1512, #1514–#1519); `src/widgets/*.h` (393) and `window_type.h` (156) in phase 6 |
| Platform | 11,941 | 1,812 | 239 | Phase 5 (#1522 Win32 & Allegro); `main`/`WinMain` exception frame in phase 6 (#1578) |
| Vendored | 55,148 | 32,323 | 0 | `fmt` (12,020) and `catch2` (11,529) with their last C++ user in phase 6; Squirrel (8,774) in phase 6 ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |
| Upstream tests & fork test glue | 2,248 | 1,116 | 1,150 | Phase 6 (#736); Catch2 retires with the last C++ test |
| Boundary layer | 0 | 0 | 9,843 | Each side's owner in phase 5; final exit in phase 6 |
| **Source total** | **284,355** | **71,322** | **17,492** | **88,814 compiled (+14,417 tools/ABI + 639 `COMMAND_SOURCE` = 103,870; plus build-generated non-ABI C++)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / ~96 port PRs (76 port PRs + 31 scenario PRs merged at m552; ~14 unstarted/in-flight window/driver PRs + 7 cleanup PRs in `#1501`/`#1502`/`#1448`, ~8–13 running hours). Closed (13): `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`, `#1509`, `#1523`, `#1521`, `#1511`. Merged or under way: `#1501 PRs 1–2`, `#1448 PR 1`, `#1510 PRs 1–2s`, `#1512 PRs 1–4`, `#1514 PRs 1 and 4`, `#1515 PRs 1–3`, `#1516 PRs 1a–3`, `#1517 PRs 1a–1b`, `#1518 PRs 1–2`, `#1519 PRs 1–3s`, `#1522 PRs 1–3`; not yet started: `#1502` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: `#736` evidence, Squirrel & final retirement ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)) | ~55–65k C++ lines in two tracks: (a) Squirrel-independent `#736` evidence (`12,848` `tools/` C++ + `639` `COMMAND_SOURCE` + `2,266` `src/tests/` + `11,529` `catch2` + `1,569` ABI checks = `28,851`); (b) Squirrel (`8,774`), script/`ai/`/`game/` (`7,489`), `src/widgets/` (`393`), `fmt` (`12,020`), script-kept headers, `main`/`WinMain`, `ottdres.rc.in` and final boundary + build-generated C++ | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578); Squirrel is dropped last ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |

*(Phase 2 [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368; phase 4 [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430. `COMMAND_SOURCE` (639 lines in `tools/simulation/stations.py`) retires with `#736` in phase 6.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise (six wait on nothing right now: #1519 PR 3, #1510 PR 2a, #1510 PR 2b, #1517 PR 2-3-s, #1514 PR 2-s, #1514 PR 3-s; live in-flight work for #1512 PR 4 #1762, #1518 PR 2 #1764, #1515 PR 3 #1766, #1516 PR 3 #1767, #1522 PR 3 #1769, and #1755 #1770 is tracked on GitHub):
- **#1519 PR 3** (content, bootstrap and survey windows; closes #1519; `3-s` #1757 and `openttd-gui/freetype` #1758 merged; waits on nothing). Unread corrections: all ten of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1519#issuecomment-8275730442).
- **#1510 PR 2a** (music and cheat windows; `2-s` #1763 merged; waits on nothing) and **#1510 PR 2b** (framerate and high score windows; closes #1510 once `2a` also merges; waits on nothing). Unread corrections: all three of [Round 2](https://github.com/fetch-laboratories/openttd-rust/issues/1510#issuecomment-8280091106).
- **#1517 PRs 2–3** (world generation and save/load windows; closes #1517), as `2-3-s` (7 scenarios, waits on nothing), `2` (`genworld_gui.cpp`, after `2-3-s`), and `3` (`fios_gui.cpp`, after `2`). Unread corrections: all three of [Round 2](https://github.com/fetch-laboratories/openttd-rust/issues/1517#issuecomment-8284869771).
- **#1514 PR 2** (industry chain and subsidies), as `2-s` (six scenarios, waits on nothing) and `2` (after `2-s`). Unread corrections: all five of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1514#issuecomment-8272246118).
- **#1514 PR 3** (town windows; closes #1514 once PR 2 also merges), as `3-s` (waits on nothing) and `3` (after `3-s`). Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1514#issuecomment-8275687607).
- **#1522 PR 4** (Allegro video driver & final driver retirements; closes #1522; waits on #1769 / PR 3 in flight). Unread corrections: all four of [Round 2](https://github.com/fetch-laboratories/openttd-rust/issues/1522#issuecomment-8281822234).

Each needs its plan (all wait on an in-flight predecessor or last window/driver wave):
- **#1512 PR 5** (orders; closes #1512) after PR 4 (#1762). **#1515 PR 4** (company view, finances; closes #1515) after PR 3 (#1766).
- **End-of-phase C++ cleanup:** **#1501 PR 3**, **#1502** (7 pool shells left, `LinkGraphJob` already done), and **#1448 PRs 2–4** (wait on the last C++ window/driver readers).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network itself is Rust; its windows are #1519.
- **#736 test evidence:** a fixture retires along the way whenever a Rust test or scenario observes the same behaviour ([delete freely](porting.md#evidence)). All remaining C++ console adapters, `COMMAND_SOURCE`, `src/tests/` and `Catch2` (`28,912` code lines at merge 540) retire in phase 6 ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578#issuecomment-8262160505)) as its Squirrel-independent track.

## Latest steering actions

Steering 50 (after merge 520, `392eaef923`, 2026-12-31); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Five fathom cases launched (user lifted the 1–2 cap):** `#1661` Round 2 (CI waits & paid Windows spend — `src/CMakeLists.txt` build-rule trigger, free Windows `native`, powerset critical path, pure-Python scenario class + `elrail` images), `#1442` Round 3 (real ports `11/25 = 44%` 2+ base merges, 515 parked min on root's merge order, 8 clean follow-up merges, `*-s` collisions, `gui_api.rs`), `#1727` (build-slot contention `8.6%` / 935 min: `simulate` no-op locks `60.9%` + stocktake profile pile-ups `49%`), `#1728` (housekeeping `PR_LIST_LIMIT` broken at 1,075 PRs, 44 stuck worktrees / `28.5 GiB`, 5 lost stocktake `callgrind.out` baselines), `#1729` (review-round exhaustion: `85%` of ports hitting 3 rounds, `36%` re-check failure, `54%` `enqueue --override`).
- **Fathom cases watching / closed:** `#1705` (`0` failures in 13/60 merges) and `#1710` (`0` failures in 4/60 merges) stay open; `#1441` closed (reopen if a non-Claude close or PR containing `f21713c860` loses work).
- **Direct rule updates:** ready-queue refill raised `2 → 4` reviewed plans (`docs/team.md`); stocktake copies `callgrind.out` to `.local/stocktake-N/` before deleting its worktree (`docs/root-workflow.md`); rule corpus pruned `−748` words (`44,487` W).
- **Standing user decisions:** `simulate --threaded` is not a deep check (2026-12-31, [deep checks](deep-checks.md#policy)); ADR 0002 save scope is OpenTTD 14.x and 15.x (2026-12-30, pre-14.x Rust loader deletion queued post-rewrite in `#1662`); Squirrel is dropped last in phase 6 and its replacement waits until after the rewrite (2026-12-31, [ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)).

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1040, #1126, #1041, #1042, #1043; #1039 closed by #1752; all checked against coverage on 2027-01-01, #1734), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #1755 (tools batch after merge 540, in flight as #1770), #1768 (next tools batch after merge 552).
- **Phase 5's open owners:** #1510, #1512, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1501, #1502 and #1522 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1727, #1729, #1728, #1705, #1710), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment (`6841013328`) and GitHub.

| Item | State | Next action |
| --- | --- | --- |
| Cadences | Platform passed at 551 ([53151693236](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53151693236)); housekeeping done at 551 (66.0G removed, 3.1T free); stocktake done at 552 (`.local/stocktake-552/`) | Housekeeping at 556, platform & housekeeping at 561, stocktake at 564 |
| Tools batch (holds no port slot) | [#1755](https://github.com/fetch-laboratories/openttd-rust/issues/1755) in flight (#1770); next batch collecting on [#1768](https://github.com/fetch-laboratories/openttd-rust/issues/1768) | Pick #1768 items at merge-564 stocktake |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-552/`, `.local/stocktake-540/`, `.local/stocktake-528/`, `.local/stocktake-516/`, `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Coverage of 2027-01-01, which `coverage.py --show` reads: `.local/coverage/20270101T002710.162137Z/`.
- Steering evidence: `.local/steering-48/`, `.local/steering-49/`, `.local/steering-50/`.
