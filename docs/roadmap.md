# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow this roadmap over conflicting issues; it is the live state of umbrella issue #3. Update it in place ([records](workflow.md#records)): keep forward execution order here, per-issue details on GitHub issues, and historical audits in [navigation log](history/navigation.md) and [steering log](history/steering.md).

## Where the fork stands

Snapshot at merge 237 (`613e35c5f6` / `7caf364b98`, 2026-12-19). Zero rollbacks since merge 32. Phase 1 and the cleanup stage have exited; phase 3 is nearing exit (6 first-wave PRs left) and phase 2 has started.

| Metric (`port-metrics.py --whole-fork`, v5) | Merge 237 |
| --- | ---: |
| Original C++ remaining / retired | 212,262 / 72,093 (25.35%) |
| Fork source glue (incl. generated records) | 26,673 |
| Tracked `tools/` C++ / ABI non-record C++ | 15,432 / 3,451 |
| Measured fork C++ series | 257,818 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | 857 |
| Candidate C++ upper bound | 258,675 |
| Rust `.rs` code / oracle text | 243,543 / 25,325 |
| Tooling code lines | 105,886 |
| Exports / callback slots | 1,723 / 1,847 |

- **Baselines:** 12 shared-accessor, 44 rebound-callee, 11 orphan-export, 19 uncalled-export, 0 uncalled-function, 0 uncalled-free-function.
- **Closed cleanup inventories (zero regression at m237):** 404 missing comments, 530 bare-integer sites, 45 export-only >7-param functions, 0 runtime `#892` assertions (25 const), 0 `too_many_arguments` ratchet rows (`migration/clippy-debt.json`: 2,103 rows / 7,005 diagnostics).
- **Counting commands:** `python3 tools/port-metrics.py --whole-fork`, `python3 tools/code-standards-inventory.py`, and rule-corpus lines via `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|history/|workflow-lessons/)') | wc -l`.
- **Coverage & deep checks:** new gaps go on #156's sub-issues (#1038, #1039, #1040, #1126, #1041, #1042, #1043); next all-member deep check runs at phase 3's exit ([deep checks](deep-checks.md#policy)).

### Speed

Anchored at merge 235 (`674fbd1dbc`, #1274); no scenario is in its band or rose >3% since merge 227 ([speed](speed.md)).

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

| Area (merge 237) | Original | Remaining | Fork glue | Removed by |
| --- | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 8,957 | 3,415 | Phase 2 (#716) for pools/facades; phase 4 startup; phase 5 drawing/commands |
| Simulation storage | 13,724 | 9,099 | 1,357 | Phase 2 (#716) |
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
| Upstream tests & fork test glue | 2,248 | 2,139 | 4,513 | With tested code / pools (#736); Catch2 at last C++ test |
| Boundary layer | 0 | 0 | 12,341 | Each side's owner; final exit |
| **Source total** | **284,355** | **212,262** | **26,673** | **238,935 compiled (+18,883 tools/ABI + 857 `COMMAND_SOURCE` = 258,675)** |

| Order | Stage | Remaining scope | Exit criterion | Status |
| ---: | --- | --- | --- | --- |
| 1 | Phase 3: readers (#669) | 6 first-wave PRs left (#1192 PR 6, #1201 PR 3, #1227 PRs 3–4, #1243 PRs 1–2) | All 6 merged; pool-waiting owners named in #716; phase-3 exit deep check passed | **Current** |
| 2 | Phase 2: storage (#716) | All pools + pool save/load/afterload + second-wave script APIs + #736 pool fixtures + `COMMAND_SOURCE` (#634), then map (#565) | Rust owns every pool and map; no Rust-used field behind a native service | **Started** (#1267 merged) |
| 3 | Phase 4: support | ~31,900 lines (support, graphics/viewport, `gamelog_sl`, `newgrf_profiling`, `openttd.cpp` startup) | Per [planning](planning.md#goal-and-phases) | Next after phase 3; ask [ADR 0044](adr/0044-supported-targets-no-releases.md) Emscripten question first |
| 4 | Phase 5: GUI, drawing, networking, platform | ~74,600 lines (incl. #730, #1199, #668 reviewed network plans, [ADR 0057](adr/0057-networking-moves-to-phase-5.md)) | Per [planning](planning.md#goal-and-phases) | Plan when next |
| 5 | Phase 6: vendored & final retirement | 52,831 vendored + remaining glue/tests/VM shims | Zero C++; native candidate targets removed ([ADR 0001](adr/0001-full-rust-rewrite.md)) | Plan when next |

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint): dispatch the five planned ready-queue entries (phase 3 first) and start planners for #1192 PR 6, #637/#497, #725 PR 2 and #638 PRs 4–5.
2. Finish phase 3's remaining 6 first-wave PRs and run phase 3's exit all-member deep check ([deep checks](deep-checks.md#policy)).
3. Enforce #736 retirement in every Phase-2 pool brief (#638, #906, #637/#497, #717, #656, #634, #635, #907, #565): retire each pool's console probes, Catch2 tests and Phase-3 `*-fixture.hpp` headers inside the pool port.
4. Before planning phase 4, open the Emscripten `question` issue ([goal and phases](planning.md#goal-and-phases)).

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Phase 3 fills slots first; phase 2 fills any slot phase 3 has no ready entry for ([selection](planning.md#selection)). Re-read each plan against current base before dispatch.

Planned, reviewed and ready now:
1. **#1201 PR 3** (`NGRF`, `AIPL`, `GSDT`, script save stream; 320–380 net lines; closes #1201).
2. **#1227 PR 3** (airport/airport-tile definitions; 90–135; implementer reports to root under 100; unblocks #634).
3. **#1243 PR 1** (script text encoding + story button/news/viewport wrappers; 125–180).
4. **#906 PR 1** (order lists, `ORDR`/`ORDL`, Rust struct-list codec; 150–200; unblocks vehicles).
5. **#638 PR 1** (persistent storage + `ObjectSpec` #498; 160–210; unblocks #635 and #1227 PR 4).

Ready to plan (in order):
- **#1192 PR 6** (sprite-group records and pool; 150–220; closes #1192).
- **#637/#497** (engines; unblocked by #1270).
- **#725 PR 2** (~900 lines of YAPF fixtures).
- **#638 PRs 4–5** (depot/sign and goal/story/league pools; #1243 PR 2 goes before both).

Queued behind in-flight PRs (plan when predecessor is in review):
- **#717** (link graphs) and **#656/#598/#599** (vehicles) after #906 PR 1.
- **#906 PR 2** (`BKOR`, 170–230), **#638 PRs 2–3**, **#1243 PR 2**, and **#1227 PR 4** (after #498 in #638 PR 1).
- **#634** (stations, after #1227 PR 3 and #717); **#635** (towns/industries, after #638 PR 1); **#907** (companies/groups, unblocked by #1264); **#565** (map remainder, last in #716).

Phase plans & standing maintenance:
- Full phase plans live on [#669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952) (phase 3) and [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) (phase 2). Phase-5 network plans (#730, #1199, #668) wait for phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Two small porting points wait on `residue/1000-porting-points` ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).
- **Tools batch:** next opens at merge-239 stocktake, seeded by **#1278** (also closes **#1077**).
- **#736 test evidence:** retire pool fixtures inside each Phase-2 pool port; keep #736 updated on any new or moved fixture.

## Latest steering actions

Full Steering 44 audit findings and metrics live in [steering log](history/steering.md). Active actions for root on resume:

1. Read **#1170** and **#1277** before first dispatch and apply any landed tool or rule fix (run bootstrap Full if either edits `.github/workflows/`).
2. Fill slots from the [ready queue](#ready-queue) under [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md) (standing limit: two implementers).
3. Fold **#1278** into the merge-239 stocktake's tools batch (closes **#1077**, fixes `#1271` sibling and `fiat-crypto-0.3.0` notice).
4. Keep `sleep` polling out of root and child commands (#939), and avoid running an all-member deep check beside four implementers.

Provisional for Steering 45 to judge:
- **#1170** and **#1277** on their numbers once fixes land.
- **Phase-2 ports #2 and #3:** line-by-line fidelity audit after `#1267` (`docs/skills/steer/SKILL.md`).
- **#1278 / merge-239 tools batch:** verify `#1077` closed, `ship_yapf.rs:1550` fixed, and `fiat-crypto-0.3.0` notice preserved.
- **Phase-2 #736 fixture retirement & rebuild reach:** verify pool ports retire existing `tools/` C++ probes and `*-fixture.hpp` headers rather than adding shims.

## Trackers and exclusions

Active trackers (details live on each issue):
- **Coverage & verification:** #156 (sub-issues #1038, #1039, #1040, #1126, #1041, #1042, #1043), #503 (deep checks; next at phase-3 exit), #736 (test-evidence retirement).
- **Speed, CI & host:** #275 (speed), #693 (multiplayer/network scenario flakes; allowance ends when #730 ports `TCPConnecter`), #896 (paid CI spend, [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)), #710 and #724 (host reliability).
- **Process & maintenance:** #1067 (fathom tracker; open: #1170, #1277), #939 (rules-to-checks candidates), #1077 (orphan free functions; closes with #1278), #940 (docs cleanup follow-ups), #860 (process record), #1058 (`CargoSpec::array`, queued with #638/#498).

Exclusions (return condition not yet met: near-full Rust reproduction):
- #513 (original-default settings for `deferred-improvement` issues #12, #26, #41, #67, #71, #83) is deferred until near-full reproduction, when the first such improvement is accepted.
- #650 (offline crates.io vendoring, `deferred-improvement`) is reconsidered after near-full reproduction or when release source packages are published.

## Resume checkpoint

Paused at the user's request. Merge queue is empty, zero PRs open, zero rollbacks pending, zero agents running.

| Work | State | Next action |
| --- | --- | --- |
| Open drafts | none | — |
| Planned queue (5 items) | Plans on issues | Dispatch in queue order (phase 3 first), re-reading each plan at current base |
| Ready to plan (4 entries) | Queued | One planner each in queue order |
| Speed set & stocktake | Anchored at m235 (`674fbd1dbc`) | Next stocktake after merge 239 (seed tools batch with #1278) |

Retained state for `tools/housekeeping.py` (remove entries once their owning work closes; retired paths moved to [steering log](history/steering.md)):
- Speed & stocktake: `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, `.local/speed-pass/20261210-merge179-764d26e`, `.local/speed-pass/20261123-hardware-f80cbaf`, `.local/worktrees/root-stocktake-227`, `.local/stocktake-227/`, `.local/worktrees/root-profile-merge191`, `.local/worktrees/root-profile-merge179`, `.local/worktrees/root-profile-merge145`, `.local/integration-records/`.
- Phase & steering evidence: `.local/phase2-plan/`, `.local/phase3-plan/`, `.local/stocktake-191/`, `.local/stocktake-203/notes.md`, `.local/winddown-200/`, `.local/winddown-233/`, `.local/steering-44/`, `.local/steering-43/`, `.local/steering-42/`, `.local/steering-41/audits/`, `.local/steering-40/work/`, `.local/retained-network-693`.
- Preserved worktrees/branches: `t3-f6bd08df`, `t3-f4cf7a0b`, `t3-20fec9ce`, `preserve/housekeeping-foundation-6ab9c20e5d`, `.local/worktrees/root-profile-125`, `.local/worktrees/root-profile-119`, `.local/worktrees/root-profile-113`, `t3-a490295e`, `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, `t3-431c84b4`, `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`, `.local/worktrees/root-docs-72`, `.local/worktrees/profile-after*`.
