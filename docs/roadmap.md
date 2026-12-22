# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot at merge 265 (`dd63c22730`, 2026-12-22). Zero rollbacks since merge 32. Phase 1 and the cleanup stage have exited; phase 3 has one first-wave PR left (#1227 PR 4) and phase 2 is under way. Merges 256 to 265 were ten ports in one session with four implementers: fork C++ fell 2,992 lines (merges 238 to 255, tools and cleanup with no port, had raised it 241).

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 265 |
| --- | ---: |
| Original C++ remaining / retired | 210,136 / 74,219 (26.10%) |
| Fork source glue (incl. generated records) | 26,216 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,583 / 3,132 |
| Measured fork C++ series | 255,067 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 857 |
| Candidate C++ upper bound | 255,924 |
| Rust `.rs` code / oracle text | 254,627 / 25,331 |
| Tooling code lines | 109,780 |
| Exports / callback slots | 1,742 / 1,632 |

- **Baselines:** 14 shared-accessor hits, 40 rebound-callee, 0 orphan-export (baseline retired by #1297), 19 uncalled-member-export, 0 uncalled-free-function.
- **Closed cleanup inventories (m263):** 414 missing comments (405 at m255; the rise is a counting error, as every comment is present, and #1324 corrects the count), 415 bare-integer sites, 46 export-only >7-param functions (45), 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,896 rows / 5,240 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 3's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274). The merge-255 tip profile counts every scenario within −0.22% to +0.50% of its anchor (TGP +0.50%, P2000 +0.29%, the rest under +0.05%), so no projection rose >3% and none is in its band ([speed](speed.md)). The anchors' identity is stale: the host's `libcurl4t64` package updated, so `simulate --instructions` rejects them until a quiet speed pass re-anchors. That pass is still owed: the user declined it at the 2026-12-22 wind-down, so run it in a window with no implementer building; base/head `--pass-count` comparisons need no anchor and go on.

| Scenario | Anchor Ir (m235) | Wall ratio | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: |
| TGP | 2,636,486,014 | 1.1335x | 1.1501x | 1.235x |
| Opus | 24,596,402,227 | 1.2034x | 1.2096x | 1.52x |
| Grok | 23,562,970,531 | 1.2091x | 1.2224x | 1.52x |
| P1996 | 4,223,936,386 | 1.2585x | 1.2587x | 1.52x |
| P2000 | 6,963,032,665 | 1.3022x | 1.2984x | 1.52x |
| P2016 | 12,909,209,661 | 1.2534x | 1.2562x | 1.52x |
| Drawing (diagnostic) | 2,153,468,583 | 1.0058x | 1.0052x | |

## Phases

Execution order: phase 3, phase 2, phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phase 1 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 265) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,799 | 3,362 | Phase 2 (#716) for pools/facades; phase 4 startup; phase 5 drawing/commands |
| Simulation storage | 13,724 | 8,895 | 1,474 | Phase 2 (#716) |
| Save/load | 13,388 | 8,716 | 1,311 | Phase 3; pool/map chunks & afterload in phase 2; `gamelog_sl` in phase 4 |
| Script API | 14,908 | 10,470 | 1,310 | Phase 3 (pool APIs in phase 2); GUI in phase 5; VM shims in phase 6 |
| Network | 12,713 | 9,423 | 1,008 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,803 | 403 | Phase 3; profiling in phase 4; GUI/drawing resolvers in phase 5 |
| Support | 21,617 | 19,828 | 578 | Phase 4 |
| Graphics and viewport | 10,985 | 10,945 | 26 | Phase 4 |
| Data tables | 17,295 | 12,787 | 54 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,567 | 665 | Phase 5 |
| Platform | 11,941 | 11,933 | 2 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | Phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,139 | 3,911 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 12,112 | Each side's owner; final exit |
| **Source total** | **284,355** | **210,136** | **26,216** | **236,352 compiled (+18,715 tools/ABI + 857 `COMMAND_SOURCE` = 255,924)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 3: readers (#669) | 1 first-wave PR left (#1227 PR 4) | It merged; pool-waiting owners named in #716; phase-3 exit deep check passed | **Current** |
| 2 | Phase 2: storage (#716) | All pools + pool save/load/afterload + second-wave script APIs + #736 pool fixtures + `COMMAND_SOURCE` (#634), then map (#565) | Rust owns every pool and map; no Rust-used field behind a native service | **Started** (#1267 merged) |
| 3 | Phase 4: support | ~31,900 lines (support, graphics/viewport, `gamelog_sl`, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next after phase 3; ask [ADR 0044](adr/0044-supported-targets-no-releases.md) Emscripten question first |
| 4 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)) | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 5 | Phase 6: vendored & final retirement | 52,831 vendored + remaining glue/tests/VM shims | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint): re-enqueue the one open PR, dispatch the ready queue (phase 3 first) under the implementer limit the user gives the new session, and start planners for the ready-to-plan entries as agent slots free ([slots](team.md#slots)).
2. Finish phase 3's last first-wave PR and run phase 3's exit all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every Phase-2 pool brief (#638, #906, #637/#497, #717, #656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and Phase-3 `*-fixture.hpp` headers inside the pool port.
4. Before planning phase 4, open the Emscripten `question` issue ([goal and phases](planning.md#goal-and-phases)).

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 3 fills slots first; phase 2 fills any slot phase 3 has no ready entry for ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Dispatched in the session that began at 06:00Z on 2026-12-22, ten minutes apart; state is on each PR and in root's #3 status comment: **#1227 PR 4** ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1227#issuecomment-7919204724); phase 3's last first-wave PR, closes #1227), **#637 PR 1** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/637#issuecomment-7907069431); closes #497), **#906 PR 2** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/906#issuecomment-7920298038); closes #906) and **#638 PR 2** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7921937826); `objects-console.cpp` stays for phase 5, recorded on #736).

Planned, reviewed and ready for the next free slot:
1. **#638 PR 3** (the goal, story-page, story-element, league-table and league-element pools with their five chunks; 250–320; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7939439559)). It and #638 PR 2 share the pool view and the operations for a pool with no C++ shell; whichever merges first builds them, in [this form](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7940226012).
2. The tools batch **#1324** (about 300 changed lines; [answers](https://github.com/fetch-laboratories/openttd-rust/issues/1324)).

Planned and reviewed; each waits for #638 PR 2 or PR 3, whichever merges first:
3. **#634 PR 1** (the cargo-packet, cargo-payment and road-stop pools with `CAPA`, `CAPY` and `ROAD`; 250–330; not beside #656 PR 2; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-7939893746)).
4. **#638 PR 4** (the depot and sign pools; 170–220; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7940226012)).

Planned and reviewed; each waits for #637 PR 1 (#1328):

5. **#637 PR 2** (`table/engines.h` and `order_sort`; the order of tied sort keys reaches no multiplayer, save or mod, so no user question; [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/637#issuecomment-7942392280)).
6. **#638 PR 5** (#1058: the `CargoSpec` array, its defaults and publication; 120–140; after #1327 and #1328, not beside #634 PR 1; [plan review](https://github.com/fetch-laboratories/openttd-rust/issues/1058#issuecomment-7942869117)).

Ready to plan (in order):
- **#656 PR 2** (dispatched after #634 PR 1 merges); **#634 PR 2** (the station record) once its PR 1 is in review.

Queued behind other work (plan when the predecessor is in review):
- **#1320** (the NewGRF sound bodies #1227 leaves in C++) and **#1321** (settings descriptors and tables, with the settings leaves pool ports leave), with phase 4's owners when phase 4 is planned.
- **#907 PRs 2–4** (groups after #637 PR 1; `PLYR` and the face; conversions; #907 PR 1 is merge 266), and **#656 PRs 3–5**, each planned when its predecessor is in review.
- **#635** (towns/industries, after #638 PR 1); **#565** (map remainder, last in #716).

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **Tools batch:** opened at the merge-263 stocktake as **#1324** (stale-anchor check before `simulate --instructions` runs its games, the inventory regressions of merges 256 to 263, retiring the eleven merged [cleanup records](rust-migration.md#cleanup-records) files), planned.
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Full Steering 44 audit findings and metrics live in [steering log](history/steering.md). Active actions for root on resume:

1. **#1279** (#1277) and **#1280** (#1170) are merged on `rust-migration` (neither touched `.github/workflows/`); monitor their metrics at Steering 45.
2. Fill slots from the [ready queue](#ready-queue) under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md) (standing limit: two implementers; the user lifted it to four for the session of merges 256 to 265, and again for the session that began at 06:00Z on 2026-12-22).
3. Keep `sleep` polling out of root and child commands (#939), and avoid running an all-member deep check beside four implementers.

Provisional for Steering 45 to judge:
- **#1170** and **#1277** on their numbers once fixes land.
- **Phase-2 ports #2 and #3:** line-by-line fidelity audit after `#1267` (`docs/skills/steer/SKILL.md`).
- **#1283 (the #1278 tools batch):** verify `#1077` closed, `ship_yapf.rs:1550` fixed, and `fiat-crypto-0.3.0` notice preserved.
- **Merges 238 to 255:** 18 tools, CI and cleanup merges with no port (fork C++ +241, tooling +3,289); judge their cost against the port pace they bought.
- **Phase-2 #736 fixture retirement & rebuild reach:** verify pool ports retire existing `tools/` C++ probes and `*-fixture.hpp` headers rather than adding shims.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-3 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1324 (tools batch for merges 264 to 275), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #860 (process record), #1058 (`CargoSpec::array`, planned as #638 PR 5).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request at 00:45Z on 2026-12-22, at merge 265 (`dd63c22730`). The session ran from 08:13Z on 2026-12-21 with the implementer limit lifted to four and merged ten ports with zero rollbacks.

No agent or job is running and the merge queue is empty. The user's 18:05Z instruction to launch no more implementers was for that session (root's reading): a new session dispatches under the limit the user gives it. Live state is root's [status comment on #3](https://github.com/fetch-laboratories/openttd-rust/issues/3#issuecomment-6841013328); a new root resumes from `gh pr list` and each PR's status comment.

| Work | State | Next action |
| --- | --- | --- |
| **#907 PR 1** (company record and `CompanyPool`; PR #1326, ready, head `71f79d1c2d`; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/907#issuecomment-7908586008)) | All five review reports accepted and Quick validation passed at head. Its merge-group [run 50931785441](https://github.com/fetch-laboratories/openttd-rust/actions/runs/50931785441) failed on Windows (x64) alone: two `auth` and `builder` evidence tests, in code the PR does not touch, timed out at 120 s and the next took 116 s, which reads as a runner stall (unproven). GitHub removed it from the queue. Implementer stopped; its worktree `t3-1250f2d7-9c06747d99374a98` is clean and pushed | `python3 tools/ci.py enqueue 1326`, then `queue-wait`; if the same Windows tests fail again, find the cause before a third try. On merge (266) record the 2016 play save's counts: head 12,692,122,736 Ir against base 12,725,078,866 (−0.26%) |
| Planned queue (4 entries) | Plans and rulings on issues; nothing dispatched | Dispatch in [ready-queue](#ready-queue) order, phase 3 first |
| Platform cadence | Passed at merge 265 (run 50902486314) | Next at merge 275 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts taken at merge 263, with no tip profile; anchors at m235 (`674fbd1dbc`) stale by a host library update | Quiet speed pass to re-anchor, in a window with no implementer building; next stocktake after merge 275 |
| Phase-3 exit | 1 first-wave PR left (#1227 PR 4) | When #1227 PR 4 merges: name pool-waiting owners on #716, then the all-member deep check with no more than two implementers building |
| Running jobs and CI | None; base CI is green at the tip | None |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/retained-network-693`.
- Preserved worktrees/branches: `t3-f6bd08df`, `t3-f4cf7a0b`, `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, `t3-431c84b4`, `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`.
