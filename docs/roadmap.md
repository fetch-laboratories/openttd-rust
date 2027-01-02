# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The fork is at merge 569 (`440eb579c5`, #1794, `#1510 PR 2b`; 20 of 25 Phase 5 owners closed; metrics below are from the merge-564 stocktake at `18eeda336a`). Phase 5 is in its final wave and Phase 6 Track A has begun; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 564 |
| --- | ---: |
| Original C++ remaining / retired | 61,424 / 222,931 (78.40%) |
| Fork source glue (incl. generated records) | 16,238 |
| Tracked `tools/` C++ / ABI non-record C++ | 13,020 / 1,487 |
| Measured fork C++ series | 92,169 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 92,808 |
| Rust `.rs` code / oracle text | 496,248 / 37,260 |
| Tooling code lines | 159,672 |
| Exports / callback slots | 1,678 / 291 |

- **Pace, merges 552–564:** 12 merges in 6.95 running hours (`1.73/h`, 60 m gap; 6.95 h wall), retiring +9,898 original lines (+1,424/h) and −11,062 fork C++ (−1,592/h), including 1 tools PR (#1770), 2 scenario PRs (#1773, #1785), and 9 ownership ports (#1766, #1769, #1764, #1767, #1762, #1772, #1771, #1786, #1784), closing #1755, #1518, #1516, #1519, #1788, #1522, and #1515. `found-by`: 34/45 distinct non-exempt post-report commits carried the trailer (9 `Cleanup`/`Doc` exempt; 11 non-review CI/Clippy/format/post-merge adoption fixes across #1766, #1769, #1764, #1767, #1762, and #1786; raw tool total 34/47 counts #1767's `b17f4d3e38`/`2abf733f46` on #1762 too).
- **Closed cleanup inventories (m564; m552 in brackets):** 283 (274) missing comment lines, 61 (60) bare-integer sites outside export shims and 277 (281) in them, 10 (10) export-only >7-param functions. The rule corpus is 3,388 lines / 44,954 words.
- **Issues (`docs/skills/steer/issues.py`):** `56 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue` (return condition not yet met).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 564 (`18eeda336a`, `.local/stocktake-564/`), seven of seven scenarios equal (six anchored + `draw-padhattan-ridge-1996-giant` at `0.963x` original). All six anchored scenarios sit `5.28%` to `9.66%` below the merge-235 anchors (`+0.17%` to `+0.76%` vs m552; `draw-padhattan-ridge-1996-giant` `+0.04%`) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 564 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,497,353,849 | −5.28% | 1.102 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,220,532,525 | −9.66% | 1.021 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,372,810,044 | −9.29% | 1.019 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,920,753,594 | −7.18% | 1.089 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,450,429,912 | −7.36% | 1.056 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,705,396,147 | −9.33% | 1.038 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. On #275, `get_slope_pixel_z` is at parity (`+0.03%` Opus/Grok); the largest unowned single net cost against the original is `train_loco_handler` (`train.rs:3624`, `+3.17%` P2000 at m469), followed by `road::tick` (`+1.30%..+2.04%`) and `tile_loop_trees` (`+1.96%` TGP).

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 564) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 942 | 1,068 | Phase 5: facades (#1448, #1501); console callers in phase 6 (#1774–#1779 / #736) |
| Simulation storage | 13,724 | 4,946 | 754 | Phase 5: headers and pool shells (#1502), command headers (#1501); script-included headers in phase 6 (#1780–#1781) |
| Save/load | 13,388 | 93 | 62 | Faces left by #1406, with their last C++ callers (#1502, phase 6) |
| Script API | 14,908 | 6,869 | 1,486 | Script declarations, `ai/`/`game/` and VM shims + script windows in phase 6 (#1780) |
| Network | 12,713 | 265 | 211 | Networking and its windows (#1519) are Rust; script-kept headers and adapters in phase 6 (#1778, #1780–#1781) |
| NewGRF | 10,785 | 656 | 224 | NewGRF and debug GUI (#1518) are Rust; console/script-kept headers in phase 6 (#1774–#1776, #1780–#1781) |
| Support | 21,617 | 3,998 | 806 | Phase 5 final GUI callers (#1448, #1510, #1512, #1514, #1517); script/console-kept headers in phase 6 (#1777, #1780–#1781) |
| Graphics and viewport | 10,985 | 540 | 279 | Drivers (#1522) are Rust; window headers in phase 5 (#1448) and phase 6 (#1777, #1781) |
| Data tables | 17,295 | 704 | 0 | Phase 5 (#1448) and phase 6 (#1780–#1781) |
| GUI | 52,179 | 8,938 | 725 | Phase 5 final windows (#1510, #1512, #1514, #1517); `src/widgets/*.h` (393) and `window_type.h` (156) in phase 6 (#1781) |
| Platform | 11,941 | 34 | 21 | All drivers are Rust (#1522 closed); `main`/`WinMain` exception frame in phase 6 (#1782) |
| Vendored | 55,148 | 32,323 | 0 | `fmt` (12,020, #1781) and `catch2` (11,529, #1783) with their last C++ user in phase 6; Squirrel (8,774, #1780) in phase 6 ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |
| Upstream tests & fork test glue | 2,248 | 1,116 | 1,150 | Phase 6 (#1779, #1781, #1783 / #736); Catch2 retires with the last C++ test |
| Boundary layer | 0 | 0 | 9,452 | Each side's owner in phase 5; Track A adapters (#1774–#1779) and final exit in phase 6 (#1780–#1783) |
| **Source total** | **284,355** | **61,424** | **16,238** | **77,662 compiled (+14,507 tools/ABI + 639 `COMMAND_SOURCE` = 92,808; plus build-generated non-ABI C++)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners (20 closed at m569: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`, `#1509`, `#1523`, `#1521`, `#1511`, `#1518`, `#1516`, `#1519`, `#1522`, `#1515`, `#1512`, `#1510`). 5 open: 2 final window owners (`#1514 PRs 2–3` in PRs `#1792`/`#1795`; `#1517 PR 3` ready in queue) and 3 end-of-phase C++ cleanup owners (`#1501 PR 3`, `#1502`, `#1448 PRs 2–4`) | Per [planning](planning.md#goal-and-phases) | **Current (final wave)** |
| 2 | Phase 6: `#736` evidence, Squirrel & final retirement ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)) | Planned in full at `1194bc10c3` as 10 sub-issues (`#1774`–`#1783`): Track A (`#736` evidence, `#1774`–`#1779`; `#1775 PR 1` in draft PR `#1796`) and Track B (Squirrel last per [ADR 0006](adr/0006-bundled-libraries-and-squirrel.md) -> zero C++: `#1780` -> `#1781` -> `#1782` -> `#1783`) | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | **Planned; Track A started** |

*(Phase 2 [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368; phase 4 [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430. `COMMAND_SOURCE` (639 lines in `tools/simulation/stations.py`) retires in `#1775 PR 1`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; Phase 5 takes priority over Phase 6 whenever ready (five reviewed plans wait on nothing right now; open PRs `#1792`, `#1795`, and `#1796` are tracked on GitHub and in the handoff table below):
- **#1517 PR 3** (`src/fios_gui.cpp`, save/load windows; closes `#1517`; waits on nothing since `#1787` merged). Unread corrections: all three of [Round 2](https://github.com/fetch-laboratories/openttd-rust/issues/1517#issuecomment-8284869771).
- **#1774 PR 1** (Phase 6 Track A: `towns`, `objectives` and `signs` C++ console adapters; waits on nothing). Unread corrections: Round 1 findings ([comment #8289154271](https://github.com/fetch-laboratories/openttd-rust/issues/1774#issuecomment-8289154271)).
- **#1776 PR 1** (Phase 6 Track A: `engines` C++ console adapters; waits on nothing). Unread corrections: Round 2 findings ([comment #8291867698](https://github.com/fetch-laboratories/openttd-rust/issues/1776#issuecomment-8291867698)).
- **#1777 PR 1a** (Phase 6 Track A: `fonts`, `text-layout` and `sprite-cache` C++ console adapters; waits on nothing; touches `.github/workflows/ci-linux.yml` -> needs reviewed bootstrap Full). Unread corrections: Round 2 findings ([comment #8292692355](https://github.com/fetch-laboratories/openttd-rust/issues/1777#issuecomment-8292692355)).
- **#1778 PR 1** (Phase 6 Track A: `content-protocol` and `coordinator-protocol` with `rust/openttd-net-preload`; waits on nothing). Unread corrections: Round 2 findings ([comment #8293744725](https://github.com/fetch-laboratories/openttd-rust/issues/1778#issuecomment-8293744725)).

Each needs its plan (Phase 5 cleanup waits on the last C++ window readers):
- **Phase 5 end-of-phase C++ cleanup:** **#1501 PR 3**, **#1502** (7 pool shells left, `LinkGraphJob` already done), and **#1448 PRs 2–4**.
- **Phase 6 Track A remaining:** **#1779** (ready to plan), plus PR 2+ continuations of `#1774`, `#1775`, `#1776`, `#1777`, and `#1778`.
- **Phase 6 Track B (after Phase 5 exits and Track A clears prerequisites):** **#1780** -> **#1781** -> **#1782** -> **#1783**.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5), [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) (phase 6, sub-issues `#1774`–`#1783`). Place Phase 6 residue on the specific open sub-issue (`#1774`–`#1783`), never the `#1578` tracker.
- **#736 test evidence:** a fixture retires along the way whenever a Rust test or scenario observes the same behaviour ([delete freely](porting.md#evidence)). All remaining C++ console adapters, `COMMAND_SOURCE`, `src/tests/` and `Catch2` retire across Phase 6 Track A (`#1774`–`#1779`) and `#1783` (which closes `#736`).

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
- **Speed, CI & host:** #275 (speed), #1791 (next tools batch after merge 564; #1768 closed by #1793).
- **Phase 5's open owners:** #1514 and #1517 (final window wave); #1448, #1501 and #1502 (end-of-phase C++ cleanup, [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Phase 6's open owners:** [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) (Track A: #1774, #1775, #1776, #1777, #1778, #1779; Track B: #1780, #1781, #1782, #1783).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1727, #1729, #1728, #1705, #1710), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Paused at the user's request

Live state is on [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment (`6841013328`) and GitHub; merge queue is empty and 0 GitHub Actions runs are active or queued on `440eb579c5` (Merge 569; push Quick, CI - Build and Migration baseline validation all green; 0 rollbacks).

| Item | State | Next action |
| --- | --- | --- |
| PR [#1792](https://github.com/fetch-laboratories/openttd-rust/pull/1792) (`#1514 PR 2`, ready) | Origin `ab4a683182` (Quick green, `native` green at `bdd0115e23`, `recheck-2` accepted at `0a8369eb88`); local clean unpushed base merge `4d538b2179` in `t3-671c4936-3725a946185b2f7b` (`preflight.py` running on slot 2); 0 active CI runs | Verify `preflight.py` stamp on `4d538b2179`, push, wait for Quick, and enqueue ahead of `#1795` (recheck accepted first) |
| PR [#1795](https://github.com/fetch-laboratories/openttd-rust/pull/1795) (`#1514 PR 3`, ready) | Origin `79c9e43b6b` (no Quick/`native`, `recheck` accepted at `9ca34d8f66`); local clean unpushed base merge `8887247480` in `t3-41eea34f-c183b982bef4f4cf` (`preflight.py` running on slot 1; `4ac1040e8c` and `8887247480` need base-update review); 0 active CI runs | After `#1792` queues/lands, merge base, run `preflight.py`, push, run base-update review + CI `native` + Quick, then enqueue (closes `#1514` once `#1792` lands) |
| PR [#1796](https://github.com/fetch-laboratories/openttd-rust/pull/1796) (`#1775 PR 1`, draft) | Origin `8d60b14748` (Quick skipped; Stage-1 findings open on origin); local clean unpushed head `4a223d31cb` in `t3-b002db4c-cc7186940b807903` (remediated all Stage-1 findings in `e23aa1adff` + merged `440eb579c5`); 0 running local jobs, 0 active CI runs | Refresh clippy/ruff debt & `platform-clippy.py`, update PR body sizing/stays, rebuild & verify (`migration.py verify` + 6 scenarios + `preflight.py`), push, run Stage-2 re-check, mark ready, run `native` + Quick CI, enqueue (keeps `#1775` open) |
| Cadences | Platform passed at 561 ([53201713485](https://github.com/fetch-laboratories/openttd-rust/actions/runs/53201713485), `8/10`); housekeeping done at 566 (`159.7G` removed, `3.1T` free); stocktake done at 564 (`.local/stocktake-564/`, `5/12`) | Platform cadence & housekeeping at merge 571, stocktake at merge 576 |
| Tools batch (holds no port slot) | [#1768](https://github.com/fetch-laboratories/openttd-rust/issues/1768) closed by `#1793`; next batch collecting on [#1791](https://github.com/fetch-laboratories/openttd-rust/issues/1791) | Pick `#1791` items at merge-576 stocktake |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-564/`, `.local/stocktake-552/`, `.local/stocktake-540/`, `.local/stocktake-528/`, `.local/stocktake-516/`, `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Coverage of 2027-01-01, which `coverage.py --show` reads: `.local/coverage/20270101T002710.162137Z/`.
- Steering evidence: `.local/steering-48/`, `.local/steering-49/`, `.local/steering-50/`.
