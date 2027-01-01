# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The fork is at merge 528 (`33bad6c88c`, #1735; merges 529 #1737 and 530 #1736 landed scenario-only PRs right after). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 528 |
| --- | ---: |
| Original C++ remaining / retired | 81,466 / 202,889 (71.35%) |
| Fork source glue (incl. generated records) | 18,146 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,821 / 1,638 |
| Measured fork C++ series | 114,071 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 114,710 |
| Rust `.rs` code / oracle text | 452,924 / 36,877 |
| Tooling code lines | 148,523 |
| Exports / callback slots | 1,877 / 396 |

- **Pace, merges 516–528:** 12 merges in 11.2 running hours (`1.07/h`, 60 m gap; 12.4 h wall), retiring +5,207 original lines (+466/h) and −5,727 fork C++ (−513/h), including 5 fathom/tools PRs (#1730–#1734) and 3 scenario PRs (#1722, #1723, #1735). `found-by`: 33/38 post-report commits carried the trailer (5 without across #1718, #1733, #1725, #1731, #1734).
- **Closed cleanup inventories (m528; m520 in brackets):** 252 (252) missing comment lines, 60 (60) bare-integer sites outside export shims (one false hit: `midi.rs` track count) and 289 (289) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,388 lines / 44,924 words.
- **Issues (`docs/skills/steer/issues.py`):** `54 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue` (`#513` return condition not yet met).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 528 (`33bad6c88c`, `.local/stocktake-528/`), seven of seven scenarios equal (six anchored + `draw-padhattan-ridge-1996-giant` at `0.983x` original). All six anchored scenarios sit `5.32%` to `9.75%` below the merge-235 anchors (`+0.00%` to `+0.35%` vs m520, well inside compiler layout noise) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 528 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,496,177,687 | −5.32% | 1.102 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,199,441,608 | −9.75% | 1.020 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,359,662,228 | −9.35% | 1.019 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,901,244,437 | −7.64% | 1.083 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,424,116,127 | −7.74% | 1.052 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,668,588,231 | −9.61% | 1.035 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. On #275, `get_slope_pixel_z` is at parity (`+0.03%` Opus/Grok); the largest unowned single net cost against the original is `train_loco_handler` (`train.rs:3624`, `+3.17%` P2000 at m469), followed by `road::tick` (`+1.30%..+2.04%`) and `tile_loop_trees` (`+1.96%` TGP).

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 528) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,082 | 1,122 | Phase 5: facades (#1448, #1501), NewGRF debug resolvers (#1518); console callers in phase 6 (#736) |
| Simulation storage | 13,724 | 5,097 | 835 | Phase 5: headers and pool shells (#1502), command headers (#1501); script-included headers in phase 6 |
| Save/load | 13,388 | 93 | 66 | Faces left by #1406, with their last C++ callers (#1502, phase 6) |
| Script API | 14,908 | 6,877 | 1,488 | GUI (#1518) in phase 5; script declarations, `ai/`/`game/` and VM shims (6,001 orig + 1,488 glue) in phase 6 |
| Network | 12,713 | 2,054 | 395 | Networking is Rust; multiplayer windows (#1519) in phase 5; script-kept headers in phase 6 |
| NewGRF | 10,785 | 674 | 282 | GUI and its resolvers in phase 5 (#1518) |
| Support | 21,617 | 4,462 | 977 | Phase 5 platform and GUI callers (#1448, #1519, #1521–#1522); script/console-kept headers in phase 6 |
| Graphics and viewport | 10,985 | 591 | 336 | Phase 5 drivers (#1522) and window headers (#1448) |
| Data tables | 17,295 | 1,593 | 47 | Phase 5 (#1448, #1516, #1518, #1522) |
| GUI | 52,179 | 21,286 | 1,133 | Phase 5 (#1510–#1519); `src/widgets/*.h` (393) and `window_type.h` (156) in phase 6 |
| Platform | 11,941 | 4,199 | 202 | Phase 5 (#1521–#1522); `main`/`WinMain` exception frame in phase 6 (#1578) |
| Vendored | 55,148 | 32,323 | 0 | `fmt` (12,020) and `catch2` (11,529) with their last C++ user in phase 6; Squirrel (8,774) in phase 6 ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |
| Upstream tests & fork test glue | 2,248 | 1,135 | 1,149 | Phase 6 (#736); Catch2 retires with the last C++ test |
| Boundary layer | 0 | 0 | 10,114 | Each side's owner in phase 5; final exit in phase 6 |
| **Source total** | **284,355** | **81,466** | **18,146** | **99,612 compiled (+14,459 tools/ABI + 639 `COMMAND_SOURCE` = 114,710; plus 14,432 build-generated non-ABI C++)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / ~93 port PRs (65 port PRs + 21 scenario PRs merged at m530; ~22 unstarted/in-flight window/driver PRs + 7 cleanup PRs in `#1501`/`#1502`/`#1448`, ~25–30 running hours). Closed: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`, `#1509`, `#1523`. Merged or under way: `#1501 PRs 1–2`, `#1448 PR 1`, `#1510 PR 1`, `#1511 PRs 1–3`, `#1512 PRs 1–3`, `#1514 PRs 1 and 4`, `#1515 PRs 1–2`, `#1516 PR 1a`, `#1517 PR 1a`, `#1518 PR 1-s`, `#1519 PRs 1–2s`, `#1521 PRs 1–2b`, `#1522 PRs 1–2a`; not yet started: `#1502` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: `#736` evidence, Squirrel & final retirement ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)) | ~55–65k C++ lines in two tracks: (a) Squirrel-independent `#736` evidence (`12,814` `tools/` C++ + `639` `COMMAND_SOURCE` + `2,297` `src/tests/` + `11,529` `catch2` + `1,644` ABI checks = `28,923`); (b) Squirrel (`8,774`), script/`ai/`/`game/` (`7,489`), `src/widgets/` (`393`), `fmt` (`12,020`), script-kept headers, `main`/`WinMain`, `ottdres.rc.in` and final boundary + `14,432` build-generated C++ | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578); Squirrel is dropped last ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |

*(Phase 2 [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368; phase 4 [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430. `COMMAND_SOURCE` (639 lines in `tools/simulation/stations.py`) retires with `#736` in phase 6.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise (five wait on nothing right now: #1518 PR 1, #1515 PR 3-s, #1514 PR 2-s, #1512 PR 4-s, #1511 PR 4-s; live in-flight PRs for #1522 PR 2a, #1510 PR 1, #1517 PR 1a, #1519 PR 2-s, #1521 PR 2b and #1719 are tracked on GitHub):
- **#1518 PR 1** (`newgrf_gui.cpp`, 5,300; PR 1-s merged as #1736; best right after #1738 / #1517 PR 1a lands `DrawDropDownButton`). Unread corrections: all three of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1518#issuecomment-8266407659).
- **#1522 PR 2b** (SDL drivers, draw tick, game thread; 3,600; waits on #1522 PR 2a in flight). Unread corrections: decisions 4, 7 and 12 of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1522#issuecomment-8254329718) plus Steering 50's [decision-6 correction](https://github.com/fetch-laboratories/openttd-rust/issues/1522#issuecomment-8263156815) (run the game-thread error slot before `state_frame_end`). `simulate --threaded` runs before and after 2b.
- **#1517 PR 1b** (game options with settings tree, 6,500; takes tail of `ReadLanguagePack` from #1448 PR 4; waits on #1738 / 1a and best after #1522 PR 2a). Unread corrections: all five of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1517#issuecomment-8266423645).
- **#1519 PR 2** (client list, chat; 3,300; waits on #1739 / 2-s). Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1519#issuecomment-8257999079). Of it and #1510 PR 1, the second to land deletes `OpenTTDNewsServices`.
- **#1515 PR 3** (livery and manager face windows), as 3-s (waits on nothing) and 3 (after 3-s). Unread corrections: no rows in `kept-fixture-exports.txt`, and the three functions stay; one parent group with a colour of its own, and the competitor's livery view by switching company while the window is open; `FaceVar::GetSprite` with its assertion and `ASPECT_TOGGLE_SIZE`; drop `DrawArrowButtons` (already ported in `#1724`, [Steering 50 correction](https://github.com/fetch-laboratories/openttd-rust/issues/1515#issuecomment-8263157158)).
- **#1514 PR 2** (industry chain and subsidies), as 2-s (six scenarios, waits on nothing) and 2 (after 2-s). Unread corrections: all five of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1514#issuecomment-8272246118).
- **#1512 PR 4** (timetable window and `DrawOrderString`), as 4-s (waits on nothing) and 4 (after 4-s). Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1512#issuecomment-8272313367).
- **#1511 PR 4** (depot window; closes #1511), as 4-s (three `gui-depot-*` scenarios, ~350–450, waits on nothing) and 4 (~3,750–4,050, after 4-s). Unread corrections: all four of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1511#issuecomment-8272371082).

Each needs its plan (most wait on nothing; scenarios can be written any time; list builders need not wait for other owners, #1513):
- **Being planned now:** **#1516 PR 2** (link graph) and **#1039** (ten gaps in random draws; scenarios only, one PR).
- **Later PRs of #1510, #1517 and #1518**, after each one's PR 1 (#1518 ends with PR 2: the `script`/`ai`/`game` windows, ~1,436 lines, are not ported and wait on #1578).
- **#1512 PR 5** (orders) after PR 4. **#1514 PR 3** (towns; any time). **#1515 PR 4** (company view, finances) after PR 3.
- **#1516 PRs 1b** (coverage texts, join window; any time) and **3** (small map) after PR 2. **#1519 PR 3** (content, bootstrap, survey; 4,400; any time).
- **#1522 PRs 3–4** (Windows, Allegro) after PR 2b/2a.
- **End-of-phase C++ cleanup:** **#1501 PR 3**, **#1502** (7 pool shells left, `LinkGraphJob` already done), and **#1448 PRs 2–4** (wait on the last C++ window/driver readers).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network itself is Rust; its windows are #1519.
- **#736 test evidence:** a fixture retires along the way whenever a Rust test or scenario observes the same behaviour ([delete freely](porting.md#evidence)). All remaining C++ console adapters, `COMMAND_SOURCE`, `src/tests/` and `Catch2` (`28,923` code lines at merge 520) retire in phase 6 ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578#issuecomment-8262160505)) as its Squirrel-independent track.

## Latest steering actions

Steering 50 (after merge 520, `392eaef923`, 2026-12-31); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Five fathom cases launched (user lifted the 1–2 cap):** `#1661` Round 2 (CI waits & paid Windows spend — `src/CMakeLists.txt` build-rule trigger, free Windows `native`, powerset critical path, pure-Python scenario class + `elrail` images), `#1442` Round 3 (real ports `11/25 = 44%` 2+ base merges, 515 parked min on root's merge order, 8 clean follow-up merges, `*-s` collisions, `gui_api.rs`), `#1727` (build-slot contention `8.6%` / 935 min: `simulate` no-op locks `60.9%` + stocktake profile pile-ups `49%`), `#1728` (housekeeping `PR_LIST_LIMIT` broken at 1,075 PRs, 44 stuck worktrees / `28.5 GiB`, 5 lost stocktake `callgrind.out` baselines), `#1729` (review-round exhaustion: `85%` of ports hitting 3 rounds, `36%` re-check failure, `54%` `enqueue --override`).
- **Fathom cases watching / closed:** `#1705` (`0` failures in 13/60 merges) and `#1710` (`0` failures in 4/60 merges) stay open; `#1441` closed (reopen if a non-Claude close or PR containing `f21713c860` loses work).
- **Direct rule updates:** ready-queue refill raised `2 → 4` reviewed plans (`docs/team.md`); stocktake copies `callgrind.out` to `.local/stocktake-N/` before deleting its worktree (`docs/root-workflow.md`); rule corpus pruned `−748` words (`44,487` W).
- **Standing user decisions:** `simulate --threaded` is not a deep check (2026-12-31, [deep checks](deep-checks.md#policy)); ADR 0002 save scope is OpenTTD 14.x and 15.x (2026-12-30, pre-14.x Rust loader deletion queued post-rewrite in `#1662`); Squirrel is dropped last in phase 6 and its replacement waits until after the rewrite (2026-12-31, [ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)).

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043; all checked against coverage on 2027-01-01, #1734), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #1719 (current tools batch, in flight as #1741), #1742 (next tools batch after merge 528).
- **Phase 5's open owners:** #1510, #1511, #1512, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1501, #1502, #1521 and #1522 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1727, #1729, #1728, #1705, #1710), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment (`6841013328`) and GitHub.

| Item | State | Next action |
| --- | --- | --- |
| Cadences | Platform passed at 521 ([53043615054](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53043615054)); session-start housekeeping done at 527; stocktake done at 528 (`.local/stocktake-528/`) | Platform & housekeeping at 531 (next merge), stocktake at 540 |
| Tools batch (holds no port slot) | [#1719](https://github.com/fetch-laboratories/openttd-rust/issues/1719) in flight as #1741; next batch collecting on [#1742](https://github.com/fetch-laboratories/openttd-rust/issues/1742) | Pick #1742 items at merge-540 stocktake |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-528/`, `.local/stocktake-516/`, `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Coverage of 2027-01-01, which `coverage.py --show` reads: `.local/coverage/20270101T002710.162137Z/`.
- Steering evidence: `.local/steering-48/`, `.local/steering-49/`, `.local/steering-50/`.
