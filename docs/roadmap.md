# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 481 (`eca5298b4a`, #1677). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 481 |
| --- | ---: |
| Original C++ remaining / retired | 113,405 / 170,950 (60.12%) |
| Fork source glue (incl. generated records) | 20,268 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,735 / 1,789 |
| Measured fork C++ series | 148,197 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 148,836 |
| Rust `.rs` code / oracle text | 413,064 / 36,877 |
| Tooling code lines | 138,520 |
| Exports / callback slots | 2,078 / 490 |

- **Pace, merges 470–481:** 12 merges in 6.4 running hours, five of them ports; about 690 original lines an hour. A merge-queue run takes a median of about 16 minutes, and `Rust checks` ends last in most.
- **Closed cleanup inventories (m481; m469 in brackets):** 240 (233) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 60 (60) bare-integer sites outside export shims and 314 (317) in them, 10 (10) export-only >7-param functions (`migration/clippy-debt.json`: 1,168 rows / 3,156 diagnostics; `migration/ruff-debt.json`: 106 rows / 2,101 summed size). The rule corpus is 3,398 lines / 44,480 words.
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 481 (`eca5298b4a`), six of six scenarios equal. Since merge 469 candidate Ir fell by 0.48% to 0.66% in every scenario. Nothing is near its band (all six sit 5.1% to 9.8% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 481 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,503,278,730 | −5.05% | 1.105 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,197,239,016 | −9.75% | 1.019 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,357,102,751 | −9.36% | 1.019 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,920,210,450 | −7.19% | 1.088 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,435,721,750 | −7.57% | 1.054 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,703,373,738 | −9.34% | 1.038 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 481) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 1,514 | 1,213 | Phase 5: window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,359 | 931 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
| Save/load | 13,388 | 93 | 67 | The faces left by #1406, with their last C++ callers |
| Script API | 14,908 | 6,926 | 1,492 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 5,525 | 780 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 813 | 314 | GUI and its resolvers in phase 5 (#1518) |
| Support | 21,617 | 5,701 | 1,119 | Phase 5 platform and GUI callers |
| Graphics and viewport | 10,985 | 668 | 366 | Phase 5 drivers (#1522) |
| Data tables | 17,295 | 2,804 | 47 | #1448 in phase 5 |
| GUI | 52,179 | 38,365 | 1,677 | Phase 5 (#1508–#1519) |
| Platform | 11,941 | 6,431 | 119 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,279 | 1,355 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,788 | Each side's owner; final exit |
| **Source total** | **284,355** | **113,405** | **20,268** | **133,673 compiled (+14,524 tools/ABI + 639 `COMMAND_SOURCE` = 148,836)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 93 PRs (47 port PRs merged at merge 488, incl. phase 2 & 4 leaves, +7 standalone scenario PRs). Closed: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`. Under way, with their merged PRs: `#1501 PRs 1–2`, `#1448 PR 1`, `#730 PRs 1–4c`, `#1508 PRs 1a–1b`, `#1509 PR 1`, `#1511 PRs 1 and 2a`, `#1512 PR 1`, `#1513 PRs 1a–2`, `#1515 PR 1`, `#1521 PR 1`, `#1523 PRs 1–3` | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its exit holds, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1513 PR 4** (airport and dock toolbars), as 4-s, its scenarios (500–700, waits on nothing), and 4 (3,900–4,400), after 4-s and #1671. The last of PRs 2, 3 and 4 closes the issue.
- **#1512 PR 2** (autoreplace window; 2,500–2,800; waits on nothing). Unread corrections: Ctrl+click on the left list; the trace of the deletion test in `vehicle/lifecycle/tests.rs`; the fixture in `fleet/transactions/tests.rs`; the save of its first scenario; `EngineRenewList` stays in C++; the editor's road list has no export.
- **#1509 PR 2**, as its scenarios (about 350, waits on nothing; first check whether the title screen's frames compare at all) and the port (about 4,500), after the scenarios and #1671. Unread corrections: all six of its [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1509#issuecomment-8233295014).

Each needs its plan (scenarios can be written any time; list builders need not wait for other owners, #1513):
- **#1511 PR 2b** (group window; 4,000–4,600; cheaper after #1671), then **PRs 3–4**; PR 3 no longer ports `vehicle_clicked`.
- **#1515 PRs 2** (league, goals, story book) **and 3** (livery, manager face); PR 4 after 3.
- **#1521 PR 2b** (`win32_m.cpp`, `dmusic.cpp`; ~4,000) after 2a; **#1512 PRs 3–5**; **#1508 PR 3** (text files, help); **#1514 PR 3**.
- **First PRs of #1510, #1514, #1516–#1519 and #1522** (from `openttd-gui`, #1595, per #1507's table).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). The network ends with #730 PR 5 and #668, both under way.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 49 (after merge 469, `c27484351a` / `a0b043307c`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Fathom cases to check:** `#1661` (CI waits; its fix is #1664, but #1669 raised the feature powerset from 17 pairs to 60, about five minutes more for each run, until #1686 cut it to 18 with a limit; the step took 226 s in that merge group), `#1441` (close-time handoffs; #1668) and `#1442` (between its bars at `9/35`; re-check after the next ~30 concurrent ports).
- **ADR 0002 save scope settled (user decision, 2026-12-30):** OpenTTD 14.x and 15.x saves stay in scope; pre-14.x (TTO/TTD/TTDPatch and OpenTTD 0.6–13.x) is out of scope, with already-ported Rust legacy loaders queued for post-rewrite deletion in `#1662`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability), #1690 (next tools batch).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1441), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Root runs since merge 469; live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment and GitHub.

| Item | State | Next action |
| --- | --- | --- |
| Cadences | Platform passed at 480 ([52879618081](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52879618081)); housekeeping done at 484; stocktake of 481 is this commit | Housekeeping at 489, platform at 490, stocktake at 493 |
| Merge order | #1671, #1683, each after its base update; #1687 when its reviews accept | Root reads resolutions that come after a last review round |
| Open port work | #1508 PR 2 (#1671), #1513 PR 3 (#1683), #1521 PR 2a (#1687), #668 (its scenario, then its port), #730 PR 5 (closes it) | Start the next port when fewer than four implementers are active |
| Tools batch (holds no port slot) | #1675 is merged (#1686) and closed. Items for the next one collect on [#1690](https://github.com/fetch-laboratories/openttd-rust/issues/1690) | Pick its items at the stocktake of 493 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Steering evidence: `.local/steering-47/`, `.local/steering-48/`, `.local/steering-49/`.
