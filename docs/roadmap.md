# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The fork is at merge 577 (`8a7c9a9bba`, #1796, `#1775 PR 1`; 21 of 25 Phase 5 owners closed, `#1514` closed by `#1795`, `COMMAND_SOURCE` retired). Phase 5 is down to its final window owner (`#1517 PR 3`) plus 3 end-of-phase C++ cleanup owners (`#1501 PR 3`, `#1502`, `#1448 PRs 2–4`), and Phase 6 Track A is underway; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 577 |
| --- | ---: |
| Original C++ remaining / retired | 55,373 / 228,982 (80.53%) |
| Fork source glue (incl. generated records) | 15,493 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,338 / 1,405 |
| Measured fork C++ series | 84,609 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 0 |
| Candidate C++ upper bound | 84,609 |
| Rust `.rs` code / oracle text | 505,605 / 37,260 |
| Tooling code lines | 164,308 |
| Exports / callback slots | 1,569 / 244 |

- **Pace:** Merge-576 stocktake wave (m564 `18eeda336a` → m576 `8d2e083a53`): 12 merges (`#1790`, `#1793`, `#1787`, `#1789`, `#1794`, `#1801`–`#1805`, `#1792`, `#1795`; 6 ports/scenarios, 5 fathom PRs, 1 tools batch) in 7.53 gap-60 running hours / 8 distinct UTC hours (`1.59` merges/g60-h), retiring `+5,778` original C++ (`+767`/g60-h), `−6,263` compiled C++ and `−6,286` measured fork C++ (`−835`/g60-h); `found-by` `17/20` non-exempt post-report commits (`10/10` after `#1787`; `4` exempt `Cleanup`/`Doc`). Through m577 (`+1` merge `#1796`): `228,982` original retired (`80.53%`), compiled C++ `70,866` (`24.92%`), `0` embedded C++.
- **Closed cleanup inventories (m577; m564 in brackets):** 284 (283) missing comment lines, 61 (61) bare-integer sites outside export shims and 247 (277) in them, 9 (10) export-only >7-param functions. The rule corpus is 3,389 lines / 45,014 words.
- **Issues (`docs/skills/steer/issues.py`):** `55 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue` (exclusions re-checked at m576 stocktake: return condition not yet met).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 576 (`8d2e083a53`, `.local/stocktake-576/`), seven of seven scenarios equal (six anchored + `draw-padhattan-ridge-1996-giant` at `0.963x` original, `2,068,957,335` Ir, `−3.92%` vs m235, `+0.00%` vs m564). All six anchored scenarios dropped `0.87%` to `1.84%` vs m564 and sit `6.36%` to `11.07%` below the merge-235 anchors (Opus & Grok at `1.005x` original); no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 576 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,468,796,410 | −6.36% | 1.090 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 21,874,042,721 | −11.07% | 1.005 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,063,547,467 | −10.61% | 1.005 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,848,551,668 | −8.89% | 1.069 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,357,923,080 | −8.69% | 1.041 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,603,616,429 | −10.11% | 1.029 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. On #275 (m564 attribution; m576 improved every play/generation scenario with zero regressions), the largest unowned net costs against the original are `train_loco_handler` (`train.rs:3628`), `road::tick`+effect+scheduler (`road.rs:3628`), `tile_loop_trees` (`trees.rs:1218`), `on_tick_industry`, and `animate_animated_tiles`.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 577) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 753 | 922 | Phase 5: facades (#1448, #1501); console callers in phase 6 (#1774–#1779 / #736) |
| Simulation storage | 13,724 | 4,710 | 692 | Phase 5: headers and pool shells (#1502), command headers (#1501); script-included headers in phase 6 (#1780–#1781) |
| Save/load | 13,388 | 93 | 62 | Faces left by #1406, with their last C++ callers (#1502, phase 6) |
| Script API | 14,908 | 6,869 | 1,487 | Script declarations, `ai/`/`game/` and VM shims + script windows in phase 6 (#1780) |
| Network | 12,713 | 265 | 213 | Networking and its windows (#1519) are Rust; script-kept headers and adapters in phase 6 (#1778, #1780–#1781) |
| NewGRF | 10,785 | 656 | 222 | NewGRF and debug GUI (#1518) are Rust; console/script-kept headers in phase 6 (#1774–#1776, #1780–#1781) |
| Support | 21,617 | 3,639 | 781 | Phase 5 final GUI callers (#1448, #1517); script/console-kept headers in phase 6 (#1777, #1780–#1781) |
| Graphics and viewport | 10,985 | 527 | 277 | Drivers (#1522) are Rust; window headers in phase 5 (#1448) and phase 6 (#1777, #1781) |
| Data tables | 17,295 | 704 | 0 | Phase 5 (#1448) and phase 6 (#1780–#1781) |
| GUI | 52,179 | 3,686 | 569 | Phase 5 final window (#1517); `src/widgets/*.h` (393) and `window_type.h` (156) in phase 6 (#1781) |
| Platform | 11,941 | 32 | 19 | All drivers are Rust (#1522 closed); `main`/`WinMain` exception frame in phase 6 (#1782) |
| Vendored | 55,148 | 32,323 | 0 | `fmt` (12,020, #1781) and `catch2` (11,529, #1783) with their last C++ user in phase 6; Squirrel (8,774, #1780) in phase 6 ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)) |
| Upstream tests & fork test glue | 2,248 | 1,116 | 1,137 | Phase 6 (#1779, #1781, #1783 / #736); Catch2 retires with the last C++ test |
| Boundary layer | 0 | 0 | 9,112 | Each side's owner in phase 5; Track A adapters (#1774–#1779) and final exit in phase 6 (#1780–#1783) |
| **Source total** | **284,355** | **55,373** | **15,493** | **70,866 compiled (+13,743 tools/ABI + 0 `COMMAND_SOURCE` = 84,609; plus build-generated non-ABI C++)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners (21 closed at m577: `#1506`, `#1520`, `#1507`, `#1199`, `#1447`, `#730`, `#668`, `#1513`, `#1508`, `#1509`, `#1523`, `#1521`, `#1511`, `#1518`, `#1516`, `#1519`, `#1522`, `#1515`, `#1512`, `#1510`, `#1514`). 4 open: final window owner (`#1517 PR 3`, dispatched) and 3 end-of-phase C++ cleanup owners (`#1501 PR 3`, `#1502`, `#1448 PRs 2–4`) | Per [planning](planning.md#goal-and-phases) | **Current (final wave)** |
| 2 | Phase 6: `#736` evidence, Squirrel & final retirement ([#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578)) | Planned in full as 10 sub-issues (`#1774`–`#1783`): Track A (`#736` evidence, `#1774`–`#1779`; `#1775 PR 1` merged in `#1796`, retiring `COMMAND_SOURCE`; `#1777 PR 1a`, `#1778 PR 1`, `#1779 PR 1` dispatched) and Track B (Squirrel last per [ADR 0006](adr/0006-bundled-libraries-and-squirrel.md) -> zero C++: `#1780` -> `#1781` -> `#1782` -> `#1783`) | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | **Planned; Track A in progress** |

*(Phase 2 [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368; phase 4 [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; `COMMAND_SOURCE` retired at merge 577 in `#1796`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Unread plan corrections:** no reviewer has read the last plan corrections below, so name them to each PR's behaviour reviewer.

Planned and reviewed; Phase 5 takes priority over Phase 6 whenever ready (each Track A implementer must verify `migration.py build`/`verify` before draft push, fail-first/mutate retired adapter checks, grep deleted adapter symbols for cascade orphans, and refresh debt JSONs after base merges):
- **#1501 PR 3a** (Phase 5 exit: runtime command traits in Rust, `CcPlaceSign`, `ResetObjectToPlace`/`tilehighlight_func.h`, `OpenTTDSignServices`, `OpenTTDDepotServices`, `SendNet`, `CommandFlagsToDCFlags`; **dispatch immediately after `#1517 PR 3` lands**). Unread corrections: post-Round-1 in-place fixes for [Round 1](https://github.com/fetch-laboratories/openttd-rust/issues/1501#issuecomment-8300738923).
- **#1502 PR 1** (Phase 5 exit: retire `EngineRenew`, `OrderList`, and `Company` C++ pool shells into Rust `RecordPool`s; **dispatch after `#1517 PR 3` lands**, disjoint from `#1501 PR 3a`). Unread corrections: post-Round-1 in-place fixes ([Round 1](https://github.com/fetch-laboratories/openttd-rust/issues/1502#issuecomment-8300774020), [log](https://github.com/fetch-laboratories/openttd-rust/issues/1502#issuecomment-8300815659)).
- **#1774 PR 1** (Phase 6 Track A: `towns`, `objectives` and `signs` C++ console adapters; **dispatch after `#1806` lands** to capture `#1779 PR 1`'s remaining `SpiralTileSequence`/`spiral.rs` exports with zero conflict, plus newly freed `#1795`/`#1796` sole callers). Unread corrections: [Round 1](https://github.com/fetch-laboratories/openttd-rust/issues/1774#issuecomment-8289154271) + [S51 refresh](https://github.com/fetch-laboratories/openttd-rust/issues/1774#issuecomment-8296065212) + [`#1779` spiral handoff](https://github.com/fetch-laboratories/openttd-rust/issues/1774#issuecomment-8299100751).
- **#1776 PR 1** (Phase 6 Track A: `engines` C++ console adapters; **dispatch after `#1517 PR 3` lands** — avoids `engine.{cpp,rs,func.h,ffi.h}` overlap; captures newly freed `#1784`/`#1792` sole callers). Unread corrections: [Round 2](https://github.com/fetch-laboratories/openttd-rust/issues/1776#issuecomment-8291867698) + [S51 refresh](https://github.com/fetch-laboratories/openttd-rust/issues/1776#issuecomment-8296065470).

Planning in progress / remaining to plan:
- **Phase 5 end-of-phase C++ cleanup:** **#1448 PR 2** (planning), **#1501 PR 3b** (after PR 3a), **#1502 PRs 2–3** (after PR 1).
- **Phase 6 Track A remaining:** **#1775 PR 2** (planning), plus PR 2+ continuations of `#1774`, `#1775`, `#1776`, `#1777`, `#1778`, and `#1779`.
- **Phase 6 Track B (after Phase 5 exits and Track A clears prerequisites):** **#1780** -> **#1781** -> **#1782** -> **#1783**.

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5), [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) (phase 6, sub-issues `#1774`–`#1783`). Place Phase 6 residue on the specific open sub-issue (`#1774`–`#1783`), never the `#1578` tracker.
- **#736 test evidence:** a fixture retires along the way whenever a Rust test or scenario observes the same behaviour ([delete freely](porting.md#evidence)). All remaining C++ console adapters, `src/tests/` and `Catch2` retire across Phase 6 Track A (`#1774`–`#1779`) and `#1783` (which closes `#736`).

## Latest steering actions

Steering 51 (after merge 569, `440eb579c5`, 2027-01-02); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Five fathom cases launched (on `gemini-4-neon`, per user constraint; user lifted the 1–2 cap):** `#1729` Round 2 (`#1803` merged; first re-check failed on `13/24 = 54.2%` post-`a6c4b03a98` Neon ports / `12/23 = 52.2%` real, crossing `>=50%` bar; Stage-1 `1.58/1k`, `0/46` clean), `#1798` (`#1802` merged; local preflight active share doubled `10.0% → 18.3%`), `#1442` Round 4 (`#1804` merged; 2+ base merges crossed `>=40%` at `15/23 = 65.2%`), `#1799` (`#1805` merged; plan-review churn `0/36` accepted; first post-`#1805` plan `#1779` accepted Round 1 with `0` Majors), and `#1800` (`#1801` merged; `.agents/hooks.json` Antigravity guards).
- **Fathom cases closed / watching:** closed `#1661` (`CI native` `12.2 m` med, powerset last `2.3%`, queue `8.9 m`, spend `$0.355/merge` `−15.5%`), `#1727` (`simulate` waits `60.9% → 23.6%`; `rev.cpp` follow-up on `#1791`), `#1728` (`1` detached/unmerged, `7` `.local/tip-profiles/` + `28/28` stocktake `callgrind.out`, `9/9` active rounds delegated, `0` new worktree leaks), and `#1705` (`0` fails in `62/60` merges). Kept `#1710` open (`0` fails in `53/60` merges). `#1441` and all 6 other closed cases held.
- **Direct rule updates:** fixed `docs/skills/start-development/SKILL.md:39` (`"two"` → `"four"` reviewed plans); added Antigravity background-job/manual-hook bullet to `docs/team.md#background-jobs` (leaving the role table untouched per the user's one-session override); aligned stocktake `callgrind.out` and reference-profile paths in `docs/root-workflow.md:35` and `docs/speed.md:51`; pruned sediment in `docs/implementer-brief.md`, `docs/team.md`, `docs/workflow.md` (`3,389` L / `45,014` W).
- **Standing user decisions:** `simulate --threaded` is not a deep check ([deep checks](deep-checks.md#policy)); ADR 0002 save scope is OpenTTD 14.x and 15.x (pre-14.x Rust loader deletion queued post-rewrite in `#1662`); Squirrel is dropped last in phase 6 and its replacement waits until after the rewrite ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)); post-rewrite monocrate split & polish live in `#1797` (`deferred-improvement`).

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1040, #1126, #1041, #1042, #1043; #1039 closed by #1752; all checked against coverage on 2027-01-01, #1734), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #1791 (Merge-576 tools batch, dispatched), #1807 (next tools batch collecting for merge 588).
- **Phase 5's open owners:** #1517 (final window owner, PR 3 dispatched); #1448, #1501 and #1502 (end-of-phase C++ cleanup, [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Phase 6's open owners:** [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) (Track A: #1774, #1775, #1776, #1777, #1778, #1779; Track B: #1780, #1781, #1782, #1783).
- **Process & maintenance:** #1067 (fathom tracker; open: #1729, #1798, #1442, #1799, #1800, #1710), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #1697) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Retained state for `tools/housekeeping.py`

Remove entries once their owning work closes; live open PRs stay on GitHub and [#3](https://github.com/fetch-laboratories/openttd-rust/issues/3)'s status comment (`6841013328`).
- Speed & stocktake: `.local/stocktake-576/`, `.local/stocktake-564/`, `.local/stocktake-552/`, `.local/stocktake-540/`, `.local/stocktake-528/`, `.local/stocktake-516/`, `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Coverage of 2027-01-01, which `coverage.py --show` reads: `.local/coverage/20270101T002710.162137Z/`.
- Steering evidence: `.local/steering-49/`, `.local/steering-50/`, `.local/steering-51/`.
