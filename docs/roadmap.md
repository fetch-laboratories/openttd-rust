# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 444 (`9907515583`, #1620). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 444 |
| --- | ---: |
| Original C++ remaining / retired | 117,838 / 166,517 (58.56%) |
| Fork source glue (incl. generated records) | 21,001 |
| Tracked `tools/` C++ / ABI non-record C++ | 13,152 / 1,860 |
| Measured fork C++ series | 153,851 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 154,571 |
| Rust `.rs` code / oracle text | 404,925 / 36,849 |
| Tooling code lines | 136,509 |
| Exports / callback slots | 2,118 / 540 |

- **Baselines (m401):** 0 shared-accessor hits, 2 rebound-callee (`RustSubsidyServices`), 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m442; m430 in brackets):** 232 (225) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 60 (60) bare-integer sites outside export shims and 316 (316) in them, 10 (10) export-only >7-param functions (`migration/clippy-debt.json`: 1,168 rows; `migration/ruff-debt.json`: 170 rows / 4,795 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 442 (`ab8175195b`), six of six scenarios equal. Since merge 430 they moved by −0.87% to +0.03%. Nothing is near its band (all six sit 4.2% to 8.3% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 442 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,526,642,157 | −4.17% | 1.114 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,590,330,173 | −8.16% | 1.038 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,732,893,009 | −7.77% | 1.037 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,963,024,945 | −6.18% | 1.099 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,442,484,836 | −7.48% | 1.066 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,835,577,292 | −8.32% | 1.043 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 444) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 2,065 | 1,258 | Phase 5: drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,441 | 957 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
| Save/load | 13,388 | 93 | 68 | The faces left by #1406, with their last C++ callers |
| Script API | 14,908 | 6,926 | 1,492 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 5,982 | 1,075 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 823 | 314 | GUI and drawing resolvers in phase 5 (#1447) |
| Support | 21,617 | 5,783 | 1,121 | Phase 5 platform and GUI callers |
| Graphics and viewport | 10,985 | 680 | 369 | Phase 5 drawing and drivers (#1447, #1522) |
| Data tables | 17,295 | 3,745 | 47 | #1447 and #1448 in phase 5 |
| GUI | 52,179 | 40,465 | 1,716 | Phase 5 (#1508–#1519) |
| Platform | 11,941 | 6,472 | 128 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,436 | 1,473 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,983 | Each side's owner; final exit |
| **Source total** | **284,355** | **117,838** | **21,001** | **138,839 compiled (+15,012 tools/ABI + 720 `COMMAND_SOURCE` = 154,571)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 77 PRs (incl. phase 2 & 4 leaves); `#1506`, `#1520`, `#1501 PRs 1–2`, `#1507` (all nine), `#1447 PRs 1–3b and 7`, `#1448 PR 1`, `#730 PRs 1–3`, `#1521 PR 1`, `#1523 PRs 1 and 2` merged | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48 after `#1533`'s memory check passed and Audit E verified zero pool/map fields behind native services; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its recount placed the files without an owner, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

No reviewer has read the last corrections of the plans below: name them to the PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1447 PR 4a** (road tiles; #1612) has merged. **PR 4b** (bridges, tunnels; #1621) has merged. **PR 6a** (houses; 4,900 to 5,300, of which about 3,550 a converted table; #1622) has merged. **PR 5** (stations; 4,400 to 5,000) is startable. No reviewer has read the corrections to its five Major findings, which its Base section lists. **PR 6b** (industries, objects) is startable beside PR 5. No reviewer has read the corrections to its plan: `SPR_TRANSMITTER` stays in C++, the foundation test, `get_company_hq_size`, the purchase group of the test objects. The later of 5 and 6b deletes `_tile_type_procs` and closes the issue, whose body is again near GitHub's limit.
- **#730 PR 4b** (game sockets, listener; #1623) has merged. Startable side by side: #1199, #668, and **PR 4c** (outlined; 3,800 to 4,500), which needs its plan. PR 5 takes the 19 console commands and four hooks left of #1399 (closed); it waits on 4c, its content part on nothing.
- **#1521 PR 2a** (MIDI reader, `dumpsmf`, `null`, `extmidi`, `fluidsynth` and `allegro` music; about 4,900) is startable. No reviewer has read the corrections to decisions 6 to 9 and 14 and the siblings list. **PR 2b** (`win32_m.cpp`, `dmusic.cpp`; about 4,000, outlined only) needs its plan, after 2a and #1598.
- **#1523 PR 3** (`main` and `WinMain`, crash dump, two survey bodies; about 1,750) is startable. Its first commit proves the call from Rust into Breakpad on Linux; if that fails, it stops and root takes the plan's alternatives to the user. No reviewer has read the corrections to its five Major findings.
- **#1508**: PR 1a (drop-down lists, #1610) has merged, which ends every window owner's wait on #1508 PR 1; so has PR 1b (text boxes, console; #1611). The four scenarios of **PR 2** (`gui-questions`, `gui-queries`, `gui-errors`, `gui-tips`; about 350 lines; #1618) have merged; PR 2 (queries, tooltips, errors, on-screen keyboard; about 4,300) is startable. No reviewer has read the corrections to its six Major findings. Nobody waits for PR 2, but the owners that ask a yes/no question are cheapest after it. **PR 3** (text files, help) waits for nothing but its plan. No builder of a list waits for another owner: a Rust function that builds and shows a list also serves a C++ window ([#1513's plan](https://github.com/fetch-laboratories/openttd-rust/issues/1513)). So the base set list (#1517 PR 1) does not wait for #1510 PR 2.
- **#1509 PR 1** (both toolbars and their menus; #1620) has merged. **PR 2** (main window, status bar, title screen menu, date, transparency, screenshot; about 4,000) needs its plan, and is cheapest after #1508 PR 2.
- **#1511 PR 1** (vehicle pictures, details window; #1614) has merged. PRs 2 (lists, group), 3 (refit, view) and 4 (depot) can start side by side once each has its plan; PRs 2 and 4 are cheapest after #1508 PR 2.
- **#1512 PR 1** (shared engine lists and details, preview window; #1615) has merged. PRs 2 (autoreplace), 3 (purchase window; cheapest after #1513 PR 1a), 4 (timetable) and 5 (orders) each need their plan; what they find changed is on the [issue](https://github.com/fetch-laboratories/openttd-rust/issues/1512#issuecomment-8122283232).
- **#1513 PR 1a** (badges and the three lists that show them; #1617) has merged. **PR 1b-s** (four picker scenarios; #1619) has merged. **PR 1b** (pickers, object window; 3,000 to 3,600) is startable. No reviewer has read the corrections to 1b's plan: `PickerCallbacks::Close` stays, three exports go, the arguments of the house picker's name callback, who deletes `town_gui.cpp`. PRs 2 and 3 may start from 1b's second commit, PR 4 from its first; each needs its plan. #1514 PR 3 (town windows) waits only for its plan.
- **#1515 PR 0** (four `gui-graphs*` scenarios) has merged (#1613). **PR 1** (graph windows; 1,448 original lines) is startable; its delivered cargo graph takes the correct sum. No reviewer has read the corrections on the history of accepted cargo and the company table. PRs 2 (league, goals, story book) and 3 (livery, manager face) wait for nothing but their plans; PR 4 after 3. Totals of delivered cargo are correct on every platform, which the user decided ([ADR 0002](adr/0002-original-game-is-the-specification.md)).
- **First PRs of the window owners** (#1508 to #1519) from the window crate (#1595), as [#1507](https://github.com/fetch-laboratories/openttd-rust/issues/1507)'s table says; each needs its plan (scenarios can be written any time).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5) and [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4). Network plans follow #1505's order: #730, then #1199 and #668 after PR 4.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 48 (after merge 401, `5b354b3bb9`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Phase 2 closed:** `#716` and `#1533` closed after independent verification; `#1440` closed (0 unrelated Rust-test queue removals).
- **Partners deleted:** pooled OLS (n=10 vs 63) showed partners hurt on wall time (+25.5m), slot time (+55.7m) and writing time (+13.9m); removed from `team.md`, `planner-brief.md` and `implementer-brief.md`.
- **Priority bugfix:** `#1576` (closed by #1589) fixed verified UB/soundness/ABI defects from Steering 48's Helium-XHigh fidelity audits across 186.7k changed lines.
- **User decisions resolved (`#1577`, closed) & batching policy added:** `#1537` approved under ADR 0008 (sub-cent scenario additions `<$0.005/run` need not stall); paid `--profile platform` stays disallowed on routine PRs; Gemini Neon `xhigh` review override stays per-session (`docs/team.md` unchanged); small low-conflict batch PR rule added to `docs/root-workflow.md` / `docs/planning.md`; `#1586` (`HEADGREEN` queue batching) closed: GitHub's merge limits do not combine builds, so it would save none.
- **Seven fathom cases active (3 sent back, 4 new, all launched):** `#1438` (build volume & `base-*` worktree builds), `#1442` (mid-draft conflicting base merges on hub files), `#1441` (lost handoffs & Phase-6 target), `#1572` (preflight regression: 644 s pass, 286 s Rust-fail, 484 s probes), `#1573` (Windows/Dedicated escapes & unauthorized `platform` spend), `#1574` (ADR 0059 breaches & `enqueue --override` on 53.6% of ports), `#1575` (467 `sleep` loops, 36 manual worktrees, 38 Stop hooks).
- **Tools batch `#1568`** merged (#1587); its `housekeeping.py` fixes free about 170 dead worktrees, and `ci.py request` refuses a stale test merge.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement), #1631 (retire the witness counters that no scenario reads; startable). The test suite reset (#1624) is done: PR 4 (#1630) put whole games first ([worlds](rust-migration.md#worlds)) and holds the suite to a time budget. The user delayed porting for it and says when porting goes on. Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 PR 2 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1438, #1441, #1442, #1572, #1573, #1574, #1575), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request on 2026-12-27 at 21:20 UTC, after merge 444. The user starts the next session, which lifts the hold on dispatches.

| Item | State | Next action |
| --- | --- | --- |
| Open PRs, drafts, merge queue | None; no agent, build or simulation runs, and every checkout of the session's PRs is merged | Dispatch from the [ready queue](#ready-queue) |
| First dispatches, in root's order | Planned and reviewed; none started | #1508 PR 2; #1513 PR 1b; #1515 PR 1; #1447 PR 5; #1447 PR 6b; #1199 and #668. Then #1521 PR 2a and #1523 PR 3 |
| Tools batch | [#1604](https://github.com/fetch-laboratories/openttd-rust/issues/1604) collects; its items with a measured cost: a simulation run that held a build slot for two hours, a preflight test that depends on timing, a failed push run that nobody was told of, and stacked PRs that GitHub drops from the merge queue | Dispatch beside the first ports |
| Plans to write | #730 PR 4c, #1509 PR 2, #1511 PRs 2 to 4, #1512 PRs 2 to 5, #1513 PRs 2 to 4, #1514, #1522 (its comment says how OpenGL can be compared) | Planners as slots come near |
| CI of the tip | `Quick validation` of 9907515583 ([52171164144](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52171164144)) and of c2aa17eff1 (52171234010) still ran at the pause; the merge queue's Full run of #1620 passed | Read both first; a failure stops merges |
| Cadences | Platform passed at merge 435; stocktake at 442; housekeeping at the pause | Platform and housekeeping at 445, stocktake at 454 |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-418`, `.local/stocktake-418/`, `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-47/`, `.local/steering-48/`.
