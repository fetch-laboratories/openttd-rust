# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

The tip is merge 401 (`c06165c01f`, #1507 PR 4a; counts at `5b354b3bb9`). Phase 4 is current (three PRs left: #1563 and #1400 PRs 2a/2b); phases 1, 2 (#716, #1533) and 3 have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 401 |
| --- | ---: |
| Original C++ remaining / retired | 138,000 / 146,355 (51.47%) |
| Fork source glue (incl. generated records) | 22,127 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,674 / 2,003 |
| Measured fork C++ series | 174,804 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 720 |
| Candidate C++ upper bound | 175,524 |
| Rust `.rs` code / oracle text | 364,375 / 33,189 |
| Tooling code lines | 126,694 |
| Exports / callback slots | 2,127 / 663 |

- **Baselines (m401):** 0 shared-accessor hits, 2 rebound-callee (`RustSubsidyServices`), 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m401):** 181 missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 55 bare-integer sites outside export shims and 317 in them, 11 export-only >7-param functions (`migration/clippy-debt.json`: 1,263 rows / 3,332 diagnostics; `migration/ruff-debt.json`: 170 rows / 4,795 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 401 (`5b354b3bb9`, Steering 48), six of six scenarios equal. Nothing is near its band (all six sit 5.0% to 7.0% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale only through libraries that run in no counted loop, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 401 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,503,691,890 | −5.04% | 1.104 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,867,316,478 | −7.03% | 1.050 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,982,642,397 | −6.71% | 1.048 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 4,006,000,875 | −5.16% | 1.111 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,537,760,051 | −6.11% | 1.082 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 12,057,323,182 | −6.60% | 1.063 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 4, then phases 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 401) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 6,040 | 1,505 | Phase 4 startup (#1400); phase 5 drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,942 | 950 | Phase 5: headers and pool shells (#1502), command headers (#1501); phase 4 startup and timers (#1400) |
| Save/load | 13,388 | 1,114 | 172 | #1406 PR 2 (#1563) finishes the save codec's last C++ |
| Script API | 14,908 | 6,946 | 1,497 | GUI in phase 5; class declarations, wrappers and VM shims in phase 6 |
| Network | 12,713 | 7,738 | 1,271 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,018 | 330 | GUI and drawing resolvers in phase 5 (#1447) |
| Support | 21,617 | 6,886 | 1,106 | Phase 4 (#1400 PR 2) and phase 5 platform/GUI callers |
| Graphics and viewport | 10,985 | 742 | 554 | Phase 5 drawing and drivers (#1447, #1522) |
| Data tables | 17,295 | 7,428 | 47 | #1447 and #1448 in phase 5; the rest with phase 4's owners |
| GUI | 52,179 | 46,776 | 2,035 | Phase 5 (#1507–#1519) |
| Platform | 11,941 | 7,987 | 109 | Phase 5 (#1521–#1523) |
| Vendored | 55,148 | 37,927 | 0 | `fmt`, `opengl`, `catch2` and two small ones (29,153) with their last C++ user; Squirrel (8,774) in phase 6 |
| Upstream tests & fork test glue | 2,248 | 1,456 | 1,749 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 10,802 | Each side's owner; final exit |
| **Source total** | **284,355** | **138,000** | **22,127** | **160,127 compiled (+14,677 tools/ABI + 720 `COMMAND_SOURCE` = 175,524)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 4: support ([#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393)) | 14 of 16 owners closed; only `#1406 PR 2` (#1563) and `#1400 PR 2a/2b` remain | Per [planning](planning.md#goal-and-phases); recount and place remainders on exit | **Current** |
| 2 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 77 PRs (incl. phase 2 & 4 leaves); `#1506`, `#1520`, `#1501 PRs 1–2`, `#1507 PRs 1b–4a`, `#1447 PRs 1–2a`, `#730 PR 1`, `#1523 PR 1` merged | Per [planning](planning.md#goal-and-phases) | Active beside phase 4; phase 4's last items keep precedence |
| 3 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48 after `#1533`'s memory check passed and Audit E verified zero pool/map fields behind native services; `COMMAND_SOURCE` stays in `stations.py` until phase 5.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs are in the [checkpoint](#resume-checkpoint). Re-read each plan against current base before dispatch.

No reviewer has read the last corrections of the plans below: name them to the PR's behaviour reviewer.

Running beside the ports, without a slot: **#1507 PR 1a** (`widget-layout` scenario, #1537), approved under [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md) (#1577, closed); merge after `#1567`.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1400 PR 2b** (options, start, exit, fatal errors, autosave timer, session table; about 4,500), after 2a (dispatched) and #1406 PR 2 (#1563): it ends phase 4.
- **#1447 PR 2b** (dispatch of tile drawing, foundations, clear land, trees, void, water; 3,300 to 3,900) and **PR 3a** (catenary; 2,300 to 2,900), side by side, on PR 2a's scenes (m391). **PR 3b** (rail; 2,300 to 2,900) after both.
- **#730 PR 3** (discovery: game info, game list, UDP, start-up; 3,900 to 4,700) and **PR 2** (client list, chat, RCON, timers; 4,300 to 5,000), side by side, in either order. Both merge after #1406 PR 2 (#1563), whose tables they change, and can be written before. PR 4 waits on both. PR 5 takes the 19 console commands and four hooks left of #1399 (closed).
- **#1521 PR 1** (driver registry and sound drivers; about 3,550), after #1563, whose files it shares. Its decisions 1, 3, 5, 10, 12 and 13 were corrected after the plan's review.
- **#1523 PR 2** (Windows system calls, fonts, text layout, string sorting; about 5,300, of which 2,900 deletions), after #1567 and #1563 have queued. The corrections nobody has read are the widened guards of `language_ffi.h` and `spritecache.rs`, two tests whose results differ on Windows, and the dump of layouts and glyphs. **#1523 PR 3** (`main` and `WinMain`, crash dump, two survey bodies; about 1,200, outlined only) needs its plan, after #1400 PR 2b.
- **[#1588](https://github.com/fetch-laboratories/openttd-rust/issues/1588)** (trial of a separate crate for windows, on `viewport_gui.rs`; asked for by the user) after #1567 merges, beside #1571 and ahead of #1508 to #1519; it needs its plan. It ends in a decision on #1505: the owners write their windows in that crate, or the idea is dropped.
- **First PRs of the window owners** (#1508 to #1519) after #1507 PR 5b (#1571) and the decision of #1588, as [#1507](https://github.com/fetch-laboratories/openttd-rust/issues/1507)'s table says; each needs its plan (scenarios can be written any time). **Unblocked owners ready to plan now:** `#1447 PR 7` (sprites/draw utilities) and `#1448 PR 1` (window-only simulation facades).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5) and [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) (phase 4). Network plans proceed beside phase 4 in #1505's order: #730, then #1199 and #668 after PR 4.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 48 (after merge 401, `5b354b3bb9`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Phase 2 closed:** `#716` and `#1533` closed after independent verification; `#1440` closed (0 unrelated Rust-test queue removals).
- **Partners deleted:** pooled OLS (n=10 vs 63) showed partners hurt on wall time (+25.5m), slot time (+55.7m) and writing time (+13.9m); removed from `team.md`, `planner-brief.md` and `implementer-brief.md`.
- **Priority bugfix:** `#1576` fixes verified UB/soundness/ABI defects from Steering 48's Helium-XHigh fidelity audits across 186.7k changed lines.
- **User decisions resolved (`#1577`, closed) & batching policy added:** `#1537` approved under ADR 0008 (sub-cent scenario additions `<$0.005/run` need not stall); paid `--profile platform` stays disallowed on routine PRs; Gemini Neon `xhigh` review override stays per-session (`docs/team.md` unchanged); small low-conflict batch PR rule added to `docs/root-workflow.md` / `docs/planning.md`; `#1586` (`HEADGREEN` queue batching) closed: GitHub's merge limits do not combine builds, so it would save none.
- **Seven fathom cases active (3 sent back, 4 new, all launched):** `#1438` (build volume & `base-*` worktree builds), `#1442` (mid-draft conflicting base merges on hub files), `#1441` (lost handoffs & Phase-6 target), `#1572` (preflight regression: 644 s pass, 286 s Rust-fail, 484 s probes), `#1573` (Windows/Dedicated escapes & unauthorized `platform` spend), `#1574` (ADR 0059 breaches & `enqueue --override` on 53.6% of ports), `#1575` (467 `sleep` loops, 36 manual worktrees, 38 Stop hooks).
- **Tools batch `#1568`:** includes 4 verified `housekeeping.py` bugs (pinning 171 dead worktrees), `ci-quick.yml` commit-checker `if:` regression, `test-simulation.py` in `checkerPaths`, `gui.py` original self-consistency check, `code-standards-inventory.py` false positives, `review_start.py` model flag, and `memcheck.py` XML check.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 wait for #1507 PR 5b (#1571) and #1588; #1448, #1521, #1522 and #1523 PR 2 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1438, #1441, #1442, #1572, #1573, #1574, #1575), #939 (rules-to-checks candidates), #1568 (tools batch after merge 406).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Running since 2026-12-27 01:23 UTC; the state of each PR is in its status comment, and root's is on #3. **Merge order:** `#1569`, then `#1567` and `#1563` as they finish (they do not conflict), `#1570`, `#1571`, `#1537`. #1576 and #1400 PR 2a conflict with none of them so far.

Every PR opened before #1584 merges the base once before its `native`: the new Windows job takes its workflow from the base and the OpenGFX action from the PR's head.

| Item | Next action |
| --- | --- |
| #1569, race in `test-simulation.py` | Root queues it with `enqueue --override` (patch read and approved) once Quick and `native` pass |
| #1567, #1507 PR 5a (window trait, `viewport_gui.cpp`) | Three review rounds used: queue with root's override, which covers `6699944a29`, `c4a6604e44` and the base merge |
| #1563, #1406 PR 2 (save filters, thread, control) | Root reads its workflow files at the final head and has the bootstrap Full run, which counts as `native` |
| #1570, #1507 PR 4b (mouse, wheel, input loop) | Findings, then one base update after #1567 and #1563 have queued, then the re-check |
| #1571, #1507 PR 5b (lists, edit boxes, sign windows) | The port; one base update after #1567 and #1570 |
| #1537, #1507 PR 1a (`widget-layout`) | After #1567: update the base with `e74ad38515` (local branch `t3/widget-layout-adapter-for-rust-windows`) and queue |
| #1576; #1400 PR 2a (closes #1487) | Dispatched |
| Cadences | Platform passed at merge 407 ([52038058161](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52038058161)); next at 415. Stocktake taken at merge 407 (no game code since 401, so its counts and speed records stand); next at 418 |
| Tools batch | [#1568](https://github.com/fetch-laboratories/openttd-rust/issues/1568) dispatched; needs a bootstrap Full |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/worktrees/root-stocktake-345`, `.local/stocktake-311/`, `.local/stocktake-299/`, `.local/stocktake-287/`, `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-47/`, `.local/steering-48/`.
