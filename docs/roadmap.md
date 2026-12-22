# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot at merge 275 (`8e0ea8ce31`, 2026-12-22). Zero rollbacks since merge 32. Phases 1 and 3 and the cleanup stage have exited; phase 2 is current. Merges 266 to 275 were eight ports, one tools batch and one CI fix in one session with four implementers: fork C++ fell 2,761 lines and Rust's callback slots into C++ fell from 1,632 to 1,465.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 275 |
| --- | ---: |
| Original C++ remaining / retired | 208,057 / 76,298 (26.83%) |
| Fork source glue (incl. generated records) | 25,524 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,757 / 2,968 |
| Measured fork C++ series | 252,306 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 859 |
| Candidate C++ upper bound | 253,165 |
| Rust `.rs` code / oracle text | 261,677 / 26,052 |
| Tooling code lines | 110,696 |
| Exports / callback slots | 1,739 / 1,465 |

- **Baselines:** 14 shared-accessor hits, 40 rebound-callee, 0 orphan-export (baseline retired by #1297), 19 uncalled-member-export, 0 uncalled-free-function.
- **Closed cleanup inventories (m275):** 94 missing comment lines (78 at m263; the 16 new are a counting error but for one lost comment, both on #1340), 409 bare-integer sites, 46 export-only >7-param functions, 0 runtime `#892` assertions (`migration/clippy-debt.json`: 1,896 rows / 5,240 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 2's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274). The merge-275 tip profile counts no gameplay scenario above its anchor: Opus −2.35%, Grok −2.20%, P2016 −1.68%, P1996 −1.31%, P2000 −1.21%, TGP −0.21%, drawing level. So no projection rose and none is in its band ([speed](speed.md)). The anchors' identity is stale after host library updates (`libcurl` at merge 255; the merge-275 report also lists the `libkrb5` libraries), so a profile needs `--stale-anchor` and gives counts without projections until a quiet speed pass re-anchors. That pass is still owed: the user declined it at the 2026-12-22 wind-down, so run it in a window with no implementer building; base/head `--pass-count` comparisons need no anchor and go on.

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

Execution order: phase 2, then phases 4, 5, 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phases 1 and 3 and the cleanup stage have exited; rate history and verdicts live in [navigation log](history/navigation.md).

| Area (merge 275) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,695 | 3,283 | Phase 2 (#716) for pools/facades; phase 4 startup; phase 5 drawing/commands |
| Simulation storage | 13,724 | 8,723 | 1,402 | Phase 2 (#716) |
| Save/load | 13,388 | 7,718 | 1,261 | Phase 3; pool/map chunks & afterload in phase 2; `gamelog_sl` in phase 4 |
| Script API | 14,908 | 10,458 | 1,321 | Phase 3 (pool APIs in phase 2); GUI in phase 5; VM shims in phase 6 |
| Network | 12,713 | 9,417 | 1,014 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,691 | 350 | Phase 3; profiling in phase 4; GUI/drawing resolvers in phase 5 |
| Support | 21,617 | 19,785 | 609 | Phase 4 |
| Graphics and viewport | 10,985 | 10,945 | 26 | Phase 4 |
| Data tables | 17,295 | 12,263 | 56 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,459 | 772 | Phase 5 |
| Platform | 11,941 | 11,933 | 2 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | Phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,139 | 3,579 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 11,849 | Each side's owner; final exit |
| **Source total** | **284,355** | **208,057** | **25,524** | **233,581 compiled (+18,725 tools/ABI + 859 `COMMAND_SOURCE` = 253,165)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 3: readers (#669) | First wave merged (#1227 closed at merge 267); pool-waiting owners [named on #716](https://github.com/fetch-laboratories/openttd-rust/issues/716) | Met; the user moved the deep check to phase 2's exit | **Exited at merge 267** |
| 2 | Phase 2: storage (#716) | All pools + pool save/load/afterload + second-wave script APIs + #736 pool fixtures + `COMMAND_SOURCE` (#634), then map (#565) | Rust owns every pool and map; no Rust-used field behind a native service | **Current** |
| 3 | Phase 4: support | ~31,900 lines (support, graphics/viewport, `gamelog_sl`, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next after phase 3; ask [ADR 0044](adr/0044-supported-targets-no-releases.md) Emscripten question first |
| 4 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)) | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 5 | Phase 6: vendored & final retirement | 52,831 vendored + remaining glue/tests/VM shims | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint): re-enqueue the one open PR, dispatch the ready queue (phase 3 first) under the implementer limit the user gives the new session, and start planners for the ready-to-plan entries as agent slots free ([slots](team.md#slots)).
2. Finish phase 2's pools; its exit runs the all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every Phase-2 pool brief (#638, #906, #637/#497, #717, #656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and Phase-3 `*-fixture.hpp` headers inside the pool port.
4. Before planning phase 4, open the Emscripten `question` issue ([goal and phases](planning.md#goal-and-phases)).

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 2 fills the slots ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Dispatched in the session that began at 06:00Z on 2026-12-22, ten minutes apart; state is on each PR and in root's #3 status comment: **#1227 PR 4** (merged, 267), **#637 PR 1** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/637#issuecomment-7907069431); closes #497), **#906 PR 2** (merged, 268) and **#638 PR 2** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7921937826); `objects-console.cpp` stays for phase 5, recorded on #736), then the tools batch **#1324** ([answers](https://github.com/fetch-laboratories/openttd-rust/issues/1324#issuecomment-7940538666)) and **#638 PR 3** ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7939439559); built on #638 PR 2's branch, and reviewed only after that merges), then **#637 PR 2** (merged, 273), **#634 PR 1** ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-7939893746)) and **#638 PR 4** (#1336; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/638#issuecomment-7940226012)), **#635 PR 1** (#1337; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/635#issuecomment-7951592522)) and **#907 PR 2** ([rulings](https://github.com/fetch-laboratories/openttd-rust/issues/907#issuecomment-7947019332)) **#638 PR 5** (#1058) and **#634 PR 2a** ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-7952494199); built on #1337's branch) and **#656 PR 2a** ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/656#issuecomment-7956823469)). Merged: #637 PR 1 (269), the tools batch (270), #638 PR 2 (271) #1333's Windows test fix (272) #638 PR 3 (274) #634 PR 1 (275), #638 PR 4 (276) and #907 PR 2 (277).

Planned and reviewed:
1. The tools batch **#1340**, next free slot (`content-protocol` misses on the free runners, what a base review covers, a cache for preflight's compiles; [answers](https://github.com/fetch-laboratories/openttd-rust/issues/1340#issuecomment-7957559446)).

Ready to plan (in order):
- **#656 PR 2b** and **#634 PR 2b**, each once its 2a is in review; **#635 PRs 2 and 3** (subsidies with the industry builder; towns) once #1337 merges.

Queued behind other work (plan when the predecessor is in review):
- **#1320** (the NewGRF sound bodies #1227 leaves in C++) and **#1321** (settings descriptors and tables, with the settings leaves pool ports leave), with phase 4's owners when phase 4 is planned.
- **#907 PRs 3 and 4** (`PLYR` and the face; conversions), and **#656 PRs 3–5**, each planned when its predecessor is in review.
- **#635 PRs 2–4** (subsidies and the industry builder; towns; their save and script parts); **#565** (map remainder, last in #716).

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **Tools batch:** **#1340**, opened at the merge-275 stocktake, planned. The Linux half of #1333 waits for the next PR that changes a workflow.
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
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-2 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1340 (tools batch for merges 276 to 287), #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #860 (process record), #1058 (`CargoSpec::array`, planned as #638 PR 5).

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
| Platform cadence | Passed at merge 275 (run 51080623223) | Next at merge 285 ([every 10th](root-workflow.md#cadences)) |
| Speed set & stocktake | Stocktake counts and tip profile taken at merge 275; anchors at m235 (`674fbd1dbc`) stale by a host library update | Quiet speed pass to re-anchor, in a window with no implementer building; next stocktake after merge 287 |
| Phase-3 exit | Done at merge 267; owners named on #716 | None; the all-member deep check is at phase 2's exit |
| Running jobs and CI | None; base CI is green at the tip | None |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/stocktake-275/`, `.local/stocktake-263/`, `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/retained-network-693`.
- Preserved worktrees/branches: `t3-f6bd08df`, `t3-f4cf7a0b`, `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, `t3-431c84b4`, `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`.
