# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

At merge 227 (`a503eead70`) on 2026-12-18, 21 running hours after merge 215 (`c24a7b4f0c`). Zero rollbacks since merge 32. The last three platform cadences read `unbuilt` (after merges 214, 221 and 226): no hosted runner took the macOS arm64 jobs and every other job passed, so no macOS build has passed since before merge 214 ([#1134](https://github.com/fetch-laboratories/openttd-rust/issues/1134#issuecomment-7837193118)).

- **The cleanup stage has exited.** #893 closed on its [all-member deep check at merge 210](https://github.com/fetch-laboratories/openttd-rust/issues/893#issuecomment-7835102575): no difference between the games and no candidate fault (soak 568 of 569, sanitized 477 of 486 with the other 9 explained on #1241, threaded 6 of 6, TSan 6 of 6, multiplayer 3 of 3).
- **Fork C++ is 259,956 lines**, 3,244 fewer than at merge 215 (−154 per running hour, against −53 in the interval before). Original C++ retired is 70,045 of 284,355 (24.63%, +3,905, +186 per running hour); simulation 42,272 of 61,148 (69.13%). With the 857 candidate-compiled lines embedded in `COMMAND_SOURCE`, the candidate compiles or is checked by 260,813.
- **Phase 3 has merged twelve ports** since merge 204 (#1244 to #1251, #1253, #1254, #1260, #1263). The readers' areas now hold 2,214 remaining original lines of NewGRF (4,550 at merge 200), 9,538 of save/load (11,946) and 11,555 of script API (12,512).
- **Ports against their plans, this interval:** #1260 removed about 227 net lines against 150 to 210, #1254 493 against 420 to 500, #1263 about 611 against 540 to 660, and #1253 242. The six ports resumed or started on 2026-12-18 took 1.1 to 5.4 hours from dispatch to merge.
- **Phase 2 is planned** in [a comment on #716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431), and its first wave is in the [ready queue](#ready-queue).
- **Tooling grew by 3,224 code lines**, as much as fork C++ fell. Merges 218 to 221 (#1255 to #1258, the lint ratchet of [ADR 0058](adr/0058-microsoft-rust-guidelines-and-ratchet.md), `rust/openttd-core` and the workspace tooling) are in that figure with the ports' scenarios.
- **Review fixes after the first report**, counted by `retrospective.py found-by` over the eight reviewed PRs of the interval: 57 commits, 41 with a `Found-by:` trailer and 16 without, which are mostly records, growth-record and lint commits. #1255 to #1258 merged with no review report. #1222's numbers are steering 44's to judge.
- **Implementers:** four for the session of 2026-12-18 (the user).
- **Not measured at this stocktake:** paid CI per merge (`$0.719` at merge 200), slot-time shares and preflight (#1170).
- `python3 docs/skills/steer/issues.py` reads `67 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`. Near-full reproduction is not met. The exclusion conditions were not re-checked issue by issue.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 5, `--no-renames` against the pin, cached by revision).

| Measured quantity | Merge 215 | Merge 227 | Change |
| --- | ---: | ---: | ---: |
| Original C++ remaining | 218,215 | 214,310 | −3,905 |
| Fork source glue, including generated records | 26,470 | 26,885 | +415 |
| Compiled source and generated records C++ | 244,685 | 241,195 | −3,490 |
| Tracked tools C++ evidence | 14,714 | 15,015 | +301 |
| ABI-generated non-record C++ evidence | 3,801 | 3,746 | −55 |
| Measured fork C++ series | 263,200 | 259,956 | −3,244 |
| Historical regex exports / callback slots | 1,598 / 2,065 | 1,695 / 1,991 | +97 / −74 |
| Shared-accessor / rebound-callee / orphan-export baseline rows | 14 / 49 / 11 | 12 / 46 / 11 | −5 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) / reference-only recipes | 857 / 344 | 857 / 344 | 0 |
| Rust `.rs` code lines / oracle text | 226,211 / 25,092 | 239,894 / 25,087 | +13,683 |
| Tooling code lines | 99,982 | 103,206 | +3,224 |

The census by source area at merge 200 and the phase that removes each is in [Phases](#phases).

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. No retained profile loads a NewGRF or runs a script, so the sprite-group evaluator's cost and #1160's ScriptList iteration cost are unmeasured ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139)). The next all-member deep check is at phase 3's exit; #503 deep checks otherwise remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`, which reads every Rust file of the game crates. The streams are closed at their end states; the rows are kept to show what the ports add. The missing comment lines rose by 78 and the long signatures by 3, all exports: each PR's porting review accepted its own.

| Stream | Inventory | Merge 215 | Merge 227 |
| --- | --- | ---: | ---: |
| #734 | Rust files / lines of the game crates | 442 / 301,553 | 492 / 320,831 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 342 | 420 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 512 | 527 |
| #734 | Transparent wrapper types / named constants | 471 / 3,754 | 491 / 3,973 |
| #734 | Literal sites standing for a named value | 0 | 0 |
| #734 | #892's production assertion macro sites at run time, with compile-time `assert!` beside them | 0, with 24 | 0, with 25 |
| #735 | Functions over seven parameters (exports, helpers, commands) | 42 (42, 0, 0) | 45 (45, 0, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 27 / 4 | 0 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,714 / 4,731 | 15,015 / 4,671 |
| #738 | Rule corpus lines, without `docs/workflow-lessons/` | 4,426 | 4,502 |

The `too_many_arguments` rows fell from 27 to 0 because they were stale, not because the check went: the ledger keeps a row until someone rewrites it, and the functions those rows named had been given argument structs before merge 215 (`World::clear_area` and `World::level`, for two, were no longer in `landscape_cmd.rs`). #1255 rewrote `migration/clippy-debt.json` from a fresh measurement, which found none. The lint is still in the ratchet's list at its threshold of seven: on 2026-12-18 root added a scratch eight-parameter function and the ratchet refused it (`debt growth: ... too_many_arguments ...: [8] exceeds []`). The file now holds 2,480 rows and 7,569 diagnostics over seven lints (`undocumented_unsafe_blocks`, `allow_attributes`, `allow_attributes_without_reason`, `semicolon_outside_block`, `missing_debug_implementations`, `missing_safety_doc`, `disallowed_macros`). Clippy applies `too_many_arguments` to Rust-ABI functions only, so the 45 `extern "C"` exports never have a row; the code-standards inventory is what counts them. The long signatures are all exports, which [porting](porting.md#design-faults) allows as positional shims; the compile-time assertions are the original's `static_assert`s.

Counting commands:

- **#734:** `python3 tools/code-standards-inventory.py [--head REV]` for the tree; its `Assertion macros` line gives #892's sites, run-time and compile-time apart. `--gate origin/rust-migration` refuses new residue in any Rust file of the game crates.
- **#735:** the inventory's functions-over-seven-parameters figure, and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy row:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `wc -l` of `tools/shared-accessor-baseline.txt`, `tools/rebound-callee-baseline.txt` and `tools/orphan-export-baseline.txt`, and `migration/clippy-debt.json` (a row is a `sites` key, its diagnostics the length of its list). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|workflow-lessons/)') | wc -l`. `docs/workflow-lessons/` holds a report and guide for other repositories, no rule of this fork.

### Speed

Root's stocktake profiled merge 227 (`a503eead70`, `.local/worktrees/root-stocktake-227`, run `20261218T140240Z-730004`). The counts are measured and the reference's agree with their cached counts, but **the harness refused all seven projections** with `instruction anchor identity mismatch`: the anchors of merge 210 (`.local/speed-pass/20261216-merge210-a9e33ee`, installed by #1239) carry the digests of the `Cargo.toml` manifests, which #1255 to #1258 changed. No build setting changed: [#1266's plan](https://github.com/fetch-laboratories/openttd-rust/issues/1266) found the CMake cache and the Rust build configuration byte-equal, so the counts compare. The projections below are root's, computed from the counts by [the formula](speed.md#instruction-projections) under the merge-210 anchors; they stand until the quiet pass of the tools batch #1266 re-anchors the set.

| Scenario | Candidate Ir (m210, anchor) | Candidate Ir (m215) | Candidate Ir (m227) | Change since m215 | Wall ratio measured (m210) | Projected (m227) | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,639,876,300 | 2,650,334,760 | 2,658,087,426 | +0.29% | 1.1591x | 1.1751x | 1.235x |
| Opus | 24,398,131,357 | 24,530,178,565 | 24,536,990,972 | +0.03% | 1.1978x | 1.2114x | 1.52x |
| Grok | 23,347,080,220 | 23,493,619,072 | 23,500,213,288 | +0.03% | 1.2049x | 1.2207x | 1.52x |
| P1996 | 4,211,126,485 | 4,227,982,977 | 4,230,324,089 | +0.06% | 1.2588x | 1.2703x | 1.52x |
| P2000 | 6,937,992,025 | 6,983,536,367 | 6,988,890,642 | +0.08% | 1.2947x | 1.3137x | 1.52x |
| P2016 | 12,836,488,737 | 12,923,160,163 | 12,929,544,026 | +0.05% | 1.2590x | 1.2773x | 1.52x |
| Drawing (diagnostic) | 2,153,826,759 | 2,153,825,244 | 2,154,031,575 | +0.01% | 1.0046x | | |

No scenario is in its band, and none rose 3% since the previous tip, so nothing is attributed. The twelve merges added at most 0.29% (TGP) and 0.08% on a play save. The ports' own base-and-head counts are in their PRs: #1254 +0.15% on Opus, #1253 +0.001%, #1263 −0.015% on the drawing scenario, each from inlining shifts in bodies the port did not change.

**The original's count is cached by the measurement's identity** (`tools/simulation/instructions.py`), and since #1215 requires two agreeing measurements within 0.25% before serving from cache ([speed](speed.md#instruction-projections)). The anchors' identity covers the candidate's CMake cache, Cargo configuration and manifest bytes as well as the libraries, so any `Cargo.toml` edit trips the guard as a system library upgrade does, and a quiet pass re-anchors. #1266 takes the manifest bytes out of the identity and keeps the root manifest's `[profile]` tables in it. The one measured noise figure for a play save is the 0.031% of a repeated candidate count ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)).

## Course

- Execution order: the cleanup stage, then phase 3 readers, then phase 2 storage with each pool's save/load, then phases 4, 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)).
- Yardstick: net fork C++ removed, counting C++ under `tools/` and `src/tests` ([cost decisions](planning.md#cost-decisions), [ADR 0022](adr/0022-progress-is-net-cpp-removed.md)).
- Limits: [implementer slots](team.md#slots) and the [stocktake cadence](root-workflow.md#cadences).

## Phases

Agent: /root/navigation | Model: gemini-4-neon | Reasoning effort: xhigh | Host: T3-Code

Phase numbers name content; the execution order sets the sequence. Phase 1 (simulation logic) exited at integration 63.

Position at merge 200 (`2dfa4685f9`, `5a7344d099`), measured on 2026-12-11. Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 4: comments, blanks and preprocessor lines excluded, minimal diff, `--no-renames` against the pin; scope is `src/` plus generated records for all platforms, not one executable, plus tracked C++ outside `src/` and generated non-record ABI checks as evidence). Parentheses compare the last navigation, `5f72a9cd03` (merge 164, `e9f655ffc9`), recounted with metric version 4. Areas are accounting buckets; the last column names what removes each.

| Area | Original | Retired (change) | Remaining (change) | Fork glue (change) | Compiled C++ (change) | Removed by |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 38,373 (+33) | 9,051 (−33) | 3,500 (−143) | 12,551 (−176) | Phase 1 has exited; its residue goes with its consumers: drawing functions in phase 5, startup (`openttd.cpp`) in phase 4, facades and other bodies with their phase-2 owners |
| Simulation storage | 13,724 | 3,803 (+2) | 9,921 (−2) | 1,314 (−1) | 11,235 (−3) | Phase 2 |
| Save/load | 13,388 | 1,442 (0) | 11,946 (0) | 1,071 (−1) | 13,017 (−1) | Phase 3, except 4,384 lines of pool and map chunks and their compat tables in phase 2, and `gamelog_sl` (402 lines) in phase 4 |
| Script API | 14,908 | 2,396 (−25) | 12,512 (+25) | 703 (−12) | 13,215 (+13) | Phase 3 (second-wave pool APIs with phase 2); GUI in phase 5; VM and binding shims in phase 6 |
| Network | 12,713 | 3,278 (+6) | 9,435 (−6) | 997 (−78) | 10,432 (−84) | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 6,235 (+11) | 4,550 (−11) | 283 (−1) | 4,833 (−12) | Phase 3; `newgrf_profiling` in phase 4; badge/debug GUI in phase 5 |
| Support | 21,617 | 1,168 (+2) | 20,449 (−2) | 542 (+15) | 20,991 (+13) | Phase 4 |
| Graphics and viewport | 10,985 | 19 (0) | 10,966 (0) | 4 (0) | 10,970 (0) | Phase 4 |
| Data tables | 17,295 | 4,391 (0) | 12,904 (0) | 14 (0) | 12,918 (0) | Each table with its last C++ consumer, in phases 2 to 5 |
| GUI | 52,179 | 422 (0) | 51,757 (0) | 471 (+1) | 52,228 (+1) | Phase 5 |
| Platform | 11,941 | 8 (0) | 11,933 (0) | 2 (0) | 11,935 (0) | Phase 5 |
| Vendored | 55,148 | 2,317 (0) | 52,831 (0) | 0 (0) | 52,831 (0) | Phase 6 |
| Upstream tests and fork test glue | 2,248 | 57 (0) | 2,191 (0) | 4,731 (−10) | 6,922 (−10) | Fork tests with the pools and readers they reach ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md)). Upstream tests go with the code they test; Catch2 goes when the last C++ test leaves |
| Boundary layer | 0 | 0 (0) | 0 (0) | 12,342 (−386) | 12,342 (−386) | Each side's owner; the final exit |
| **Source total** | **284,355** | **63,909 (22.48%, +29)** | **220,446 (−29)** | **25,974 (−616)** | **246,420 (−645)** | |
| C++ under `tools/` | | | | 14,610 (+9) | 14,610 (+9) | With the pools, readers and boundaries each file reaches (#736's classification) |
| ABI-generated non-record C++ | | | | 3,755 (−243) | 3,755 (−243) | With the records and layouts it checks |
| **Fork C++ census** | | | | | **264,785 (−879)** | |
| Candidate-compiled embedded C++ (outside census) | | | | 857 (0) | 857 (0) | `tools/simulation/stations.py:COMMAND_SOURCE` (960 raw lines; compiles into `openttd-rust`); retires with #634 in phase 2 (#736) |
| **Candidate C++ including embedded** | | | | | **265,642 (−879)** | |

Inventory correction from metric version 3 to version 4 (`599a002c90`, `#1197`, `--no-renames` against the pin), apart from retirement: recounting merge 164 (`e9f655ffc9`, published on v3 at `5f72a9cd03`) raises original retired by **+15** (`63,865` → `63,880`: +4 simulation storage, +11 script API), raises source glue by **+2** (`26,588` → `26,590`, upstream tests) and lowers the fork C++ census by **−13** (`265,677` → `265,664`). Recounting earlier endpoints on v4 moves merge 75 by +22 retired / −22 census (`62,769` → `62,791`, `272,700` → `272,678`) and the stop before cleanup by +13 retired / −11 census (`62,150` → `62,163`, `279,755` → `279,744`). Script API's −25 retired since merge 164 is `#1187` removing a fork `AddCargo` dispatch wrapper in `script_stationlist.cpp` and restoring original C++ structure.

Evidence and omitted C++: of the 18,365 counted evidence lines, 17,057 are candidate or shared, 0 are reference-only (`REFERENCE_ONLY_CPP` still names deleted `crypto-vectors.cpp`) and 1,308 are unresolved (included conservatively in `candidate_cpp_upper_bound`; all classified on `#736` as retained boundary evidence). Outside the census, candidate-compiled `COMMAND_SOURCE` (857 code lines) is tracked above, beside 16 `probe.body(` extraction sites (unchanged) and **344 code lines of reference-only oracle recipes** (`tools/oracle-recipes/*.patch`, +3 from 341, compiled only against the pinned original). The boundary has 1,552 textual exports (+41) and 2,052 callback slots (−136). Raw `rust/` has 245,454 code lines (+6,059 from 239,395 recounted on v4): **220,329 `.rs` code lines** (199,549 in module files, 20,780 in test-named files), **25,092 `.txt` oracle and notice lines** and 33 `.toml` lines (#1221 splits these in `port-metrics.py`). Tooling has 95,263 code lines (+6,776). Simulation retired is 42,176 of 61,148 (68.97%, +35).

Rates are per running hour ([who decides](../AGENTS.md#who-decides)), counted between code endpoints from `git log --all --format=%at`, with every endpoint recounted on metric version 4. An hour on a boundary counts in both periods, so periods sum to more than totals. Every period through merge 75 ran on the earlier hardware and every period since merge 75 ran on the [hardware](rust-migration.md#hardware) of 2026-11-23, so comparisons across merge 75 span that hardware change. Unfinished Rust lines are every unfinished `.rs` file under `rust/openttd-kernels/src/` (both workset and outside-workset files, from `code-standards-inventory.py --worksets --head REV`).

| Period | Running hours | Original retired (per h) | Fork C++ census change (per h) | Total unfinished Rust lines (fall per h) | Merges (per h) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fork start to stop before cleanup (`e800717540`, earlier hw) | 339 | +62,163 (+183) | −4,611 (−14) | | |
| Cleanup to merge 75 (`00494f6c23`, earlier hw) | 140 | +628 (+4) | −7,066 (−50) | 110,224 | |
| To merge 89 (steering 37/38, 2026-11-23 hw from here) | 24 | +119 (+5) | −2,058 (−86) | 104,215 (250) | 14 (0.58; 7 passes) |
| To merge 97 (steering 39) | 16 | +111 (+7) | −761 (−48) | 96,658 (472) | 8 (0.50; 6 passes) |
| To merge 110 (steering 40) | 22 | +203 (+9) | −1,021 (−46) | 87,874 (399) | 13 (0.59; 5 passes) |
| To merge 120 (steering 41) | 15 | +161 (+11) | −1,179 (−79) | 74,284 (906) | 10 (0.67; 6 passes) |
| To merge 131 | 15 | +31 (+2) | −402 (−27) | 66,005 (552) | 11 (0.73; 6 passes) |
| To merge 143 | 13 | +67 (+5) | −416 (−32) | 53,832 (936) | 12 (0.92; 9 passes) |
| To merge 155 | 15 | +165 (+11) | −627 (−42) | 41,580 (817) | 12 (0.80; 11 passes) |
| To merge 164 (last navigation, steering 42) | 8 | +232 (+29) | −550 (−69) | 32,631 (1,119) | 9 (1.13; 8 passes) |
| To merge 179 (all 413 Rust files finished; phase 3 planned) | 12 | −5 (0) | −239 (−20) | 0 (2,719) | 15 (1.25; 11 passes) |
| To merge 191 (closure sweeps S1–S5, F6a/b, M4 A & S2b) | 13 | +31 (+2) | −573 (−44) | 0 (closure) | 12 (0.92; 7 closure) |
| To merge 200 (M4 S1–S3b & Z, S6, M1, #1215, #1219) | 8 | +3 (0) | −67 (−8) | 0 (closure) | 9 (1.13; 7 closure) |
| **Since last navigation (m164–m200)** | **31** | **+29 (+1)** | **−879 (−28)** | **−32,631 (1,053)** | **36 (1.16)** |
| **Cleanup stage so far (`e800717540`–m200)** | **290** | **+1,746 (+6)** | **−14,959 (−52)** | | |
| **Whole history** | **628** | **+63,909 (+102)** | **−19,570 (−31)** | | |

What set the rate since merge 164 (measured from the 36 merges and their PRs, under four implementers lifted by the user for the 2026-12-10/11 session):
- **File passes finished twice as fast as projected.** All 32,631 unfinished Rust lines (including the 56 outside-workset files) fell to 0 in 12 running hours (2,719 lines/h against 1,119/h in m155–164 and the 27-hour projection). Eleven of 15 merges were passes (0.92/h, median 3,140 changed lines, median lead time 1.32 h, mean 4.00 review reports and 4.45 review-fix commits); the outside-workset test and vocabulary files batched cleanly (`#1180`, `#1182`, `#1186`, `#1193`).
- **Closure ran at 1.00 merges/running hour (21 merges in 21 hours), slowed in m180–191 by shared-file sweeps and preflight contention.** Sweeps S1–S5 touched 54 to 105 files across shared C++ headers (rebuilding 177–377 objects on merge), with median closure lead time 3.49 h, mean 8.29 review-fix commits, 33 of 79 full preflights failing (42%), and 153 minutes waiting on the clone's two build slots. In m192–200, M4's Rust-only site PRs rebuilt 0 C++ objects on disjoint worksets, dropping lead time to 1.46 h and review-fix commits to 3.43 (1.13 merges/h). Across all 36 merges, review load stayed low at 3.52 reports and 5.00 review-fix commits per game-code PR (ADR 0051).
- **Preflight and tooling overhead remain heavy.** Since `#1171` merged, 171 full preflights took 1,154 job-minutes plus 180 slot-wait minutes (median 395 s, 59 failed: 21 Rust at 53 s median, 38 non-Rust at 523 s median / 312.5 job-min). Tooling grew by +6,776 code lines (+3,550 in m192–200 for `deep --continue`, port-metrics caching and tests), nearly eight times the −879 fork C++ census fall in the same 31 hours.
- **Cleanup horizon:** 3 serial PRs of `#1190` (M1b, M3, M2; about 3–5 running hours) plus the quiet speed pass and `#893` exit evidence (11–18 running hours with implementers held off) leave about **15 to 23 running hours** before phase 3's first port dispatches. Pre-cleanup ownership ports retired 183 original lines/h on the earlier hardware (about 1,200 running hours for the 220,446 remaining original lines, still not a forecast: no port has run under the current review and standards rules, and GUI, platform and vendored areas have no measured pace).

| Order | Stage | Size now | Exit (end state) | Status |
| ---: | --- | --- | --- | --- |
| 1 | Cleanup | #734: 421 of 421 Rust files finished (292,970 raw lines, 0 unfinished); #892 at 0 runtime assertion sites; #997 closed; #735 at 42 export-only long signatures (0 helpers, 0 commands); #736 at 14,610 tools C++, 4,731 fork test glue, and 857 candidate embedded C++ (`COMMAND_SOURCE`), all classified with retiring owners; #737 and #738 closed. Remaining: **#893**'s deep check | #1190's M1b, M3 and M2 merged (closing #734, #735, #892 and #500 on the inventories) and #893's coverage, seeded-fault pilot and all-member deep check read and findings handled under [deep checks](deep-checks.md#policy). #736's classification holds (no movable file remains). Read each end state from the code and inventories, not from issue state | Code finished at merge 210; only #893's deep check is left |
| 2 | Phase 3: readers (script API, NewGRF, save/load outside pool chunks) | Planned in full on #669: 419 files (38,467 lines at m177), 21,953 in phase-3 owners (after `#1201`'s ruling moved 402 lines of `gamelog_sl` to phase 4 and the user moved 5,521 lines of networking to phase 5) and 16,514 in later phases (4,384 pool/map chunks phase 2, 550 phase 4, 10,523 network, GUI and platform phase 5, 1,057 VM shims phase 6). First wave: 5 reviewed first-PR plans (`#1192`, `#573`, `#1201`, `#1194`, `#1200`; 3,990–5,200 net C++), the reviewed first PR of `#1242` (S3, no-pool afterload, ~1,070 in two PRs) and 2 body-counted owners still to plan (`#1227`, F2, 425–830; `#1243`, A5's first-wave part, 225–345) | First wave merged and every owner waiting on a pool named in that pool's phase-2 record. Every remaining body in these buckets has a named later owner (VM shims phase 6, GUI/platform phase 5, `gamelog_sl`/`newgrf_profiling` phase 4, pool chunks/afterload/second-wave scripts phase 2). All-member deep check at phase-3 exit ([ADR 0017](adr/0017-deep-checks-on-request.md)) | Current; first wave being dispatched since 2026-12-17, while #893's deep check finishes |
| 3 | Phase 2: storage, each pool with its save/load chunks, afterload conversions and second-wave script APIs, then the map | 11,235 compiled lines in storage, 4,384 save/load chunk lines, ~2,200–2,600 pool-specific afterload lines (S3 split), second-wave script APIs (A2, A3, A5 lists), logic residue assigned to pool owners, record field routes in the 12,342-line boundary layer, and 857 embedded `COMMAND_SOURCE` lines (#634) | Rust owns every pool's records, slots, allocation, iteration, lifetime, save/load and afterload, then map allocation and remaining map bodies; no Rust-used field behind a native service | Queued; placement in [reader and pool placement](design/reader-pool-placement.md); root plans in full once phase 3's last first-wave owners are dispatched |
| 4 | Support | About 32,500: support 20,991, graphics and viewport 10,970, `gamelog_sl` (402) and `newgrf_profiling` (148), plus their data tables and startup | As in [planning](planning.md#goal-and-phases) | #3; planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |
| 5 | GUI, drawing, networking and platform | About 74,600: GUI 52,228, platform 11,935 and network 10,432, plus simulation/reader GUI and data-table drawing. `#730`, `#1199` and `#668` hold reviewed plans for 5,521 of the network lines | As in [planning](planning.md#goal-and-phases) | As phase 4 |
| 6 | Vendored and final retirement | Vendored 52,831, plus whatever boundary, test, VM shim and evidence C++ remains | Every original and fork-written C++ line retired and candidate native targets removed ([goal and phases](planning.md#goal-and-phases)) | As phase 4 |

Verdict at this navigation (cited at `5a7344d099`):
1. **Goal: holds.** `AGENTS.md:3-4`, `docs/planning.md:5, 18`, the [course](#course) and `/start-development:14` name the same destination: a Rust-only game with every original and fork-written C++ line retired and observable behavior preserved.
2. **Plan: mostly holds; two gaps corrected.** Every remaining line has an owning phase, and phase 3 is now planned in full (`#669`). Two gaps fixed at source: (a) `docs/roadmap.md:256, 342` omitted **A5's first-wave part** (225–345 net lines of no-pool and service-backed script wrappers) from the issues root opens when phase 3 dispatches; (b) `docs/planning.md:15` and `docs/skills/start-development/SKILL.md:36` still carried the spent `#734`-to-phase-3 trigger and a `"when the next phase has no ready owner"` clause that would fire prematurely on phase 3 day 1; both now trigger next-phase planning when the current phase's last wave is dispatched.
3. **Rules: three failures — two corrected now, one handed to Steering 43.**
   - **New port files bypass the code-standards gate (`tools/code-standards-inventory.py:1054, 1062`, `docs/porting.md:112`, `docs/implementer-brief.md:13-22`, `docs/root-workflow.md:40`).** Once `#734` closes, every existing Rust file (421/421) is finished, but `--gate` checks only paths listed in `migration/finished-files.txt`, and `implementer-brief.md` gave a completion checklist only for cleanup file passes, not ownership ports (`#1201`'s plan already omitted `finished-files.txt`). Fixed in `porting.md`, `implementer-brief.md` and `root-workflow.md` (which also scopes `#734`/`#892` stocktake chores to cleanup); `#1221` makes `--gate` check every `.rs` file under `rust/openttd-kernels/src/` directly before phase 3's first port merges.
   - **Provisional 100-line checkpoint floor conflicts with planned evidence PRs (`docs/root-workflow.md:9-10`).** `#1199`'s approved first PR is a ~650-line harness evidence PR (0 net C++ removed), which the literal 100-line checkpoint rule blocked; `root-workflow.md:9-10` now scopes that floor to porting checkpoints and allows a planned C++-free evidence PR on its own merits.
   - **Post-recheck unread fixes (`docs/workflow.md:53`, ADR 0051).** In merges 165–200, **28 of 33 re-checks (85%)** returned `findings to remediate`, landing **25 of 36 PRs (69%)** with commits unread by any reviewer (12 PRs with 38–218 added lines, forcing root to read `#1203`'s diff against ADR 0012 and hold `#893` for a post-merge review of `#1215`). Cause is not established by counts alone; handed to Steering 43 before phase-3 ports rely on ADR 0051.
4. **Metrics: three failures — two corrected in docs, one queued in `#1221`.**
   - `tools/simulation/stations.py:COMMAND_SOURCE` (857 code lines) compiles into `openttd-rust`, not only the pinned original (`docs/roadmap.md:131` misstated it and `docs/roadmap.md:37` omitted it), yet sits outside `candidate_cpp_upper_bound`; reported here separately and queued in `#1221`.
   - `docs/rust-migration.md:154` still described metric version 3 after `#1197` moved `port-metrics.py` to version 4 (updated here), and `port-metrics.py` still lumps 25,092 `.txt` oracle/notice lines into `rust` (`245,454` vs `220,329` `.rs` lines; queued in `#1221`).
   - `#734`'s `lines left` metric (`docs/planning.md:27`) read `0` through all 21 running hours of `#1190` closure; `planning.md:27` now reports remaining closure parts and `#893` until stage exit.
5. **Rate: cleanup pace held and accelerated to the finish** (2,719 unfinished lines/h in m165–179; 1.00 merges/h across closure m180–200; 15–23 running hours left to phase 3). Main measured drags: preflight failures and build-slot waits (34.5% failed, 1,154 job-min + 180 wait-min since `#1171`) and shared-file sweep churn (8.29 review-fix commits/PR in m180–191).
6. **Autonomy: holds.** Zero host-stopped unheld jobs across all 36 merges since `#1169` merged, 0 open PRs, 0 unplaced issues (`issues.py`: `69 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`), 0 merge stops and 0 rollbacks. Residual items (unused `docs/team.md:48` independent-wake check; root reading `#1203`'s diff) go to Steering 43.
7. **Steering and fathoms:**

   | Review or case | Number it aimed at | Then | Since (m165–m200) | Verdict |
   | --- | --- | --- | --- | --- |
   | Steering 37, whole-PR review (ADR 0051) | Reports & fix commits per game-code PR | 7.8 / 11.8 (m66–75) | 3.52 / 5.00; **but 28/33 re-checks had findings, 25/36 PRs landed unread commits** | Load stayed down; unread fixes handed to Steering 43 |
   | Steering 38, sized plans | Median changed lines per pass | 1,890 | 3,140 (final 11 passes), 2,959 (14 closure PRs) | Held |
   | Steering 42, passes finish test modules | New test modules left unlisted | 3 of 15 | 0 unlisted; 421/421 finished | Moved and stayed |
   | Steering 42, post-recheck behaviour rewrites to root | Unread behaviour/operation rewrites after re-check | 1 (`#1160`) | 12 PRs with 38–218 added unread lines (`#1193`, `#1198`, `#1203`, `#1204`, `#1206`, `#1215`, `#1219`, etc.) | Came back / worsened (handed to Steering 43) |
   | `#1070` cold builds (closed steer 41) | Median objects rebuilt per merge | 204.5 (213 at m164) | 176 over the 16/36 merges changing any | Held |
   | `#1103` Rust-check early stop (closed steer 42) | Median Rust-check failure (fail > 120 s) | 80 s | 53.0 s over 21 failures since `#1171` | Held |
   | `#1090` / `#1073` unsafe & records reviews (closed steer 42) | Scoped reviews after re-check (fail > 5 in 10 passes, max 2/PR) | 5 in 10 passes, max 2 | 10 records reviews across 7 PRs; `#1188` alone took 3 (2 with findings) | Watch on `#1188` (Steering 43 checks) |
   | `#1170` preflight (**open** on `#1067`, fix `#1171` m167) | Same-head probe-compile pairs after base merge (fail >= 2 in next interval); share 26.2% | 5 pairs (26.2%) | **2 pairs in m180–191 (`b03fb9b145`, `e720358b98`)**; 6 refusals; 171 runs, 59 failed (38 non-Rust at 523 s), median 395 s, 180 slot-wait min | **Open — failure line crossed** (Steering 43 sends back) |
   | `#1168` idle slot on unregistered job (**open** on `#1067`, fix `#1169` m165) | Host-stopped jobs after unheld turn end (fail >= 1 over >= 10 passes) | 2 (235 min `#1166`) | **0 host-stopped** across 36 merges (1 unheld `da8b5335`, 0 hook refusals, completed 3 min later) | **Open — holding** (Steering 43 checks `da8b5335` & closes) |
   | `#1134` macOS cadence (**open** on `#1067`, sent back steer 42) | Cadences seen by catch-up tick still unbuilt (fail > 1 in 10); failed catch-up runs | 2 (before `#1165`) | **8 of 10 cadences** since `#1165`: 3 passed att 1, 2 caught up & passed (`48594748501` needed 2 ticks after delayed 16:55Z cron; `48751274569` passed), 3 superseded before tick, 0 failed catch-up runs | **Open — 8 of 10 cadences** (Steering 43 judges at 10) |

   Open on `#1067` by cost: `#1170` (26.2% slot time, 1,154 job-min + 180 wait-min since `#1171`), `#1168` (235 idle min, holding at 0), `#1134` (macOS runner shortage, 8/10 cadences). `#1072`, `#1104` and `#1138` (closed by steering 42) need CI/step-log checks left to Steering 43.

Handed to Steering 43, each with its history and the test that settles it:
- **Post-recheck unread fixes under `docs/workflow.md:53` and ADR 0051 before phase-3 ports rely on it.** History: ADR 0025 (2026-11-11, when 1 of 16 re-checks had findings) capped reviews at two stages; ADR 0051 (2026-11-24) made the re-check the final review whatever its disposition and explicitly noted no port has been reviewed this way. In merges 165–200, 28 of 33 re-checks (85%) returned `findings to remediate`, landing 25 of 36 PRs with unread commits (12 PRs with 38–218 added lines, causing root to read `#1203`'s diff and hold `#893` for a post-merge review of `#1215`). Test: audit those 12 PRs' re-check findings and post-recheck commits to separate incomplete stage-1 fixes, fix-introduced regressions and new re-check scope, and count defects that escaped into `rust-migration`; open a fathom case or replace ADR 0051 before phase 3 relies on it.
- **Open fathom cases `#1170`, `#1168` (with `docs/team.md:44-50`'s missed-resume check) and `#1134`, plus `#1090`/`#1073` on `#1188`.** `#1170` hit its failure line of 2 same-head probe-compile pairs in m180–191 while preflight still averages 395 s and 34.5% failure; `#1168` held at 0 host-stopped jobs — check why `da8b5335` bypassed the hook and whether `docs/team.md:48` (skipped on 13 of 14 independent wakes in steering 42) should be removed; `#1134` reaches its 10-cadence mark in two cadences; check whether `#1188`'s 3 records reviews indicate `#1090` or `#1073` returning.

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) (quiet speed pass, M1b, M3, M2, then `#893` exit evidence preceded by the scoped review of `2b78a597a3..5f274f2a48` and `deep --continue` smoke).
2. Place **#1221** (whole-crate code-standards gate retiring `migration/finished-files.txt`, plus `port-metrics.py` candidate embedded C++ and `.rs`/oracle split) at the top of the merge-203+ tools batch so it merges before phase 3's first port.
3. When phase 3's first wave is dispatched, open and plan **A5's first-wave part** (225–345 net lines) alongside F2 and afterload's no-pool part.
4. Plan phase 2 in full from current base once phase 3's last first-wave owners are dispatched, before the ready queue runs dry.

## Cleanup work order

Each stream issue holds its batches, rules, proof and inventory. [Selection](planning.md#selection) ranks cleanup work by stream inventory. File ownership and file-set checks follow [team](team.md#ready-queue-and-pipelining); what a cleanup PR needs to merge is in [integration](root-workflow.md#integration).

Slots: one [implementer slot](team.md#slots) always runs a #734/#735 file pass when one is ready, because the stage exits when the file passes do. With every slot on file passes the lines left fell by 947 a running hour in merges 84 to 89 and by 789 in merges 90 to 96; with file passes at 43% of slot time they rose in merges 76 to 83. Another slot takes, in this order: a defect that fails other PRs' runs, a member of the shared-service family below, and otherwise a file pass of its own chain. Each slot works its own chain of passes, on worksets that do not call the other chains' ([sizing](planning.md#sizing)); the [ready queue](#ready-queue) names the chains. #738 is closed at its end state.

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The batch for merges 204 to 215 was #1231 (#1234, merge 208). The batch for merges 216 to 227 is **#1261** (#1240, #1241's four faults and #1259), opened when #893's deep check was read and in review as #1262. The batch for merges 228 to 239 is **#1266**: the quiet speed pass that re-anchors the speed set, and plan review reports that keep each review. The complexity gate's late failures (three of four failed preflights on 2026-12-16) belong to #1170's case.
2. **The shared-service family:** complete. Merged through merge 179 (#982, #1001, #1005, #1008, #995, #1006, #1033, #1020, #1028, #1011), and #1256 (`e55e14dc79`, merge 219) closed #998 with host-buildable `rust/openttd-core` and multi-crate workspace tooling.
3. **#734/#735 file passes.** Complete at merge 179 (421 of 421 Rust files finished; #1175 F6a/F6b merged at merges 180 and 183, and #1196 speed repair at merge 189).
4. **#736 test evidence.** No transfer remains; the classification table in #736's body closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)). Console fixtures and Catch2 files reaching live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers; 33 files (3,909 lines) of retained boundary evidence leave with their boundaries; `aircraft-range.cpp` retires with #656, `src/tests/train.cpp` with #725/#656, and `script-list-comparison.cpp` with the script API reader.
5. **#734 closure** (#1190) and **merge-200 speed repair (#1223)**. Completed: sweeps S1–S5 (#1202–#1205, #1208), private wrapper fields M4 A, S2b, S3a, S1, S3b, S2a, Z (#1206, #1209–#1212, #1214, #1217; 0 surviving write-to-temporary bugs), S6 (#1218), and assertion form M1 (#1220, closing #997). Also completed, in merges 204 to 211: #1223 (speed repair), #1226 (M1b), M3, M2 and #1236, with #1239's quiet speed pass.

   The three YAPF search-loop copies are #971's and stay; the map slots kept for the tunnel fixture and the link-graph worker are #565's. Closure makes no census of arithmetic sites.
6. **Quiet speed pass and #893 cleanup-exit evidence.** Complete: #1239 anchored the speed set at merge 210, and #893 closed on 2026-12-18 with its coverage, seeded-fault pilot and [all-member deep check](https://github.com/fetch-laboratories/openttd-rust/issues/893#issuecomment-7835102575) read and their findings handled. The cleanup stage has exited.

## After cleanup

Phase 3 is planned in full in [the plan on #669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952), which gives each of the 419 remaining source files of the script API, network, NewGRF and save/load areas (38,467 lines) an owner or a named later phase. Networking (#730, #1199 and #668, 5,521 lines) moved to phase 5 on 2026-12-17 by the user's decision ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)), and `gamelog_sl` (402) to phase 4 by root's ruling, which leaves 21,953 lines in phase-3 owners and 16,514 in later phases (4,384 of pool and map chunks in phase 2, 550 in phase 4, 10,523 of network, GUI and platform code in phase 5, 1,057 of VM shims in phase 6). The user released the first dispatch from waiting on #893's report on 2026-12-17.

First wave: three chains with disjoint state. The five owners below have a reviewed plan of their first PR and root's rulings on their issues, as has #1242.

| Chain | Owner | Net fork C++ removed, counted by its planner | Plan |
| --- | --- | ---: | --- |
| NewGRF | **#1192** F1, configuration, publication and actions | 2,350 to 2,900 | Five PRs. The first moves the loader table into a `*_table.h` header before it adds slots. The fourth moves `GRFConfig` and goes before the save/load parts that read it, and keeps C++ access for the network code |
| Save/load | **#573** S1, the codec | 400 to 500 | One PR, with growth records for about 35 callback slots |
| Save/load | **#1201** S2, chunk handlers of the families with no pool | 690 to 960 | Three PRs, after #573; `gamelog_sl` (402 lines) moves to phase 4 by root's ruling; the third (`NGRF`, `AIPL`, `GSDT` and the script save stream) after #1192's fourth and #1194's second |
| Scripts | **#1194** A4, discovery, configuration and orchestration | 380 to 610 | Three PRs. About 2,600 lines of its files are VM frames and stack conversions that stay for phase 6 |
| Scripts | **#1200** A1, infrastructure script APIs | 170 to 230 | One PR, beside #1194's second and third |

The five come to 3,990 to 5,200 lines.

State at merge 227: #573 (#1246), #1200 (#1251) and #1242 (#1245, #1250) are merged and closed. #1192 has merged four PRs (#1244, #1248, #1254, #1263) and gains a sixth for the sprite-group records ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1192#issuecomment-7842618479)); #1201 has merged two of three (#1249, #1260); #1194 has merged two (#1247, #1253) and its third is in review (#1264); #1227's first of four is in review (#1265). #1243 is not planned yet.

The network owners, held for phase 5. Their plans are reviewed and ruled on, and are read again when that phase is planned:

| Chain | Owner | Net fork C++ removed, counted by its planner | Plan |
| --- | --- | ---: | --- |
| Network | **#730** N1, core, content and discovery | 1,400 to 1,820 | Five PRs; closed draft #731's branch is a reference for the second only. The fourth ends #693's retry allowance. The row of `network_action.rs`'s 14 `session.unwrap()` joins the PR that retires the native-driven entries ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7602428847)) |
| Network | **#1199** N3, admin protocol (with `tcp_listen.h` and `ScriptAdmin::Send`) | 830 to 965 | Two PRs, on their merits: the evidence (about 650 lines), which waits on nothing, and the port (about 4,600 changed lines), after #730's third PR |
| Network | **#668** N2, coordinator, STUN and TURN | 740 to 810 | One PR, after #730's fifth; no real-time waits in CI |

The owners #669 placed in a second wave were sized by a ratio of estimate to envelope, which the planners' counts of two script owners undercut by two thirds. Each is now counted from its bodies, by one agent each and no reviewer, in a comment on #669; the counts change where three of them belong:

| Owner | #669's estimate | Counted | Where it goes |
| --- | ---: | ---: | --- |
| [A2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601538688), world and economy script APIs | 850 to 1,250 | 250 to 390 | Two PRs: town, industry and subsidy after #635; station, airport and company after #634 and #907, which #669 did not name. 688 of its 2,035 lines stay for phase 6 |
| [A3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601568629), vehicle and order script APIs | 950 to 1,500 | 820 to 1,120 | Four PRs: engine after #637, vehicle after #656/#598/#599, order after #906, group after #907 |
| [A5](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601586238), story, text, list, goal and league APIs | 500 to 950 | 300 to 470 | The text encoder with the button, news and viewport wrappers (100 to 150) needs no pool and joins the first wave after #1194's third PR and #1200. The goal, story, league and sign wrappers (125 to 195) read their pools through services already and need not wait on #638. Its station and waypoint lists fold into A2 |
| **#1227** [F2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601670337), remaining feature definitions | 700 to 1,200 | 425 to 830 | **First wave**: no feature waits on a phase-2 record. Four PRs after #1192's second and third; the top 185 lines only after #498 |
| [S3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601623941), afterload and legacy conversion | 1,700 to 2,450 | 3,300 to 3,700 | **Split.** 101 of its statements touch one pool, so each pool port takes its own conversions with its chunks (vehicle 739 lines, town and industry 536, company 383, station 272, engine 141, order 97, small pools 90), and a statement that touches several goes with the last of them. The part that touches no pool is a **first-wave owner**: the 39 map-only conversions (635 lines), the old-savegame reader (243) and the old map fixes (192). `AfterLoadGame`'s own sequence moves last |

The no-pool script bodies the counts found (A2's date, settings, base, industry-type and airport-spec bodies, 25 to 45 lines; A3's cargo and order-rule bodies, about 93) are under [sizing](planning.md#sizing)'s floor alone and ride #1200's PR or the first-wave part of A5. F2 is #1227. Afterload's no-pool part is **#1242** and A5's first-wave part (text encoding, button/news/viewport, and the service-backed goal/story/league/sign wrappers; 225 to 345 net lines) is **#1243**. Phase 3 exits when the first wave has merged and each owner that waits on a pool is named in that pool's record.

Then storage, each pool with its save/load chunks and its afterload conversions, redone from current base with each closed draft's branch as reference (the branches are kept on origin, and each PR records its head and state). **[The phase-2 plan on #716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431)** gives every remaining file of simulation storage and logic and every pool chunk file an owner, with its count at merge 222, and sets the order: #638 with #498 and #1058 (small pools), #906 (orders), #725 with #971 (YAPF) and #717 (link graphs) are ready and touch no record a phase-3 PR moves; #656/#598/#599 (vehicles, reference #714) follow #906's first PR; #634 (stations, reference #700) follows #1227's second and third PRs and #717; #635 (towns and industries, reference #704) follows #638's persistent storage and #1227's first PR; #907 (companies and groups) follows #1194's third PR; #637/#497 (engines) follow #1192's fifth PR; the map (#565's remainder) goes last. #716 tracks the all-pools closure. Each pool brief follows the [reader and pool placement](design/reader-pool-placement.md) design and names the script API bodies and the kept bindings on #734 that wait for it.

## Trackers and exclusions

- #156 (coverage gaps, whose lists are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043), #275 (speed), #724 and #710 (host) stay open trackers. #710 holds [steering 39's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7158594687), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7187324041) and [steering 41's host measurements](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7213331947) (0 lost wakes and 0 approval prompts in merges 115 to 120).
- #1058 owns `CargoSpec::array`, its defaults and its publication in phase 2, queued with the smaller records of #638 and #498; workset 04's growth record for the `CargoSpec` member slots names it.
- #500 closes with #734's closure. #168 and #199 are closed: #565, #717 and #734 own what remained.
- #693: #1015's work traced the `network-protocol-loopback` stalls to a thread race in the original's `TCPConnecter`, which can stay in `Resolving` for ever when its resolver finishes first (#1016, a `deferred-improvement`: neither build changes). The harness bounds its waits and retries a session once on that signature while the candidate's copy of the file is identical to the pinned original's, counting each retry in the run's report; stocktakes read the rate there. The `content-protocol` evidence misses stay open on #693: that scenario runs without network debug output, so its logs cannot show the race. The allowance ends when #730 ports the connecter, in phase 5.
- #503's coverage continuation runs last.
- #1067 tracks the [fathom](skills/fathom/SKILL.md) cases, one checklist line for each, costliest first. Open: **#1170** (preflight at 32.6% of slot time; sent back and restarted by steering 43, keeping #1171), **#1222** (85% re-check findings rate, 78% unread post-recheck PRs, 32% defect-escape rate; opened and started by steering 43) and **#1134** (the macOS catch-up, holding at 8 of 10 cadences since #1165). Closed in steering 43: **#1168** (`0` host-stopped jobs across 36 merges). Steering reads each landed fix's number and closes its case or sends it back.
- #939 lists rules that a script, hook or lint could hold instead of a doc. A candidate joins a [tools batch](planning.md#selection) when its rule was broken in the window just ended, with the count; [steering 43's counts](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7630127192) for merges 165 to 200 are the latest (`Found-by:` misplaced fell `70 -> 0` after #1215).
- #1077 (the C++ free functions that no code calls): its baseline is empty since #1084 deleted the last ten rows. It stays open for [one function the gate passed](https://github.com/fetch-laboratories/openttd-rust/issues/1077#issuecomment-7187265117).
- #940 holds the docs cleanup's follow-ups. Root's rulings are recorded there: a worktree is protected only by its whole folder name, and a deep run ends with its session. Its small fixes ride a tools batch where they share its files.
- #860 lists the development-process changes the user approved: the merge queue ([ADR 0019](adr/0019-merge-queue.md)), the per-merge builds ([ADR 0018](adr/0018-builds-before-every-merge.md)), CI scenario comparison ([ADR 0020](adr/0020-scenario-comparisons-on-ci.md)), direct reviewer and implementer messages, and the wind-down-only checkpoint ([ADR 0026](adr/0026-roadmap-commit-timing.md)).
- #896 (paid CI minutes): #1094 and #1095 merged the changes the user approved on 2026-11-26, and `CI_QUEUE_SAVES_CACHES` is `true`; [steering 43's Blacksmith spend measurement](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7630128171) across merges 165 to 200 is `$0.719/merge` (`$0.707` in steering 41), `$0.000` paid macOS, with `35/35` (100%) cache hits. The simulation shards are on Blacksmith; which jobs run on paid runners is the user's decision ([ADR 0009](adr/0009-paid-runner-assignment.md)).

Excluded, with issue placement read by steering 43 at merge 200 (`70 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`). Their return conditions, near-full reproduction and the fork's publication of release source packages, are not met; steering 43 checked the conditions against the project, not by reading each issue:
- #12, #26, #41, #67, #71 and #83 are behavior improvements deferred until near-full reproduction under #513's original-default setting policy. #513 needs implementation when the first such improvement is accepted.
- #650 (offline vendoring of crates.io dependencies) is a `deferred-improvement`, reconsidered after near-full reproduction or when the fork publishes release source packages.

## Latest steering actions

Steering 43 is the latest, at merge 200 (`2dfa4685f9`). It reviewed merges 165 to 200 and root's 2026-12-10/11 session (`842bc67f`, 33 merges), with five audits (reviews and post-recheck unread fixes, slot time and fathom forensics, line-by-line fidelity of #1179 and #1188, M4 and M1 closure fidelity, and fresh merge-200 Callgrind attribution) in `.local/steering-43/audits/`; detailed findings are in the steering 43 commit message on `rust-migration`. Steering 42's standing rules (test modules finished in passes, record wording editable after acceptance) are in their owning docs and held (0 unlisted test modules; 421/421 finished).

- **Cases (#1067).** Root puts neither open case in a tools batch and makes no rule for it:
  - **Closed on its number:** **#1168** (`0` host-stopped jobs across 36 merges; Stop hook fired and saved `da8b5335` on #1214; idle fell `7.4% -> 0.1%`; `--audit` chunk-reset bug queued in #1221). All closed watches (#1070, #1072, #1073, #1090, #1103, #1104, #1138) held.
  - **Held open (8 of 10 cadences):** **#1134** (`0` unbuilt after a catch-up tick, `0` failed catch-up runs; judge at cadence 10).
  - **Sent back and restarted (`claude-opus-5-5` high, [ADR 0053](adr/0053-a-fathom-takes-no-slot.md)):** **#1170** (preflight is #1 at `32.6%` of slot time; keep #1171, which had `4/4` true refusals and `0` false positives, and diagnose slot-wait before fast/Rust checks, 400 s passing / 523 s non-Rust-failing runs, non-base-merge stale builds `b03fb9b145`/`e720358b98`, and 3 C++ compile escapes to `native`).
  - **Opened and started (`claude-opus-5-5` high, [ADR 0053](adr/0053-a-fathom-takes-no-slot.md)):** **#1222** (`28/33 = 84.8%` re-checks returned findings, `98.7%` from incomplete or buggy stage-1 fixes, landing `28/36` PRs with unread fixes, `30/31` operational commits bypassing root, and `14` escaped defects across `9/28 = 32.1%` unread PRs before phase-3 ports rely on ADR 0051).
- **Direct course corrections landed in docs:**
  - Restored the user's two-round plan-review cap in [`docs/planner-brief.md`](planner-brief.md#plan-review) (lost when `/root/plan-730-2` ran `git checkout --detach` in the shared main checkout before root committed `ab1061b6be` and `8e5103e8e6`), and required `isolation: "worktree"` for planners in [`docs/team.md`](team.md#spawning).
  - Pruned the unused `Missed resumes` rule from [`docs/team.md`](team.md) and its link in [`docs/skills/start-development/SKILL.md`](skills/start-development/SKILL.md) (skipped on `35/53` independent wakes for `0` rescues while #1169's Stop hook holds the invariant).
  - Cleaned up stale duplicate Action 2/3 and badge claims in [`docs/components/newgrf.md`](components/newgrf.md).
- **Work-order issues and corrections:**
  - Opened **#1223** (merge-200 speed repair: `World::asserted` `&dyn Fn` closure spills, build-time `native-assert` `asserting()` ahead of M1b, four cross-CGU `#[inline]` helpers, `#[cold]` on `not_reached*`), ordered **before M1b**.
  - Posted critical M1b corrections on [#1190](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7630126033): **hoist side-effecting `town.rs:2725` `cmd_landscape_clear` out of the assertion** (latent `NDEBUG` divergence in #1220's list), use the corrected **133** eager sites, and fold in the surviving M1/NewGRF/sweep code fixes (including `1188-F1` unbounded `&'a mut` helpers).
  - Expanded **#1221** ([comment](https://github.com/fetch-laboratories/openttd-rust/issues/1221#issuecomment-7630125488)) with steering 43's verified tools fixes (including `deep.py` empty `scenarios: []` latch, `continuation.py` `.cpp.o` hashing, `test-deep.py` 5-run flake, `port-metrics.py` cache validation, `background-wait-guard.py` `--audit` fix, `job-stop-guard.py` `<<<` fix, `compile-check.py` comparison lock, `generate-abi.py`, `test-preflight.py`) and ordered it **before #893's deep run** (retiring root's manual post-merge review of #1215).
- **Fidelity measured:** `0` reachable divergences across 100% of #1179 (`3,075` lines; `0.98/1k` missed / `1.63/1k` total minor), 100% of #1188 (`5,388` lines; `0.74/1k` missed / `0.93/1k` total minor), 100% crate scan of M4 (`23,802` lines; `0.00/1k`), and M1 (`8,814` lines; `0.45/1k` fidelity+rule; steering 42: `0.63/1k` #1167, `0.00/1k` #1160).

For root, on resume, beside navigation's actions in [Phases](#phases):
1. Read **#1170** and **#1222** before the first dispatch, and follow any rule or tool fix their fathoms land (wait for #1222's fix before dispatching phase-3 ports if it is still in flight).
2. Execute the closure tail in the updated [resume checkpoint](#resume-checkpoint) order: **#1223** speed repair -> **#1190 M1b** (with `#1190`'s steering 43 corrections, hoisting `town.rs:2725`) -> **M3** -> **M2** -> **#1221** (may overlap M3/M2 on disjoint files; merges before #893) -> quiet speed pass -> **#893** (small-member `deep --continue` smoke, then coverage, pilot and all-member deep run).
3. Do not dispatch an entry before its stated predecessor merges (`133.7m` lost in `DEP-WAIT` on #1198 during sweeps), and use `mode: "queue"` on `t3_thread_send` (`team.md:35`).

Provisional, for steering 44 to judge:
- **#1170** and **#1222** on their numbers once their fixes land, and **#1134** at cadence 10 (two cadences left).
- **Phase-3 first three ports:** compare each of the first three merged phase-3 ports line by line with the original (`docs/skills/steer/SKILL.md`), and verify ADR 0051 / #1222's fix holds on real ownership ports.
- **Planner worktree isolation & 2-round plan-review cap:** verify `0` shared-checkout HEAD detaches and `0` third-round plan reviews.
- **M1b / #1223 speed outcome:** verify Grok and Opus recover `>= 350M` / `>= 330M` Ir and M1b adds `~0%` overhead.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit, which the user lifts for a session by their usage: four for the session of 2026-12-18.

The four slots at merge 227 hold **#1194**'s third PR (#1264, in review), **#1227**'s first (#1265, in review), the tools batch **#1261** (#1262, in review) and **#725**'s first PR (YAPF with #971's shared loop, dispatched at 14:26Z on 2026-12-18).

**#1271** (a node-list test of #1267 that fails on macOS arm64, the red of the platform cadence at merge 231) is root's own fix at the user's request, in review as #1272; it takes no slot.

Planned, reviewed and waiting, with root's answers to their open questions on their issues. A phase-3 entry takes the slot its predecessor frees; a phase-2 entry fills a slot phase 3 has no ready entry for ([selection](planning.md#selection)):

1. **#1192's fifth PR** (badges and the `newgrf_commons` helpers, 190 to 270 net lines), after #1265.
2. **#1227's second PR** (station and road-stop definitions with the shared `NewGRFSpriteLayout`, 145 to 225), after #1265.
3. **#1201's third PR** (`NGRF`, `AIPL`, `GSDT` and the script save stream, 320 to 380), after #1264; it closes #1201.
4. **#1243's first PR** (script text encoding with the story button, news and viewport wrappers, 125 to 180), after #1264.
5. **#906's first PR** (order lists, `ORDR` and `ORDL`, the codec's Rust struct-list handler, 150 to 200). The vehicles wait on it.
6. **#638's first PR** (persistent storage with `ObjectSpec`, 160 to 210).
7. **The tools batch for merges 228 to 239, #1266** (the anchors' identity without manifest bytes, the quiet speed pass, and plan review reports that keep each review); it is dispatched within its interval, after #1262 merges, since it starts from that branch.

Being planned or still to plan, each when the PR it follows is in review:

- **#1192's sixth PR** (sprite-group records and their pool, 150 to 220), after #1227's second.
- **#1227's third PR** (airports) after its second; its fourth (sounds and the shared spec leaves) waits on #498 in #638's first PR.
- **#725's second PR** (about 900 lines of fixtures), **#906's second** (order backups, `BKOR`, 170 to 230) and **#638's second to fifth**.
- **#717** (link graphs) and **#656/#598/#599** (vehicles), when #906's first PR is in review: `LGRP` uses its struct-list handler, and the vehicle record's order fields follow its order list.
- **#634**, **#635**, **#907** and **#637/#497**, as [the phase-2 plan](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) orders them.

Networking (#730, #1199, #668) is phase 5's ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). The plans cite bodies by file and function and are read again at the base they start from. Root plans the next entry when a dispatch leaves the queue without a planned one ([team](team.md#ready-queue-and-pipelining)); while four implementers run, one planner runs at a time, since every agent root starts counts toward the host's five ([slots](team.md#slots)).

Two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

## Resume checkpoint

Written at the stocktake after merge 227 (`a503eead70`), at 14:45Z on 2026-12-18, with the session running. The merge queue is empty and no merge is waiting for a rollback. Where GitHub is newer than this table, GitHub is right; root's status comment on #3 holds the state between roadmap commits.

| Work | Head | Next action | Jobs and CI |
| --- | --- | --- | --- |
| #1264, AI and Game orchestration (#1194's third PR) | `74fa006afd`, in a fix round after its first reviews | Its implementer's status comment has it. On merge: #1201's third PR and #1243 can start | Its implementer's |
| #1265, house definitions (#1227's first PR) | `4e19212b0d`, in review | Its status comment has it. On merge: #1192's fifth PR and #1227's second, both planned | Its implementer's |
| #1262, tools batch #1261 | `39b5934509`, in review | Its status comment has it. `.local/worktrees/root-893-deep` is its evidence until it merges | Its implementer's |
| #725's first PR (YAPF templates, #971's shared loop) | branch `t3/yapf-search-loop-rust-port`, no PR yet | Dispatched at 14:26Z; the plan is in #725's body | None yet |
| Stocktake after merge 227 | this commit | The speed set needs the quiet pass of #1266 before the harness projects again | None running |

On resume, a fresh agent takes over each open PR from its status comment and branch ([spawning](team.md#spawning)), and root fills the other slots from the [ready queue](#ready-queue). After these, in order:

1. Dispatch the planned entries as their predecessors merge, and plan #1266, #1243, #1192's sixth PR and the later PRs of #725, #906, #638 and #1227 as the ready queue says.
2. Plan #717 and #656/#598/#599 when #906's first PR is in review.
3. Steering 44 compares phase 3's first three ports line by line and judges #1170, #1222 and #1134, with the three unbuilt cadences recorded on #1134.

The platform cadences after merges 214, 221 and 226 read `unbuilt` (macOS arm64 runners); the catch-up reruns the newest at 22:17Z, 02:17Z and 06:17Z. The next cadence is due after merge 231 and the next stocktake after merge 239. Count a check root runs as one of the host's agents, and a stocktake's profile as an implementer slot ([ADR 0013](adr/0013-stocktake-every-12-merges.md)).

The merge-227 stocktake's counts are in `.local/stocktake-227/` and its profile in locked `.local/worktrees/root-stocktake-227`; the phase-2 plan's counts are in `.local/phase2-plan/`. Earlier: `.local/stocktake-215/` with locked `.local/worktrees/root-stocktake-215`, `.local/stocktake-203/`, `.local/winddown-200/`, `.local/stocktake-191/` with `.local/worktrees/root-profile-merge191`, and steering 43's audits in `.local/steering-43/audits/`.

Root's rulings of the session of 2026-12-18 are on their issues and PRs: #1251 and #1259 (suppression records under `expect`), #1250 and #1252 (the seventh TTO engine field), #1201 and #1194 (the order of their third PRs), #1192 (its fourth, fifth and sixth PRs), #638, #906 with #656 and #736, #1227, and #716 (the phase-2 plan). Those of 2026-12-10/11 are on #1172–#1178, #1190, #1196, #1213, #1216, #893, #669, #1192, #730, #1194, #573, #668 and #1199–#1201. Plan review is capped at two rounds ([planner brief](planner-brief.md#plan-review)).

The standing implementer limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)); the user raised it to four for the session of 2026-12-18. The [role table](team.md#roles-and-models) gives each role's model and effort.

`CI_MACOS_HEAVY` is unset, `CI_ON_DEMAND` is `true` and `CI_QUEUE_SAVES_CACHES` is `true`. The hooks of #927 are installed in the shared clone (`python3 tools/git_hooks.py install`).

Flakes and limits carried forward:

- #693: `network-protocol-loopback` stalls are the original's `TCPConnecter` race (#1016); the harness retries once on that signature and counts the retry. `content-protocol` evidence misses remain unexplained (1 reference-side failure in #1198's queue run, passed on retry). Keep `.local/retained-network-693` and the linked artifacts.
- A system library upgrade, or until #1266 merges any `Cargo.toml` edit, trips the speed anchors' identity guard; a quiet pass re-anchors ([speed](#speed)). The guard is tripped now (#1266).
- A child's last report can fail to reach root (#710); a `gpt-6.2-sol` reviewer can stop on a host approval prompt (#710).
- An implementer started at medium effort does not see its host effort; root's spawn message names the model and effort to sign.
- P2000 Callgrind counts carry bimodal `±0.45%` wall-clock load noise (`VideoDriver_Null::MainLoop` → `UpdateWindows()`, [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372)); compare base and head under similar load on one day.
- The push hook refuses a push to `rust-migration` while the merge queue holds an entry (#1088).
- Metric scope completeness stays with #736's end-state inventory. No later phase is selected.

Retained state for housekeeping:

- `/` has 3.1 TB free. Keep the locked `.local/worktrees/root-893-deep` with `.local/893/` (31 GB) until #1262 merges, since #1261 reads them as #1241's evidence; then both are free to go. Keep the locked `.local/worktrees/root-profile-merge210` and `.local/speed-pass/20261216-merge210-a9e33ee` (the anchors) until #1266's pass replaces them, the locked `.local/worktrees/root-stocktake-227` with `.local/stocktake-227/` until the next stocktake's profile, and `.local/phase2-plan/` (cited by #716). `.local/worktrees/root-stocktake-215`, `.local/stocktake-215/` and `.local/counts-1228/` are free to go.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge191`, `.local/worktrees/root-profile-merge179`, and `.local/worktrees/root-profile-merge145` (for #275's clock question); `.local/worktrees/root-profile-merge167`, `-merge155`, `-merge131`, `-merge119` and `root-speed-anchors-179` are free to go. Preserve `.local/speed-pass/` anchors (`20261210-merge179-764d26e`, `20261123-hardware-f80cbaf`), `.local/integration-records/`, frozen runtimes and retained simulation evidence.
- Keep `.local/stocktake-191/`, `.local/stocktake-203/notes.md`, `.local/winddown-200/` and `.local/phase3-plan/` until phase 3's first-wave owners have merged. `.local/stocktake-179/`, `-167/`, `-155/` and `.local/winddown-166/` are free to go.
- Keep `.local/steering-43/` (cited by #1170, #1222, #1134, #1223, #1221, #1190), `.local/steering-42/` (cited by #1170, #1134), `.local/steering-41/audits/` and `.local/steering-40/work/` until those cases close. `.local/steering-39/` and `.local/steering-38/` are free to go.
- Keep `t3-f6bd08df` (three unpushed docs commits), `t3-f4cf7a0b` (`125ea2440a`), `t3-20fec9ce` (private plan), origin `preserve/housekeeping-foundation-6ab9c20e5d`, `.local/worktrees/root-profile-125`, `-119`, `-113`, `t3-a490295e`, dirty/staged trees (`t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`), `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Keep the pinned original unchanged.
