# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot at merge 255 (`1335042631`, 2026-12-21). Zero rollbacks since merge 32. Phase 1 and the cleanup stage have exited; phase 3 is nearing exit (6 first-wave PRs left) and phase 2 has started. Merges 238 to 255 were tools, CI and cleanup work (#1279 to #1311) and no port, so fork C++ rose 241 lines over them; ports resumed at merge 255 with four implementers.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 255 |
| --- | ---: |
| Original C++ remaining / retired | 212,253 / 72,102 (25.36%) |
| Fork source glue (incl. generated records) | 26,899 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,431 / 3,476 |
| Measured fork C++ series | 258,059 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 857 |
| Candidate C++ upper bound | 258,916 |
| Rust `.rs` code / oracle text | 245,600 / 25,331 |
| Tooling code lines | 109,175 |
| Exports / callback slots | 1,693 / 1,834 |

- **Baselines:** 14 shared-accessor hits, 44 rebound-callee, 0 orphan-export (baseline retired by #1297), 19 uncalled-member-export, 0 uncalled-free-function.
- **Closed cleanup inventories (m255):** 405 missing comments (one more than at m237), 425 bare-integer sites, 45 export-only >7-param functions, 0 runtime `#892` assertions (25 const) (`migration/clippy-debt.json`: 1,896 rows / 5,240 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 3's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274). The merge-255 tip profile counts every scenario within −0.22% to +0.50% of its anchor (TGP +0.50%, P2000 +0.29%, the rest under +0.05%), so no projection rose >3% and none is in its band ([speed](speed.md)). The anchors' identity is stale: the host's `libcurl4t64` package updated, so `simulate --instructions` rejects them until a quiet speed pass re-anchors. That pass waits for a quiet host (none while four implementers build); base/head `--pass-count` comparisons need no anchor and go on.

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

| Area (merge 255) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,954 | 3,394 | Phase 2 (#716) for pools/facades; phase 4 startup; phase 5 drawing/commands |
| Simulation storage | 13,724 | 9,093 | 1,359 | Phase 2 (#716) |
| Save/load | 13,388 | 9,538 | 1,284 | Phase 3; pool/map chunks & afterload in phase 2; `gamelog_sl` in phase 4 |
| Script API | 14,908 | 11,188 | 1,109 | Phase 3 (pool APIs in phase 2); GUI in phase 5; VM shims in phase 6 |
| Network | 12,713 | 9,423 | 1,008 | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 1,921 | 428 | Phase 3; profiling in phase 4; GUI/drawing resolvers in phase 5 |
| Support | 21,617 | 19,831 | 575 | Phase 4 |
| Graphics and viewport | 10,985 | 10,946 | 25 | Phase 4 |
| Data tables | 17,295 | 12,822 | 18 | With last C++ consumer (phases 2–5) |
| GUI | 52,179 | 51,634 | 598 | Phase 5 |
| Platform | 11,941 | 11,933 | 2 | Phase 5 |
| Vendored | 55,148 | 52,831 | 0 | Phase 6 |
| Upstream tests & fork test glue | 2,248 | 2,139 | 4,540 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 12,559 | Each side's owner; final exit |
| **Source total** | **284,355** | **212,253** | **26,899** | **239,152 compiled (+18,907 tools/ABI + 857 `COMMAND_SOURCE` = 258,916)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 3: readers (#669) | 1 first-wave PR left (#1227 PR 4) | It merged; pool-waiting owners named in #716; phase-3 exit deep check passed | **Current** |
| 2 | Phase 2: storage (#716) | All pools + pool save/load/afterload + second-wave script APIs + #736 pool fixtures + `COMMAND_SOURCE` (#634), then map (#565) | Rust owns every pool and map; no Rust-used field behind a native service | **Started** (#1267 merged) |
| 3 | Phase 4: support | ~31,900 lines (support, graphics/viewport, `gamelog_sl`, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next after phase 3; ask [ADR 0044](adr/0044-supported-targets-no-releases.md) Emscripten question first |
| 4 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)) | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 5 | Phase 6: vendored & final retirement | 52,831 vendored + remaining glue/tests/VM shims | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint): carry the dispatched entries to merge, dispatch the rest of the ready queue as slots free (phase 3 first) and start planners for #637/#497, #725 PR 2 and #638 PRs 4–5 as agent slots free ([slots](team.md#slots)).
2. Finish phase 3's last first-wave PR and run phase 3's exit all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every Phase-2 pool brief (#638, #906, #637/#497, #717, #656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and Phase-3 `*-fixture.hpp` headers inside the pool port.
4. Before planning phase 4, open the Emscripten `question` issue ([goal and phases](planning.md#goal-and-phases)).

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 3 fills slots first; phase 2 fills any slot phase 3 has no ready entry for ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Planned, reviewed and ready now (dispatched entries are in the [resume checkpoint](#resume-checkpoint)):
1. **#1227 PR 4** (the six override managers to Rust statics, `SoundEntry` and `_sounds`; 100–150; phase 3's last first-wave PR; closes #1227; waits on #1316; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1227#issuecomment-7919204724)).
2. **#717** (link-graph and job pools, the link-graph chunks through #1317's struct-list codec, flow publication; 260–330; waits on nothing; #634 waits on it; [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/717#issuecomment-7919777748)).
3. **#637 PR 1** (engine and engine-renew pools, `EIDS`/`ENGN`/`ENGS`/`ERNW`, staging and old-loader procedures; 430–540; closes #497; after #656 PR 1 merges, since both edit the vehicle table; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/637#issuecomment-7907069431)).
4. **#906 PR 2** (order backups as a Rust pool item with no C++ shell, `BKOR`, `LoadOldOrder`; 200–270; closes #906; after #656 PR 1 merges, which creates the `Consist` it holds; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/906#issuecomment-7920298038)).

Plans predate merges 238 to 255: each spawn message names what those merges moved (`services.cpp` split #1298, `*_ffi.h` table split #1300, `service_table!` #1301/#1310, pool kit #1299, `test_kit` #1305, extracted test modules #1311).

Ready to plan (in order):
- **#638 PRs 2–5** (the `Object` pool, then depot/sign and goal/story/league pools; PRs 4–5 unblocked by #1318), when the planned queue falls to three; **#634** (stations) when #717 is in review.

Queued behind in-flight PRs (plan when predecessor is in review):
- **#637 PR 2** (`table/engines.h`, `order_sort`; its planner establishes whether tied sort keys can reach multiplayer, saves or mods; if so root asks the user under [ADR 0002](adr/0002-original-game-is-the-specification.md)'s platform clause before dispatch).
- **#1320** (the NewGRF sound bodies #1227 leaves in C++) and **#1321** (settings descriptors and tables, with the settings leaves pool ports leave), with phase 4's owners when phase 4 is planned.
- **#907 PRs 2–4** (groups after #637 PR 1; `PLYR` and the face; conversions) and **#656 PRs 2–5**, each planned when its predecessor is in review.
- **#635** (towns/industries, after #638 PR 1); **#565** (map remainder, last in #716).

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **Tools batch:** #1278's batch merged as #1283 (closed #1077 and #940). None opened at the merge-255 stocktake: its window held no port, so no item has a measured cost. The next opens at the merge-263 stocktake, seeded by the four merged [cleanup records](rust-migration.md#cleanup-records) files to retire, the `graphics_new` comment row (`newgrf_act5.rs`, 2 to 3 missing lines since m237), and a stale-anchor check before `simulate --instructions` runs its games (the merge-227 and merge-255 stocktake profiles each ran 25 to 44 minutes before reporting an identity mismatch).
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Full Steering 44 audit findings and metrics live in [steering log](history/steering.md). Active actions for root on resume:

1. **#1279** (#1277) and **#1280** (#1170) are merged on `rust-migration` (neither touched `.github/workflows/`); monitor their metrics at Steering 45.
2. Fill slots from the [ready queue](#ready-queue) under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md) (standing limit: two implementers; the user lifted it to four for the session that began at merge 255).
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
- **Process & maintenance:** #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #860 (process record), #1058 (`CargoSpec::array`, queued with #638/#498).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Running since 2026-12-21 08:13Z with the implementer limit lifted to four for the session; at merge 261 (`0c28147b6f`). Merged this session: #1312 (#1201 PR 3, closed #1201), #1314 and #1318 (#1243 PRs 1–2, closed #1243), #1313 (#1227 PR 3), #1317 (#906 PR 1) and #1315 (#1192 PR 6, closed #1192). Zero rollbacks pending. **The user asked at 18:05Z on 2026-12-21 to launch no more implementers and let the slots clear:** the PRs in flight run to merge and nothing in the ready queue is dispatched until the user says so. Live state is root's [status comment on #3](https://github.com/fetch-laboratories/openttd-rust/issues/3#issuecomment-6841013328); a new root resumes from `gh pr list` and each PR's status comment.

| Work | State | Next action |
| --- | --- | --- |
| **#656 PR 1** (30 scalar vehicle shell members into the records, about 62 service slots, `Vehicle::ShiftDates`; 140–220; first of five; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/656#issuecomment-7915155584)) | Dispatched at merge 261 | #637 PR 1 follows its merge |
| **#638 PR 1** (persistent storage + `ObjectSpec` #498; 160–210) | #1316, in review | #1227 PR 4 follows its merge |
| **#725 PR 2** (YAPF fixtures; about 540; closes #725) | Draft #1319 | Implementer carries it to merge |
| **#907 PR 1** (company record and `CompanyPool`; 100–170; [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/907#issuecomment-7908586008)) | Dispatched at merge 260 | Plan PRs 2–3 when it is in review |
| Planned queue (4 entries) | Plans on issues | Dispatch in [ready-queue](#ready-queue) order as slots free |
| Platform cadence | Passed at merge 260 (run 50843752989) | Next at merge 265 |
| Speed set & stocktake | Stocktake taken at merge 255; anchors at m235 (`674fbd1dbc`) stale by a host library update | Quiet speed pass to re-anchor when the host is quiet; next stocktake after merge 263 |
| Phase-3 exit | 1 first-wave PR left (#1227 PR 4) | When #1227 PR 4 merges: name pool-waiting owners on #716, then the all-member deep check with no more than two implementers building |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/worktrees/root-stocktake-255`, `.local/stocktake-255/`, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/steering-44/`, `.local/retained-network-693`.
- Preserved worktrees/branches: `t3-f6bd08df`, `t3-f4cf7a0b`, `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, `t3-431c84b4`, `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`.
