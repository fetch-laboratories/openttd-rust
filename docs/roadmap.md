# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Counted at merge 469 (`c27484351a`, #1660; docs tip `a0b043307c`). Phase 5 is current; phases 1, 2 (#716, #1533), 3 and 4 (#1393) have exited.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 469 |
| --- | ---: |
| Original C++ remaining / retired | 117,831 / 166,524 (58.56%) |
| Fork source glue (incl. generated records) | 20,996 |
| Tracked `tools/` C++ / ABI non-record C++ | 12,824 / 1,860 |
| Measured fork C++ series | 153,511 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 639 |
| Candidate C++ upper bound | 154,150 |
| Rust `.rs` code / oracle text | 405,016 / 36,849 |
| Tooling code lines | 134,602 |
| Exports / callback slots | 2,115 / 540 |

- **Baselines (m469):** 0 shared-accessor hits, 0 rebound-callee (was 2, `RustSubsidyServices` retired), 14 uncalled-member-export, 0 uncalled-function and uncalled-free-function.
- **Closed cleanup inventories (m469; m442 in brackets):** 233 (232) missing comment lines (counted one function at a time, so comments moved into helpers count; the porting reviewer judges each), 60 (60) bare-integer sites outside export shims and 317 (316) in them, 10 (10) export-only >7-param functions (`migration/clippy-debt.json`: 1,168 rows / 3,156 diagnostics; `migration/ruff-debt.json`: 106 rows / 2,101 summed size).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines/words via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -lw`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); deep checks run only on user request ([deep checks](deep-checks.md#policy)).

### Speed

Counted at merge 469 (`a0b043307c`), six of six scenarios equal. Since merge 442 candidate Ir moved by −1.15% to +0.44% (the small P2000 rise reflects the updated `openttd.cfg`/script inputs, and candidate/original ratio improved on all six scenarios). Nothing is near its band (all six sit 4.5% to 9.2% below the merge-235 anchors) and no speed pass is owed. The anchors (merge 235, `674fbd1dbc`, #1274) are stale through `openttd.cfg`/Padhattan inputs and `libcurl`, so profile with `--stale-anchor`, and re-anchor when a record nears its band ([policy](speed.md#policy)).

| Scenario | Anchor Ir (m235) | Merge 469 Ir | Change | Against the original | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 2,518,215,310 | −4.49% | 1.112 | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 22,345,890,296 | −9.15% | 1.026 | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 21,483,769,977 | −8.82% | 1.025 | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 3,946,435,524 | −6.57% | 1.096 | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 6,470,934,834 | −7.07% | 1.060 | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 11,759,471,411 | −8.91% | 1.036 | 1.2562x | 1.52x |

"Against the original" is a ratio of instructions; the pass mean is a ratio of wall time. The map view that `get_slope_pixel_z` (`movement.rs`) builds on every call (2.9% of Opus and Grok at merge 277) is still tracked on #275.

## Phases

Execution order: phase 5, then phase 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 469) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 2,059 | 1,256 | Phase 5: drawing (#1447), window facades (#1448) and command facades (#1501) |
| Simulation storage | 13,724 | 5,440 | 957 | Phase 5: headers and pool shells (#1502), command headers (#1501) |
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
| Boundary layer | 0 | 0 | 10,980 | Each side's owner; final exit |
| **Source total** | **284,355** | **117,831** | **20,996** | **138,827 compiled (+14,684 tools/ABI + 639 `COMMAND_SOURCE` = 154,150)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 5: GUI, drawing, networking, platform ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)) | 25 owners / 92 PRs (38 port PRs merged, incl. phase 2 & 4 leaves): `#1506`, `#1520`, `#1501 PRs 1–2`, `#1507` (all nine), `#1447 PRs 1–4b, 6a and 7`, `#1448 PR 1`, `#730 PRs 1–4b`, `#1508 PRs 1a–1b`, `#1509 PR 1`, `#1511 PR 1`, `#1512 PR 1`, `#1513 PR 1a`, `#1521 PR 1`, `#1523 PRs 1–2` merged (+5 standalone scenario PRs) | Per [planning](planning.md#goal-and-phases) | **Current** |
| 2 | Phase 6: Squirrel & final retirement | Squirrel (~8,774 lines) with ~7,500 lines of script declarations and VM shims; remaining glue and tests | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when phase 5 nears its last wave, from the work left on [#1578](https://github.com/fetch-laboratories/openttd-rust/issues/1578) |

*(Phase 2: storage [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716) exited at merge 368 and closed in Steering 48; `COMMAND_SOURCE` stays in `stations.py` until phase 5. Phase 4: support [#1393](https://github.com/fetch-laboratories/openttd-rust/issues/1393) exited at merge 430; its exit holds, and phase 5's exit recounts the service tables under `src/rust/`.)*

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)); open PRs live on GitHub. Re-read each plan against current base before dispatch.

- **Post-overhaul rule:** plans written before `a0b043307c` yield to current [evidence](porting.md#evidence) — drop mock-based game-state Rust unit tests, register scenarios in `tools/simulation/registry.py` and `migration/ci-scenario-seconds.json` (not `migration/harness-inventory.json`), and apply each issue's Steering 49 comment.
- **Unread plan corrections:** no reviewer has read the last plan corrections below — name them (and the Steering 49 comment) to each PR's behaviour reviewer.

Planned and reviewed; each waits only for a slot unless its line says otherwise:
- **#1508 PR 2** (queries, tooltips, errors, on-screen keyboard; ~4,300; scenarios merged in #1618) is startable. Unread corrections: six Major findings + Steering 49 comment (scenario renames, drop mock Test 4 if `gui-questions` reaches it). Nobody waits for PR 2, though owners asking yes/no questions are cheapest after it. **PR 3** (text files, help) needs its plan.
- **#1513 PR 1b** (pickers, object window; 3,000–3,600; scenarios merged in #1619) is startable. Unread corrections: `PickerCallbacks::Close` stays, three exports go, house picker name callback args, who deletes `town_gui.cpp`, + Steering 49 comment (scenario renames; coordinate with #1447 PR 6b to restore editor object picker in `gui-editor-toolbar`; `GetOtherBridgeEnd` GUI callers). PRs 2 and 3 may start from 1b's second commit, PR 4 from its first; each needs its plan.
- **#1515 PR 1** (graph windows; 1,448 original lines; scenarios merged in #1613) is startable; delivered cargo graph takes the correct sum ([ADR 0002](adr/0002-original-game-is-the-specification.md)). **First commit restores lost RTL graph coverage in `gui-right-to-left` while windows are C++** (Steering 49 comment). Unread corrections: accepted-cargo history and company table. PRs 2 (league, goals, story book) and 3 (livery, manager face) need their plans; PR 4 after 3.
- **#1447 PR 5** (stations; 4,400–5,000) and **PR 6b** (industries, objects) are startable side by side (earlier PRs 1–4b, 6a, 7 merged). Both follow their Steering 49 comment: extend existing `draw-tiles-transparent`/`draw-tiles-invisible` instead of adding 4 separate variants, apply scenario renames, restore 5 missing comments + stale `town.rs:36` doc, and coordinate PR 6b's editor object-picker view with #1513 PR 1b. Unread corrections: PR 5's five Major findings (in its Base section); PR 6b (`SPR_TRANSMITTER` stays in C++, foundation test, `get_company_hq_size`, test object purchase group). The later of 5 and 6b deletes `_tile_type_procs` and closes the issue.
- **#1523 PR 3** (`main` and `WinMain`, crash dump, two survey bodies; ~1,750) is startable; run **sequentially** with #1521 PR 2a (8 shared build/startup files). First commit proves the call from Rust into Breakpad on Linux (stops for user alternatives if it fails). Also takes the `#1595` handoff `openttd_rust_gui_bind` (Steering 49 comment). Unread corrections: five Major findings.
- **#1521 PR 2a** (MIDI reader, `dumpsmf`, `null`, `extmidi`, `fluidsynth`, `allegro` music; ~4,900) is startable after #1523 PR 3. Follow Steering 49 comment (skip `music-external`, already covered by #1648; keep or update `sound-console.cpp`'s `MidiFile` calls; drop redundant `midi_file` oracle tests). Unread corrections: decisions 6–9, 14 and siblings list. **PR 2b** (`win32_m.cpp`, `dmusic.cpp`; ~4,000) needs its plan after 2a.
- **#730 / #1199 / #668:** #730 PR 4b (#1623) merged. **#1199** and **#668** were planned at merge 181 and require a **planner re-read + review** against current base before dispatch (per #1505 and Steering 49 comments). **#730 PR 4c** (3,800–4,500) needs its plan; PR 5 waits on 4c (its content part waits on nothing).
- **#1509 PR 2**, **#1511 PRs 2–4**, **#1512 PRs 2–5**, **#1513 PRs 2–4**, **#1514 PR 3**, and **first PRs of #1510, #1514, #1516–#1519, #1522** (from `openttd-gui`, #1595, per #1507's table) each need their plan (scenarios can be written any time; list builders need not wait for other owners, #1513).

**Windows are observed** since merge 364 (#1506): the `gui-*` scenarios drive both games with the same input and compare every frame, command and configuration file.

Phase plans & standing maintenance:
- Full phase plans: [#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505) (phase 5). Network plans follow #1505's order: #730, then #1199 and #668 after PR 4.
- **#736 test evidence:** a fixture retires when a Rust test or scenario observes the same behaviour. #736 is done when each C++ file left names the boundary that removes it, whatever the line count.

## Latest steering actions

Steering 49 (after merge 469, `c27484351a` / `a0b043307c`); findings, audits and figures are in the [steering log](history/steering.md).

Active changes & items for the next steering to judge:
- **Test overhaul verified & Phase 5 ready to resume:** default suite is sound (`207` scenarios, `1,696.2 s / 2,300 s`, `0` widened masks, `0` stale memory-check names, ADR 0015 compliant). Porting pause is lifted and `/start-development` is authorized immediately.
- **Five fathom cases closed (`#1438`, `#1572`, `#1573`, `#1574`, `#1575`), one kept open (`#1442`), one sent back (`#1441`), one opened (`#1661`):** `#1661` targets tripled CI waits (`11 -> 36 min/port`, `14.2%` of fresh port slot time) as Quick `Rust checks` (`15.9 min` med, `9.3 min` in `Check Rust feature powerset`) sits on the critical path of `60/64` (`93.8%`) queue runs. `#1442` sits between bars (`9/35 = 25.7%`, re-check after next ~30 concurrent ports). `#1441` needs a close-time check over machine-readable cleanup records/`#736`/`Stays in C++`.
- **Rule & skill updates landed:** `#1577` sub-cent threshold (`<$0.005/run`) preserved in [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md); conflicting mock-test lines removed from `docs/porting.md` and `docs/window-ports.md`; `docs/root-workflow.md#housekeeping` explicitly overrides host deletion-confirmation prompts; `docs/skills/start-development/SKILL.md` runs overdue cadences at start, wakes on deferred slots, and keeps live merges/PRs on GitHub instead of committing the roadmap on every merge.
- **Post-overhaul plan corrections & handoffs posted** on `#1508`, `#1513`, `#1515`, `#1447`, `#1521`, `#1523`, `#1199`, `#668`, `#1604`, `#1505`, `#736`, `#1042`, `#1578`.
- **ADR 0002 save scope settled (user decision, 2026-12-30):** OpenTTD 14.x and 15.x saves stay in scope; pre-14.x (TTO/TTD/TTDPatch and OpenTTD 0.6–13.x) is out of scope, with already-ported Rust legacy loaders queued for post-rewrite deletion in `#1662`.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks, on the user's request), #736 (test-evidence retirement). Give a port its evidence in [porting's order](porting.md#evidence).
- **Speed, CI & host:** #275 (speed), #710 and #724 (host reliability).
- **Phase 5's window and driver owners:** #1508, #1509, #1510, #1511, #1512, #1513, #1514, #1515, #1516, #1517, #1518 and #1519 start from the window crate (#1595); #1448, #1521, #1522 and #1523 ([#1505](https://github.com/fetch-laboratories/openttd-rust/issues/1505)).
- **Process & maintenance:** #1067 (fathom tracker; open: #1661, #1442, #1441), #939 (rules-to-checks candidates).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

The test-suite reset recovery and Steering 49 are complete, the porting pause is lifted, and `/start-development` is authorized to resume Phase 5 immediately (merge 469, `c27484351a`, 0 open PRs).

| Item | State | Next action |
| --- | --- | --- |
| Immediate cadences (routine agent) | **Platform cadence is 34 merges overdue** (last passed at merge 435, `52141763918`; missed 445, 455, 465). **Housekeeping:** `98.4 GB` removable (39 finished worktrees) + ~`13 GB` released retained state. Stocktake was due at 454/466; Steering 49 refreshed merge-469 metrics/inventory/speed | Dispatch `gh workflow run ci-build.yml --ref rust-migration` and run `python3 tools/housekeeping.py --apply` in background immediately at session start. Next cadences: housekeeping at 474, platform at 479, stocktake at 481 |
| First port dispatches (6 slots) | Planned and reviewed; Steering 49 post-overhaul notes posted on each issue | `#1508 PR 2`, `#1513 PR 1b`, `#1515 PR 1` (RTL graphs first commit), `#1447 PR 5`, `#1447 PR 6b`, `#1523 PR 3` (then `#1521 PR 2a` sequentially after `#1523 PR 3`) |
| Tools batch (holds no port slot) | [#1604](https://github.com/fetch-laboratories/openttd-rust/issues/1604) updated (2 fixed items struck; `--retire-records` for 19 files, `simulate.py` timeout, `test-preflight.py` + `ci.py cadence` overdue/red-push alert, `ci.py enqueue` wait-for-land on stacked PRs, `job-stop-guard.py` `read -t`/`tail --pid`, `reviewer --check` merged-PR diff, `world-director-game` 120-month soak cap, 65 `#736` fixture rows, slot-wait JSONL) | Dispatch beside the first ports |
| Fathom cases (hold no port slot) | `#1661` (Quick `Rust checks` / CI waits) and `#1441` (close-time handoff check) open on `#1067` | Launch `/fathom` threads for `#1661` and `#1441` |
| Plans to write / re-read | **Re-read first:** `#1199` and `#668` (merge-181 plans). **New plans:** `#730 PR 4c`, `#1509 PR 2`, `#1511 PRs 2–4`, `#1512 PRs 2–5`, `#1513 PRs 2–4`, `#1514`, `#1522` | Spawn planners alongside the first ports |
| CI of the tip | `Quick validation` of merge 469 `c27484351a` ([52812319161](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52812319161)) and docs tip `a0b043307c` ([52814860419](https://github.com/fetch-laboratories/openttd-rust/actions/runs/52814860419)) passed. Shard 3 (`114–117 s`) finishes 4.8–6.4 min before `Rust checks`; no recalibration needed now | None |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes):
- Speed & stocktake: `.local/stocktake-442/`, `.local/stocktake-430/`, `.local/worktrees/root-stocktake-430`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`.
- Steering evidence: `.local/steering-47/`, `.local/steering-48/`, `.local/steering-49/`.
