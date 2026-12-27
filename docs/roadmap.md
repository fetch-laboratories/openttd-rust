# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 430 (`ed3aea2266`, #1602). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 430 |
| --- | ---: |
| Original C++ remaining / retired | 128,087 / 156,268 (54.96%) |
| Fork source glue (incl. generated records) | 21,356 |
| Tracked `tools/` C++ / ABI non-record C++ | 13,115 / 1,853 |
| Measured fork C++ series | 164,411 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 165,131 |
| Rust `.rs` code / oracle text | 386,486 / 36,777 |
| Tooling code lines | 131,899 |
| Exports / callback slots | 2,095 / 541 |

- **Baselines (m401):** 0 shared-accessor hits, 2 rebound-callee (`RustSubsidyServices`), 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m430; m418 in brackets):** 225 (192) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 60 (60) bare-integer sites outside export shims and 316 (319) in them, 10 (10) export-only >7-param functions (`migration/clippy-debt.json`: 1,263 rows / 3,332 diagnostics; `migration/ruff-debt.json`: 170 rows / 4,795 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 430 (`ed3aea2266`), six of six scenarios equal. Since merge 418 they moved by −1.73% to +0.18%. Nothing is near its band (all six sit 4.1% to 8.4% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 430 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,529,006,627 | −4.08% | 1.116 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,773,574,930 | −7.41% | 1.046 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,923,965,698 | −6.96% | 1.046 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,974,846,169 | −5.90% | 1.102 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,450,835,963 | −7.36% | 1.068 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,831,662,402 | −8.35% | 1.043 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 430) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 3,171 | 1,307 | Phase 5: drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,606 | 979 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
| Save/load | 13,388 | 94 | 69 | The faces left by #1406, with their last C++ callers |
| Script API | 14,908 | 6,926 | 1,492 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 6,106 | 1,178 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,010 | 316 | GUI and drawing resolvers in phase 5 (#1447) |
| Support | 21,617 | 6,503 | 1,062 | Phase 5 platform and GUI callers |
| Graphics and viewport | 10,985 | 686 | 373 | Phase 5 drawing and drivers (#1447, #1522) |
| Data tables | 17,295 | 6,655 | 47 | #1447 and #1448 in phase 5 |
| GUI | 52,179 | 45,469 | 1,841 | Phase 5 (#1508–#1519) |
| Platform | 11,941 | 6,487 | 130 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,447 | 1,681 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,881 | Each side's owner; final exit |
| **Source total** | **284,355** | **128,087** | **21,356** | **149,443 compiled (+14,968 tools/ABI + 720 `COMMAND_SOURCE` = 165,131)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 77 PRs (incl. phase 2 & 4 leaves); `#1506`, `#1520`, `#1501 PRs 1–2`, `#1507` (all nine), `#1447 PRs 1–3b and 7`, `#1448 PR 1`, `#730 PRs 1–3`, `#1521 PR 1`, `#1523 PRs 1 and 2` merged | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48 after `#1533`'s memory check passed and Audit E verified zero pool/map fields behind native services; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its recount placed the files without an owner, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

No reviewer has read the last corrections of the plans below: name them to the PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1447 PR 4a** (road tiles; #1612) has merged. **PR 4b** (bridges, tunnels) is dispatched. No reviewer has read the corrections to 4b's three Major findings, which concern its scenes and lists. **PR 6a** (houses; 4,900 to 5,300, of which about 3,550 a converted table) is dispatched and merges in any order with 4b. **PR 5** (stations; 4,400 to 5,000) may start from 6a's early commit d8b9365557 and merges after 6a. No reviewer has read the corrections to its five Major findings, which its Base section lists. **PR 6b** (industries, objects) may start from the same commit once #1619 has merged, beside PR 5, and merges after 6a. No reviewer has read the corrections to its plan: `SPR_TRANSMITTER` stays in C++, the foundation test, `get_company_hq_size`, the purchase group of the test objects. The last of 4b, 5 and 6b deletes `_tile_type_procs` and closes the issue, whose body is again near GitHub's limit.
- **#730 PR 4b** (game sockets, listener; 2,500 to 3,000) is dispatched; PR 4a (#1616) has merged. No reviewer has read the corrections to 4b's seven Major findings. After 4b, side by side: #1199, #668, and **PR 4c** (outlined; 3,800 to 4,500), which needs its plan once 4b is in review. PR 5 takes the 19 console commands and four hooks left of #1399 (closed); it waits on 4c, its content part only on 4b.
- **#1521 PR 2a** (MIDI reader, `dumpsmf`, `null`, `extmidi`, `fluidsynth` and `allegro` music; about 4,900) is startable. No reviewer has read the corrections to decisions 6 to 9 and 14 and the siblings list. **PR 2b** (`win32_m.cpp`, `dmusic.cpp`; about 4,000, outlined only) needs its plan, after 2a and #1598.
- **#1523 PR 3** (`main` and `WinMain`, crash dump, two survey bodies; about 1,750) is startable. Its first commit proves the call from Rust into Breakpad on Linux; if that fails, it stops and root takes the plan's alternatives to the user. No reviewer has read the corrections to its five Major findings.
- **#1508**: PR 1a (drop-down lists, #1610) has merged, which ends every window owner's wait on #1508 PR 1; so has PR 1b (text boxes, console; #1611). The four scenarios of **PR 2** (`gui-questions`, `gui-queries`, `gui-errors`, `gui-tips`; about 350 lines; #1618) have merged; PR 2 (queries, tooltips, errors, on-screen keyboard; about 4,300) is startable. No reviewer has read the corrections to its six Major findings. Nobody waits for PR 2, but the owners that ask a yes/no question are cheapest after it. **PR 3** (text files, help) waits for nothing but its plan. No builder of a list waits for another owner: a Rust function that builds and shows a list also serves a C++ window ([#1513's plan](https://github.com/fetch-laboratories/openttd-rust/issues/1513)). So the base set list (#1517 PR 1) does not wait for #1510 PR 2.
- **#1509 PR 1** (both toolbars and their menus; about 6,200, of which 2,650 deletions) is dispatched. No reviewer has read the corrections to decisions 7 and 8 and to `gui-toolbar-menus`. PR 2 (six files; about 4,000) needs its plan. It and #1513 PR 1a may merge in either order.
- **#1511 PR 1** (vehicle pictures, details window; #1614) has merged. PRs 2 (lists, group), 3 (refit, view) and 4 (depot) can start side by side once each has its plan; PRs 2 and 4 are cheapest after #1508 PR 2.
- **#1512 PR 1** (shared engine lists and details, preview window; #1615) has merged. PRs 2 (autoreplace), 3 (purchase window; cheapest after #1513 PR 1a), 4 (timetable) and 5 (orders) each need their plan; what they find changed is on the [issue](https://github.com/fetch-laboratories/openttd-rust/issues/1512#issuecomment-8122283232).
- **#1513 PR 1a** (badges and the three lists that show them; #1617) is in review. **PR 1b-s** (four picker scenarios; #1619) has merged. **PR 1b** (pickers, object window; 3,000 to 3,600) starts from #1617's head and merges after it and 1b-s. No reviewer has read the corrections to 1b's plan: `PickerCallbacks::Close` stays, three exports go, the arguments of the house picker's name callback, who deletes `town_gui.cpp`. PRs 2 and 3 may start from 1b's second commit, PR 4 from its first; each needs its plan. #1514 PR 3 (town windows) waits only for its plan.
- **#1515 PR 0** (four `gui-graphs*` scenarios) is dispatched. **PR 1** (graph windows; 1,448 original lines) after it only. No reviewer has read the corrections on the history of accepted cargo and the company table. PRs 2 (league, goals, story book) and 3 (livery, manager face) wait for nothing but their plans; PR 4 after 3. #1613 (PR 0) also makes the totals of delivered cargo correct on every platform, which the user decided ([ADR 0002](adr/0002-original-game-is-the-specification.md)); it merges after #1615.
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
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 PR 2 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1438, #1441, #1442, #1572, #1573, #1574, #1575), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Running since 2026-12-27 01:23 UTC; the state of each PR is in its status comment, and root's is on #3. Merged since: #1569, #1567, #1563, #1589, #1537, #1570 #1587, #1597, #1591, #1590, #1592, #1571, #1593, #1601, #1598, #1606, #1605, #1600, #1595, #1607, #1603, #1609, #1602, #1610, #1611, #1612, #1614, #1616, #1619, #1618 and #1615 (merges 408 to 438), which closed #1406, #1576, #1568, #1588, #1594, #1599, #1487, #1507, #1400 and #1393. The open ports merge as they finish.

| Item | Next action |
| --- | --- |
| **Hold on dispatches (user)** | Launch no implementer. The open ports finish and three of the six slots become free; root then tells the user and launches again only on their word. Free so far: one (#1615). "Startable" in the ready queue does not lift this |
| #1447 PRs 4b and 6a; #730 PR 4b; #1513 PR 1a (#1617); #1515 PR 0 (#1613); #1509 PR 1 (#1620) | Queued, in CI, or being written |
| Cadences | Platform passed at merge 435 ([52141763918](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52141763918)); next at 445. Stocktake taken at merge 430; next at 442. Housekeeping ran at 435 |
| Tools batch | [#1599](https://github.com/fetch-laboratories/openttd-rust/issues/1599) merged as #1605. [#1604](https://github.com/fetch-laboratories/openttd-rust/issues/1604) collects; none is dispatched, since the 12 merges since 418 had one failed CI run, in a test of #1602, and no item has a measured cost |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/worktrees/root-stocktake-418`, `.local/stocktake-418/`, `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-47/`, `.local/steering-48/`.
