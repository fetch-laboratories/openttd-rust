# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

At merge 237 (`613e35c5f6`, `7caf364b98`) on 2026-12-19, paused at the user's request. Merge 234 (#1272) fixed one Rust test, merge 235 (#1273) updated lint/CI/brief tooling, merge 236 (#1274, closing #1266) updated speed/report tooling and re-anchored the speed set, and merge 237 (#1276) registered Antigravity skills, with zero `src/` or `rust/` game-code change after merge 233 (`81e7d3f95f`). The stream inventories and census below are at HEAD; the speed table is the merge-235 quiet pass (zero game-code diff to HEAD). Zero rollbacks since merge 32.

- **The cleanup stage has exited.** #893 closed on its [all-member deep check at merge 210](https://github.com/fetch-laboratories/openttd-rust/issues/893#issuecomment-7835102575): no difference between the games and no candidate fault.
- **Fork C++ is 257,818 lines**, 2,138 fewer than at merge 227 (−267 per running hour across m227–m233) and 6,967 fewer than at merge 200 (Steering 43). Original C++ retired is 72,093 of 284,355 (25.35%, +8,184 since merge 200); simulation 43,092 of 61,148 (70.47%). With the 857 candidate-compiled lines embedded in `COMMAND_SOURCE`, the candidate compiles or is checked by 258,675.
- **Phase 3 has merged sixteen ports** since merge 204 (#573, #1200, #1242 and #1194 closed). Remaining original lines in the readers' areas: NewGRF 1,921 (4,550 at merge 200), save/load 9,538 (11,946) and script API 11,188 (12,512). Left in the first wave: #1192's sixth PR, #1201's third, #1227's third and fourth, and #1243's two.
- **Phase 2 has begun.** Planned in full on [#716](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431); #725's first PR (#1267) retired the YAPF templates behind one Rust search loop (simulation storage 9,099 remaining original lines vs 9,868 at merge 227; support 19,831 vs 20,359).
- **Slot time, preflight and paid CI (Steering 44, m201–m237, 27 implementer PRs / 6,831.0 slot-minutes):** Preflight is #1 at `32.2%` overall (`33.3%` on 17 ports = `1,863.0 m`: `28.0%` active + `5.3%` slot-wait; 217 full runs since `#1225` took `39.1` job-hours, passing median `574.0 s`, Rust-fail median `434.5 s`), ahead of Builds `24.6%` (`24.1%` / `25.3%` incl. `BASE:BUILD` on ports), Editing `23.2%` (`24.4%` on ports), Queue `7.2%`, Review waits `4.8%`, CI waits `3.9%`, Speed counts `2.6%`, Base updates `1.5%`, Idle `0.4%` (`0` unregistered gaps `>= 60 s`) and `DEP-WAIT` **`0.0%`** (`0.1 m`, down from `3.0%`). `FIX` across all stages was `35.1%` overall (`22.8%` cleanup, `37.9%` on 17 ports; `FIX@S2` `14.0%`, `FIX@S3` `4.3%`). Blacksmith paid CI averaged **`$0.843/merge`** across m201–m237 (`$31.208 / 37`; `$0.849/merge` Dec 16–19; `$0.000` paid macOS; `37/37` `CI_QUEUE_SAVES_CACHES` hits; [#896](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7864178683)).
- **Tooling grew by 10,623 code lines since merge 200** (`95,263 -> 105,886`; `+2,680` since merge 227), and tracked `tools/` C++ rose `+822` (`14,610 -> 15,432`), including five Phase-3 `*-fixture.hpp` headers (192 code / 329 raw lines) now recorded on [#736](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-7864178415).
- **Platform:** four consecutive cadences (`49832072327`–`50269441407`) stayed `unbuilt` after catch-up (#1134 sent back); the merge-231 cadence (`50375221189`) caught `#1267`'s macOS arm64 test bug (`#1271`, fixed in `#1272`, with a surviving sibling in `ship_yapf.rs:1550` queued in `#1278`). No cadence has run since merge 231, and `Mac OS (arm64 - Debug)` has not passed since before merge 214.
- **Implementers:** standing limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)); the temporary four-implementer lift ended with the 2026-12-18 session.
- `python3 docs/skills/steer/issues.py` reads `62 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`. Near-full reproduction is not met. Exclusion conditions were checked against project state, not issue by issue.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 5, `--no-renames` against the pin, cached by revision).

| Measured quantity | Merge 200 | Merge 227 | Merge 237 (HEAD) | Change since m200 |
| --- | ---: | ---: | ---: | ---: |
| Original C++ remaining | 220,446 | 214,310 | 212,262 | −8,184 |
| Fork source glue, including generated records | 25,974 | 26,885 | 26,673 | +699 |
| Compiled source and generated records C++ | 246,420 | 241,195 | 238,935 | −7,485 |
| Tracked tools C++ evidence | 14,610 | 15,015 | 15,432 | +822 |
| ABI-generated non-record C++ evidence | 3,755 | 3,746 | 3,451 | −304 |
| Measured fork C++ series | 264,785 | 259,956 | 257,818 | −6,967 |
| Historical regex exports / callback slots | 1,552 / 2,052 | 1,695 / 1,991 | 1,723 / 1,847 | +171 / −205 |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) / reference-only recipes | 857 / 344 | 857 / 344 | 857 / 532 | 0 / +188 |
| Rust `.rs` code lines / oracle text | 220,329 / 25,092 | 239,894 / 25,087 | 243,543 / 25,325 | +23,214 / +233 |
| Tooling code lines | 95,263 | 103,206 | 105,886 | +10,623 |

Baselines at HEAD: 12 shared-accessor, 44 rebound-callee, 11 orphan-export, 19 uncalled-export, 0 uncalled-function and 0 uncalled-free-function rows.

The census by source area at merge 237 and the phase that removes each is in [Phases](#phases).

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. No retained profile loads a NewGRF or runs a script, so the sprite-group evaluator's cost and #1160's ScriptList iteration cost are unmeasured ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139)). The next all-member deep check is at phase 3's exit; #503 deep checks otherwise remain user-requested.

### Cleanup stream inventories

As counted at HEAD (`7caf364b98`, merge 237). The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`, which reads every Rust file of the game crates. The streams are closed at their end states; Steering 44 audited every delta from merge 215 to HEAD and confirmed **zero genuine Rust-internal debt regressions**: all +62 missing comment lines are analyzer false positives (comments moved into helpers or mis-paired), all +18 bare-integer sites are allowed `extern "C"` exports (13), `repr(C)` fields (3), test helpers (4, queued for analyzer fix in #1278) or a `usize` array index (1), and all +3 functions over seven parameters are allowed positional `extern "C"` shims.

| Stream | Inventory | Merge 215 | Merge 227 | Merge 237 (HEAD) |
| --- | --- | ---: | ---: | ---: |
| #734 | Rust files / lines of the game crates | 442 / 301,553 | 492 / 320,831 | 502 / 326,505 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 342 | 420 | 404 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 512 | 527 | 530 |
| #734 | Transparent wrapper types / named constants | 471 / 3,754 | 491 / 3,973 | 495 / 4,012 |
| #734 | Literal sites standing for a named value | 0 | 0 | 0 |
| #734 | #892's production assertion macro sites at run time, with compile-time `assert!` beside them | 0, with 24 | 0, with 25 | 0, with 25 |
| #735 | Functions over seven parameters (exports, helpers, commands) | 42 (42, 0, 0) | 45 (45, 0, 0) | 45 (45, 0, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 27 / 4 | 0 / 4 | 0 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,714 / 4,731 | 15,015 / 4,671 | 15,432 / 4,513 |
| #738 | Rule corpus lines, without `docs/workflow-lessons/` | 4,426 | 4,502 | 4,500 |

The `too_many_arguments` rows fell from 27 to 0 because they were stale, not because the check went: the ledger keeps a row until someone rewrites it, and the functions those rows named had been given argument structs before merge 215 (`World::clear_area` and `World::level`, for two, were no longer in `landscape_cmd.rs`). #1255 rewrote `migration/clippy-debt.json` from a fresh measurement, which found none. The lint is still in the ratchet's list at its threshold of seven: on 2026-12-18 root added a scratch eight-parameter function and the ratchet refused it (`debt growth: ... too_many_arguments ...: [8] exceeds []`). #1273 (merge 235) dropped `semicolon_outside_block` because it contradicted `clippy::pedantic`'s `semicolon_if_nothing_returned` on multi-line unit `unsafe` blocks, so the file now holds 2,103 rows and 7,005 diagnostics over six lints (`undocumented_unsafe_blocks`, `allow_attributes`, `allow_attributes_without_reason`, `missing_debug_implementations`, `missing_safety_doc`, `disallowed_macros`). Clippy applies `too_many_arguments` to Rust-ABI functions only, so the 45 `extern "C"` exports never have a row; the code-standards inventory is what counts them. The long signatures are all exports, which [porting](porting.md#design-faults) allows as positional shims; the compile-time assertions are the original's `static_assert`s.

Counting commands:

- **#734:** `python3 tools/code-standards-inventory.py [--head REV]` for the tree; its `Assertion macros` line gives #892's sites, run-time and compile-time apart. `--gate origin/rust-migration` refuses new residue in any Rust file of the game crates.
- **#735:** the inventory's functions-over-seven-parameters figure, and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy row:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `wc -l` of `tools/shared-accessor-baseline.txt`, `tools/rebound-callee-baseline.txt` and `tools/orphan-export-baseline.txt`, and `migration/clippy-debt.json` (a row is a `sites` key, its diagnostics the length of its list). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|workflow-lessons/)') | wc -l`. `docs/workflow-lessons/` holds a report and guide for other repositories, no rule of this fork.

### Speed

Re-anchored at merge 235's game code (`674fbd1dbc`, installed by #1274 / #1266, `.local/worktrees/root-speed-anchors-236`, `.local/speed-pass/20261219-merge235-674fbd1`, profile `20261219T031417Z-3900818`; 203 observations, max 1-minute load 1.08, 0 unheld processes, all seven reference counts served from cache with `reference_measurements = 2`).

| Scenario | Candidate Ir (m210) | Candidate Ir (m227) | Candidate Ir (m235, anchor) | Change since m227 | Wall ratio (m210) | Wall ratio (m235) | Pass mean | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,639,876,300 | 2,658,087,426 | 2,636,486,014 | −0.81% | 1.1591x | 1.1335x | 1.1501x | 1.235x |
| Opus | 24,398,131,357 | 24,536,990,972 | 24,596,402,227 | +0.24% | 1.1978x | 1.2034x | 1.2096x | 1.52x |
| Grok | 23,347,080,220 | 23,500,213,288 | 23,562,970,531 | +0.27% | 1.2049x | 1.2091x | 1.2224x | 1.52x |
| P1996 | 4,211,126,485 | 4,230,324,089 | 4,223,936,386 | −0.15% | 1.2588x | 1.2585x | 1.2587x | 1.52x |
| P2000 | 6,937,992,025 | 6,988,890,642 | 6,963,032,665 | −0.37% | 1.2947x | 1.3022x | 1.2984x | 1.52x |
| P2016 | 12,836,488,737 | 12,929,544,026 | 12,909,209,661 | −0.16% | 1.2590x | 1.2534x | 1.2562x | 1.52x |
| Drawing (diagnostic) | 2,153,826,759 | 2,154,031,575 | 2,153,468,583 | −0.03% | 1.0046x | 1.0058x | 1.0052x | |

No scenario is in its band, and none rose 3% since merge 227 (TGP and the three Padhattan scenarios fell; Opus and Grok rose at most 0.27%), so nothing is attributed.

**The original's count is cached by the measurement's identity** (`tools/simulation/instructions.py`), and since #1215 requires two agreeing measurements within 0.25% before serving from cache ([speed](speed.md#instruction-projections)). Since #1274 (#1266), the candidate's identity covers the CMake cache, Cargo configuration and root `Cargo.toml` `[profile]` tables (excluding non-`[profile]` manifest edits and harness `exit-status.json`), as well as the linked libraries, so adding workspace crates, dependencies or lints no longer trips the guard; a profile or system library change still requires a quiet pass to re-anchor. The one measured noise figure for a play save is the 0.031% of a repeated candidate count ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)).

## Course

- Execution order: phase 3 readers, then phase 2 storage with each pool's save/load, then phases 4, 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Phase 1 and the cleanup stage have exited.
- Yardstick: net fork C++ removed, counting C++ under `tools/` and `src/tests` ([cost decisions](planning.md#cost-decisions), [ADR 0022](adr/0022-progress-is-net-cpp-removed.md)).
- Limits: [implementer slots](team.md#slots) and the [stocktake cadence](root-workflow.md#cadences).

## Phases

Agent: /root/navigation | Model: gemini-4-neon | Reasoning effort: xhigh | Host: T3-Code

Phase numbers name content; the execution order sets the sequence. Phase 1 (simulation logic) exited at integration 63, and the cleanup stage exited at merge 210 (`#893` closed).

Position at merge 237 (`613e35c5f6`), measured on 2026-12-19. Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 5: comments, blanks and preprocessor lines excluded, minimal diff, `--no-renames` against the pin; scope is `src/` plus generated records for all platforms, not one executable, plus tracked C++ outside `src/` and generated non-record ABI checks as evidence, and candidate-compiled `*_SOURCE` Python strings in `candidate_cpp_upper_bound`). Parentheses compare the last navigation, `5abe5814c3` (merge 200, `2dfa4685f9`), recounted with metric version 5. Areas are accounting buckets; the last column names what removes each.

| Area | Original | Retired (change) | Remaining (change) | Fork glue (change) | Compiled C++ (change) | Removed by |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 38,467 (+94) | 8,957 (−94) | 3,415 (−85) | 12,372 (−179) | Phase 1 has exited; its residue goes with its consumers: drawing functions in phase 5, startup (`openttd.cpp`) in phase 4, command tables in phase 5, facades and pool bodies with their phase-2 owners (#716) |
| Simulation storage | 13,724 | 4,625 (+822) | 9,099 (−822) | 1,357 (+43) | 10,456 (−779) | Phase 2 (#716) |
| Save/load | 13,388 | 3,850 (+2,408) | 9,538 (−2,408) | 1,284 (+213) | 10,822 (−2,195) | Phase 3, except 4,404 lines of pool and map chunks and their compat tables plus ~2,258 pool afterload lines in phase 2, and `gamelog_sl` (402 lines) in phase 4 |
| Script API | 14,908 | 3,720 (+1,324) | 11,188 (−1,324) | 1,109 (+406) | 12,297 (−918) | Phase 3 (second-wave pool APIs with phase 2); GUI in phase 5; VM and binding shims in phase 6 |
| Network | 12,713 | 3,290 (+12) | 9,423 (−12) | 1,008 (+11) | 10,431 (−1) | Phase 5 ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)) |
| NewGRF | 10,785 | 8,864 (+2,629) | 1,921 (−2,629) | 428 (+145) | 2,349 (−2,484) | Phase 3; `newgrf_profiling` in phase 4; badge/debug GUI and drawing resolvers in phase 5 |
| Support | 21,617 | 1,786 (+618) | 19,831 (−618) | 575 (+33) | 20,406 (−585) | Phase 4 |
| Graphics and viewport | 10,985 | 39 (+20) | 10,946 (−20) | 25 (+21) | 10,971 (+1) | Phase 4 |
| Data tables | 17,295 | 4,473 (+82) | 12,822 (−82) | 18 (+4) | 12,840 (−78) | Each table with its last C++ consumer, in phases 2 to 5 |
| GUI | 52,179 | 545 (+123) | 51,634 (−123) | 598 (+127) | 52,232 (+4) | Phase 5 |
| Platform | 11,941 | 8 (0) | 11,933 (0) | 2 (0) | 11,935 (0) | Phase 5 |
| Vendored | 55,148 | 2,317 (0) | 52,831 (0) | 0 (0) | 52,831 (0) | Phase 6 |
| Upstream tests and fork test glue | 2,248 | 109 (+52) | 2,139 (−52) | 4,513 (−218) | 6,652 (−270) | Fork tests with the pools and readers they reach ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md), #736). Upstream tests go with the code they test; Catch2 goes when the last C++ test leaves |
| Boundary layer | 0 | 0 (0) | 0 (0) | 12,341 (−1) | 12,341 (−1) | Each side's owner; the final exit |
| **Source total** | **284,355** | **72,093 (25.35%, +8,184)** | **212,262 (−8,184)** | **26,673 (+699)** | **238,935 (−7,485)** | |
| C++ under `tools/` | | | | 15,432 (+822) | 15,432 (+822) | With the pools, readers and boundaries each file reaches (#736); includes five new Phase-3 `*-fixture.hpp` headers (+329) |
| ABI-generated non-record C++ | | | | 3,451 (−304) | 3,451 (−304) | With the records and layouts it checks |
| **Fork C++ source census** | | | | | **257,818 (−6,967)** | |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | | | | 857 (0) | 857 (0) | `tools/simulation/stations.py:COMMAND_SOURCE` (963 raw lines; compiles into `openttd-rust`); retires with #634 in phase 2 (#736) |
| **Candidate C++ upper bound** | | | | | **258,675 (−6,967)** | |

Inventory correction from metric version 4 to version 5 (`#1221`, merged in `#1229` at merge 203), apart from retirement: recounting merge 200 (`2dfa4685f9`), merge 164 (`e9f655ffc9`), merge 75 (`00494f6c23`) and the stop before cleanup (`e800717540`) on metric v5 changes **0 lines** of original retired, source glue or `fork_cpp`. Version 5 moves candidate-compiled `COMMAND_SOURCE` (`857` code lines at m164–m237; `836` at `e800717540` and m75) into `candidate_cpp_upper_bound`, splits `rust` into `.rs` and `.txt`, and drops `REFERENCE_ONLY_CPP` (deleted `tools/migration/crypto-vectors.cpp`, removed at `fbba823f7e` on 2026-11-08, is already counted in `e800717540`'s `fork_cpp`).

Evidence, omitted C++ and Rust totals: of the 18,883 counted evidence lines, 17,769 are candidate or shared (+712) and 1,114 are unresolved (−194, kept conservatively in `candidate_cpp_upper_bound`). Outside `port-metrics.py`'s `*_SOURCE` scan, an AST audit of `tools/` finds only ~6 code lines of candidate-shared inline C++ (`tools/simulation/multiplayer.py`, `fixture-revision.cpp` wrapper) and ~20 lines of `probe.body()` wrapper snippets (`admin-conversion-comparison.py`, `core-boundary-comparison.py`, `script-list-comparison.py`), beside 16 `probe.body(` extraction sites (unchanged) and **532 code lines of reference-only oracle recipes** (`tools/oracle-recipes/*.patch`, +188 from `yapf_base.patch`, compiled only against the pinned original). The boundary has 1,723 textual exports (+171) and 1,847 callback slots (−205); baselines stand at 12 shared-accessor, 44 rebound-callee, 11 orphan-export, 19 uncalled-export, 0 uncalled-function and 0 uncalled-free-function rows; `migration/clippy-debt.json` holds 2,103 rows (7,005 diagnostics) and `migration/ruff-debt.json` 278 rows. `rust/` has 268,914 code lines (+23,460): **243,543 `.rs` code lines** (+23,214), **25,325 `.txt` oracle and notice lines** (+233) and 46 `.toml` lines (+13). Tooling has **105,886 code lines** (+10,623). Simulation retired is **43,092 of 61,148 (70.47%, +916)**. Code-standards inventory at HEAD: 404 missing comment lines, 530 bare-integer sites, 495 wrappers, 4,012 named constants, 0 literal sites, 0 runtime assertion sites (25 const), 45 export-only functions over 7 parameters; rule corpus 4,500 lines (down from 4,506 after this navigation's pruning).

Rates are per running hour ([who decides](../AGENTS.md#who-decides)), counted between code endpoints from `git log --all --format=%at`, with every endpoint recounted on metric version 5. An hour on a boundary counts in both periods, so periods sum to more than totals. Every period through merge 75 ran on the earlier hardware and every period since merge 75 ran on the [hardware](rust-migration.md#hardware) of 2026-11-23, so comparisons across merge 75 span that hardware change.

| Period | Running hours | Original retired (per h) | Fork C++ census change (per h) | Merges (per h) |
| --- | ---: | ---: | ---: | ---: |
| Fork start to stop before cleanup (`e800717540`, earlier hw) | 340 | +62,163 (+183) | −4,611 (−14) | |
| Cleanup to merge 75 (`00494f6c23`, earlier hw) | 140 | +628 (+4) | −7,066 (−50) | |
| Cleanup merges 76–164 (`e9f655ffc9`, steering 37–42, 2026-11-23 hw from here) | 121 | +1,089 (+9) | −7,014 (−58) | 89 (0.74) |
| Cleanup merges 165–200 (`2dfa4685f9`, last navigation, steering 43) | 31 | +29 (+1) | −879 (−28) | 36 (1.16; 421/421 finished + closure) |
| Cleanup tail, merges 201–211 (`e1c7b3f222`: M1b/M3/M2, #1223, #1239, fathoms/tools) | 18 | 0 (0) | −1 (0) | 11 (0.61; cleanup exited) |
| To merge 215 (`c24a7b4f0c`: #893 deep check + first 4 phase-3 ports) | 21 | +2,231 (+106) | −1,584 (−75) | 4 (0.19; 4 ports beside deep check) |
| To merge 221 (`44fe75cac4`: 2 phase-3 ports in 3 h + 4 ADR 0058 PRs in 9 h) | 11 | +1,352 (+123) | −1,287 (−117) | 6 (0.55; 2 ports, 4 standards) |
| To merge 227 (`a503eead70`: phase-3 wave 1) | 11 | +2,553 (+232) | −1,957 (−178) | 6 (0.55; 6 ports) |
| To merge 233 (`81e7d3f95f`: phase-3 wave 1 + phase-2 #1267 YAPF) | 8 | +2,048 (+256) | −2,138 (−267) | 6 (0.75; 5 ports, 1 tools) |
| To merge 237 (`613e35c5f6`: #1272 test, #1273/#1274 tools/anchors, #1276 skills) | 8 | 0 (0) | 0 (0) | 4 (0.50; maintenance) |
| **Sustained porting slice (m221–m233, no deep check or ADR 0058)** | **18** | **+4,601 (+256)** | **−4,095 (−228)** | **12 (0.67; 11 ports)** |
| **Post-cleanup overall (m211–m237, incl. #893 & ADR 0058)** | **55** | **+8,184 (+149)** | **−6,966 (−127)** | **26 (0.47; 17 ports)** |
| **Since last navigation (m200–m237)** | **72** | **+8,184 (+114)** | **−6,967 (−97)** | **37 (0.51; 17 ports)** |
| **Whole cleanup stage (`e800717540`–m211)** | **307** | **+1,746 (+6)** | **−14,960 (−49)** | |
| **Whole history (fork start–m237)** | **700** | **+72,093 (+103)** | **−26,537 (−38)** | |

What set the rate since merge 200 (measured from the 37 merges, 217 preflight runs and 129 review reports):
- **Cleanup finished on forecast and paid off in net-removal efficiency.** The closure tail (`m201–m211`) took 18 running hours against the 15–23 h horizon projected at merge 200. Once porting resumed (`m211–m237`, 55 h, under the user's temporary lift to four implementers), net fork C++ fell by **85.1% of original C++ retired** (`−6,966 / +8,184`, and `104.4%` in `m227–m233` when `#1267` YAPF retired glue and tests too) against only **7.4%** pre-cleanup (`−4,611 / +62,163` on earlier hardware). During sustained porting (`m221–m233`, 18 h), pace reached **+256 original/h and −228 net fork C++/h** (16× pre-cleanup's net removal rate). Standing 2-implementer pace under ADR 0049 will be lower; at 127–228 net fork C++/h, the remaining 258,675 candidate C++ lines are on the order of 1,130–2,040 running hours (still not a forecast: GUI, platform and vendored areas have no measured pace).
- **Preflight regressed sharply on ownership ports (`#1170` and `#1103`).** On 2026-12-16 (cleanup closure just after `#1225` merged), passing full preflights dropped to `368.5 s` median and Rust failures to `51.0 s`. Once Phase-3 ports began (2026-12-17/18), passing median jumped to **`574.0 s`** over 136 passing runs since `#1225` (`703.5 s` on 12-17 beside `#893`, `576.0 s` on 12-18 without it; **1,953.6 active min + 393.7 slot-wait min = 39.1 job-hours**), and **Rust-check failures surged to `434.5 s` median** across 26 failures (`14/26` ran `371–1,005 s` and failed `Force-warn Rust lint debt ratchet` alongside `Rust formatting, check, warnings and tests`, breaking `#1103`'s `120 s` bar). Only `test-deep.py` (`0` failures vs `5`) held.
- **Review and records-review cycles surged on ownership ports (`#1222` / ADR 0056).** Across the 17 Phase-3/2 ports (`#1244–#1270`), draft-to-merge lead time ranged from `3.0` to `18.0` hours (`#1264` took `10.4 h` for `152` net lines in `6,634` changed lines), averaging **`5.47` review reports per port** (93 reports vs `3.52` on cleanup passes), with **`16/17` (94%)** re-checks returning findings, **`10/16` (63%)** closure checks still returning findings, and **`20` separate `records` reviews** (`#1264` took 3).
- **Tooling and `tools/` C++ outgrew net removal.** Tooling grew **`+10,623`** code lines (`95,263 -> 105,886`, 1.5× the `−6,967` fork C++ fall), and tracked `tools/` C++ **grew `+822`** (`14,610 -> 15,432`) as Phase-3 ports added five new `#ifdef WITH_RUST` fixture headers (`grf-file-fixture.hpp`, `station-spec-fixture.hpp`, `grf-config-fixture.hpp`, `change-info-fixture.hpp`, `house-spec-fixture.hpp`) and extended console probes to keep C++ pool fixtures compiling after specs moved to Rust.

| Order | Stage | Size now | Exit (end state) | Status |
| ---: | --- | --- | --- | --- |
| 1 | Cleanup | `#734`, `#735`, `#737`, `#738`, `#892`, `#893` and `#500` closed; `#736` stays open as the test-evidence retirement tracker (15,432 tools C++, 4,513 fork test glue, 857 `COMMAND_SOURCE`) | All streams at end state and `#893` all-member deep check passed | **Exited** at merge 210 (`#893` closed 2026-12-18) |
| 2 | Phase 3: readers (script API, NewGRF, save/load outside pool chunks) | 16 first-wave ports merged (`#573`, `#1200`, `#1242`, `#1194` closed); **6 first-wave PRs left** (`#1192` PR 6 sprite groups, `#1201` PR 3 chunks/script stream, `#1227` PRs 3–4 airport/object defs, `#1243` PRs 1–2 A5). Remaining original lines in these areas: NewGRF `1,921`, Save/load `9,538` (incl. phase-2 pool chunks/afterload), Script API `11,188` (incl. phase-2 second wave and phase-6 VM shims) | All 6 remaining first-wave PRs merged, every pool-waiting owner named in its phase-2 pool record (`#716`), and phase-3 exit all-member deep check passed ([ADR 0017](adr/0017-deep-checks-on-request.md)) | **Current** (nearing exit) |
| 3 | Phase 2: storage, each pool with its save/load chunks, afterload conversions and second-wave script APIs, then the map | Planned in full on `#716`: `9,099` simulation storage, `8,957` simulation logic residue (drawing/startup/command tables named for phases 4–5), `4,404` pool/map chunks + `~2,258` pool afterload lines, second-wave script APIs (A2, A3, A5 lists), record field routes in the `12,341`-line boundary layer, `857` `COMMAND_SOURCE` (`#634`), and `#736` pool console probes + Phase-3 `*-fixture.hpp` headers | Rust owns every pool's records, slots, allocation, iteration, lifetime, save/load, afterload and `#736` fixtures, then map allocation and remaining map bodies; no Rust-used field behind a native service | **Started** (`#1267` YAPF merged; `#906` PR 1 and `#638` PR 1 ready to dispatch) |
| 4 | Support | About 31,900: support `20,406`, graphics and viewport `10,971`, `gamelog_sl` (`402`), `newgrf_profiling` (`148`), `openttd.cpp` startup (`569`), plus their data tables | As in [planning](planning.md#goal-and-phases) | #3; becomes next phase at phase-3 exit. Ask user [ADR 0044](adr/0044-four-build-targets-no-releases.md) Emscripten question before planning |
| 5 | GUI, drawing, networking and platform | About 74,600: GUI `52,232`, platform `11,935` and network `10,431` ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)), plus simulation/reader GUI, command tables and drawing. `#730`, `#1199` and `#668` hold reviewed plans for 5,521 network lines | As in [planning](planning.md#goal-and-phases) | Planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |
| 6 | Vendored and final retirement | Vendored `52,831`, plus whatever boundary, test, VM shim and evidence C++ remains | Every original and fork-written C++ line retired and candidate native targets removed ([goal and phases](planning.md#goal-and-phases)) | Planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |

Verdict at this navigation (cited at `613e35c5f6` before edits):
1. **Goal: holds.** `AGENTS.md:3-4`, `docs/planning.md:5, 18` and `/start-development:14` align on retiring every original and fork C++ line while preserving observable behavior; `docs/roadmap.md:89` and `docs/planning.md:13-14` updated to mark the cleanup stage exited.
2. **Plan: mostly holds; three gaps corrected.** Every remaining C++ line maps to a phase, Phase 3 is 6 PRs from exiting, and Phase 2 is planned in full (`#716`) and started (`#1267`). Three gaps fixed at source: (a) `docs/planning.md:15`, `docs/skills/start-development/SKILL.md:36` and `docs/roadmap.md:160` omitted [ADR 0044](adr/0044-four-build-targets-no-releases.md)'s mandatory user question on whether the browser (Emscripten) build stays before planning Phase 4 graphics/support; (b) `docs/planning.md:15` still carried spent `#893` / Phase-3-start wording and lacked `start-development:36`'s `< 3 ready items` trigger for Phase 4; (c) Phase 3 added five new `tools/simulation/*-fixture.hpp` C++ headers (`+822` `tools/` C++ overall) outside `#736`'s retiring-owner table while `#906` deferred 421 lines of order fixtures to Phase 5 — `docs/porting.md:102` and `docs/design/reader-pool-placement.md:14-20` now require `#736` tracking on every new fixture header and retiring pool fixtures inside Phase-2 pool ports rather than layering shims.
3. **Rules: four doc/sediment failures corrected now; three runtime failures handed to Steering 44.**
   - **Dead cleanup-stage rules (`docs/planning.md:14, 27, 36-40`, `docs/porting.md:58-60, 80, 86, 114-115`, `docs/root-workflow.md:16-17, 40`, `docs/team.md:53, 57`, `docs/skills/start-development/SKILL.md:43, 46`, `docs/roadmap.md:204-217, 263`).** Pruned spent `#734`/`#735`/`#892`/`#893`/`#500` file-pass and cleanup-stream procedures now that cleanup has exited.
   - **Stale ADR 0024 and missing ADR 0058 Quick checks (`docs/rust-migration.md:63-72`, `docs/ci.md:9`).** Updated superseded `[ADR 0024]` link to `[ADR 0058]` and documented `check-rust-workspace.py` (`--feature-powerset` and hygiene), `update-third-party-notices.py --check` and Cargo-gated `rustsec/audit-check`.
   - **ADR 0005 clarity on Phases 4–6 crate notes (`docs/design/reader-pool-placement.md:39`, `docs/porting.md:130-132`).** Marked Phases 4–6 crate seams and external-crate suggestions as non-binding reference candidates evaluated only when each phase becomes the next one ([ADR 0005](adr/0005-plan-only-the-next-phase.md)).
   - **Stale closed-draft citation (`docs/design/world-state.md:116`).** Updated `"reserved to #714"` to `#716` (closed `#714` as reference only).
   - **Handed to Steering 44 (runtime causes need transcript/log diagnosis):** preflight regression (`#1170` + `#1103`), port review and records-review surge (`#1222` + `#1090`/`#1073`, plus 6 unreviewed PRs `#1255–#1258`, `#1273`, `#1274` under ADR 0032), and macOS cadence failure (`#1134`).
4. **Metrics: holds.** `#1221` (merged in `#1229`) delivered metric version 5 (`COMMAND_SOURCE` in `candidate_cpp_upper_bound`, `.rs`/`.txt` split, stale `REFERENCE_ONLY_CPP` dropped); full-repo audit found only ~6 candidate inline lines (`tools/simulation/multiplayer.py`) outside `*_SOURCE`.
5. **Rate: strong porting acceleration, dragged by preflight and review cycles.** Sustained porting reached `+256` original/h and `−228` net fork C++/h in `m221–m233` (85.1% net-removal efficiency across `m211–m237` vs 7.4% pre-cleanup), while preflight (39.1 job-hours since `#1225`), 5.47 reports/port (`#1264` 10.4 h), and `+10,623` tooling / `+822` `tools/` C++ growth remain the primary measured drags.
6. **Autonomy: holds, with one watch.** Zero open PRs, 0 unplaced issues (`issues.py`: `61 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`), 0 rollbacks since merge 32, and seamless Phase-2 overlap (`#716` planned before Phase 3 ran dry). Watch: `#1134`'s 17-merge macOS blind spot and `#1077` sitting open since 2026-11-26 with an empty baseline.
7. **Steering and fathoms:**

   | Review or case | Number it aimed at | Then | Since (m201–m237) | Verdict |
   | --- | --- | --- | --- | --- |
   | Steering 43, `#1223` speed repair + M1b (`#1228`, `#1232`) | Grok / Opus Ir recovery & M1b ~0% overhead | Opus `25,858M`, Grok `24,831M` (m200) | Opus `24,398M` (m210) / `24,596M` (m235, `1.203x`); Grok `23,347M` / `23,563M` (`1.209x`) | **Moved and stayed** |
   | Steering 43, `#1221` tools batch (`#1229`) + planner isolation | Whole-crate gate, metric v5, 0 shared-checkout detaches | Unlisted files bypassed gate; v4 omitted `COMMAND_SOURCE` | Landed at m203 before `#893` and Phase 3; 0 reported detaches | **Moved and stayed** |
   | `#1168` idle slot (closed steer 43) | Host-stopped unheld jobs (fail `>= 1`) | 0 across 36 merges | 0 reported (Steering 44 verifies transcripts) | **Holding** |
   | `#1103` Rust-check early stop (closed steer 42) | Median Rust-check failure (fail `> 120 s`) | `53.0 s` (m167–200) | **`434.5 s` median** over 26 failures since `#1225` (`526.5 s` 12-17, `371.0 s` 12-18; `14/26` ran `371–1,005 s` with `Force-warn Rust lint debt ratchet`) | **Regressed / failed** (Steering 44 folds into `#1170` or reopens) |
   | `#1090` / `#1073` unsafe & records reviews (closed steer 42) | Scoped reviews after re-check (fail `> 5` in 10, max 2/PR) | 10 across 7 PRs | **20 records reviews across 17 ports** (11.8 per 10, max **3** on `#1264`; `#1268`/`#1264`/`#1270` took 2/3/2 even after `#1262` fixed `#1259`) | **Came back on ports** (Steering 44 audits) |
   | `#1170` preflight (**open** on `#1067`, fix `#1225` m202) | Passing full median (fail `>= 380 s` over `>= 30`); `test-deep.py` fails (`>= 2`) | `400 s`; 5 `test-deep.py` fails | **`574.0 s` median** over 136 passing runs (`368.5 s` 12-16, `703.5 s` 12-17, `576.0 s` 12-18; `393.7m` slot-wait, 2 probe pairs `43657eece3`/`14247c8796`); **`0` `test-deep.py` fails** | **Open — failure line crossed** (Steering 44 sends back) |
   | `#1222` unread post-recheck fixes (**open** on `#1067`, fix `#1224` m201 / ADR 0056) | Unread lines per re-checked PR (fail `> 46` over first 10); FIX slot share (`> 38%`) | `92` lines/PR (`30.4%` FIX) | First 10: `42.6`; **all 25: `57.8`** (`1,446` lines); **17 ports: `68.5`** (`1,165` lines), `16/17` closures, `10/16` closure findings, `5.47` reports/port | **Open — crossed bar on ports** (Steering 44 separates closure vs base/probe fixes & FIX share) |
   | `#1134` macOS cadence (**open** on `#1067`, restarted at `#1165`) | Cadences seen by catch-up tick still unbuilt (fail `> 1` in 10); failed catch-up runs | 8/10 cadences, `0` unbuilt | **14 cadences since `#1165`: 4 consecutive unbuilt after catch-up** (`49832072327` att 5, `50071550636` att 2, `50220681871` att 2, `50269441407` att 2); 0 failed catch-up runs; 17-merge macOS blind spot | **Open — failure line crossed** (Steering 44 sends back) |

   Open on `#1067` by cost: `#1170` (39.1 preflight job-hours since `#1225`, plus `#1103` regression), `#1222` (93 reports across 17 ports, `5.47/port`, `68.5` unread lines/port), `#1134` (4 consecutive unbuilt cadences, 17-merge macOS blind spot).

Handed to Steering 44, each with its history and the test that settles it:
- **`#1170` and regressed `#1103` (`tools/preflight.py:614-631`, `tools/lint-ratchet.py:218-247`).** History: `#1103` (closed S42 at 80 s, held S43 at 53 s) halted preflight on Rust-check failures; `#1225` (m202) split Python tests and fixed the compile-check lock, holding at `368.5 s` / `51.0 s` on 12-16 before Phase-3 ports and `#1255`–`#1258` pushed passing runs to `574.0 s` and Rust-fail runs to `434.5 s` (14/26 failing `Force-warn Rust lint debt ratchet` alongside `Rust formatting, check, warnings and tests`, while `preflight.py:628` schedules both in parallel on the same `CARGO_TARGET_DIR` and `lint-ratchet.py:230,247` runs two `cargo clippy` passes assuming cached replay after `rust-checks`). Test: inspect 12-17/18 preflight step logs for Cargo lock contention and critical-path steps, verify whether `#1255`'s `--lib` Clippy pass or 4-way probe/growth overlap broke `#1103`, and send `#1170` back (folding in `#1103`).
- **`#1222`, ADR 0056 and returned `#1090`/`#1073` records reviews (`docs/workflow.md:52-55`), plus unreviewed PRs `#1255–#1258`, `#1273`, `#1274` (ADR 0032).** History: ADR 0056 (`#1224`) added one closure check after a re-check with findings; on 17 Phase-3/2 ports, `16/17` re-checks still returned findings, `10/16` closure checks still returned findings, reports rose to `5.47/port` with `20` records reviews (max 3 on `#1264`), and unread lines averaged `68.5/port` (`57.8` over all 25; `42.6` over the first 10). Separately, six consultant/tools PRs (`#1255–#1258`, `#1273`, `#1274`) merged with 0 independent review reports (`#1255`'s `semicolon_outside_block` contradicted `clippy::pedantic` before `#1273` dropped it). Test: audit the first three Phase-3 ports line by line as scheduled, split the 17 ports' unread lines between closure-check fixes and post-closure ADR-0058/`native`-probe fixes (`#1251`, `#1264`), measure FIX slot share against `38%`, inspect what caused the 20 records reviews (especially post-`#1262` `#1268`/`#1264`/`#1270`), and audit `#1255–#1258` and `#1274` for escaped defects.
- **`#1134` macOS cadence (`4` consecutive unbuilt cadences after catch-up).** History: `#1165` fixed multi-job catch-up reruns and held at 0/8 cadences through S43; since m200, 4 consecutive cadences (`49832072327` through `50269441407`) stayed `unbuilt` despite green `ci-macos-catchup.yml` runs, leaving 17 merges without a macOS build until `50375221189` caught `#1267`'s test bug (`#1272`). Test: check why `ci-macos-catchup.yml`'s schedule still missed runners (cron drift into 10:00–21:00 UTC vs newer cadences superseding older ones) and send `#1134` back under ADR 0009 (no paid macOS).
- **Phase-3 `tools/` C++ growth (`+822` lines, five new `*-fixture.hpp` headers) and `#1077`.** Check in Steering 44 that each new `tools/simulation/*-fixture.hpp` header is recorded on `#736` with its retiring Phase-2 pool owner, and either fold `#1077`'s one unexplained `orphan-exports.py` miss (`CheckTakeoverVehicleLimit`) into the next tools batch or close it once explained.

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint): dispatch a platform cadence (`Mac OS (arm64 - Debug)` has not passed since before merge 214), then dispatch the five planned ready-queue entries (phase 3 first) and start planners for `#1192` PR 6, `#637/#497`, `#725` PR 2 and `#638` PRs 4–5.
2. Finish phase 3's remaining 6 first-wave PRs (`#1192` PR 6, `#1201` PR 3, `#1227` PRs 3–4, `#1243` PRs 1–2) and run phase 3's exit all-member deep check ([ADR 0017](adr/0017-deep-checks-on-request.md)).
3. Enforce `#736` retirement in every Phase-2 pool brief (`#638`, `#906`, `#637/#497`, `#717`, `#656`, `#634`, `#635`, `#907`, `#565`): list and retire the pool's console probes, Catch2 files and Phase-3 `*-fixture.hpp` headers rather than adding new C++ shim layers.
4. Before planning phase 4 (support, graphics and viewport) when phase 2 nears its last wave or ready items fall under three, open a `question` issue asking the user whether the browser (Emscripten) build stays part of the finished game ([ADR 0044](adr/0044-four-build-targets-no-releases.md)).

## Standing maintenance

Tools batches and test-evidence retirement run alongside active phases ([selection](planning.md#selection)):

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost. Completed batches: merges 204–215 (`#1231`/`#1234`, merge 208), merges 216–227 (`#1261`/`#1262`, merge 229) and merges 228–239 (`#1266`/`#1274`, merge 236). The next batch opens at the merge-239 stocktake, seeded by **#1278** (Steering 44's verified defects: `#1271` macOS test sibling in `ship_yapf.rs:1550`, `fiat-crypto-0.3.0` notice footer, `#1077` `orphan-exports.py`, `#1230`/`#1264` escaped tool/probe defects, `#1245` `legacy_saves.py`, `#1258` `check-rust-workspace.py`, `code-standards-inventory.py` test-module filter, and minor fidelity hygiene).
2. **#736 test evidence.** Console fixtures and Catch2 files reaching live pools (65 pre-Phase-3 files, 14,273 lines, plus Phase 3's five `tools/simulation/*-fixture.hpp` headers — 192 code / 329 raw lines — and `windows-abi/sprite.inc` recorded in [Steering 44's update](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-7864178415)) retire inside the Phase-2 pool ports that retire their pools ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)); 33 files (3,909 lines) of retained boundary evidence leave with their boundaries; `aircraft-range.cpp` retires with #656, `src/tests/train.cpp` with #725/#656, and `script-list-comparison.cpp` with the script API reader. Keep #736 updated whenever a port adds a dual-role fixture header or defers a fixture to a later consumer phase.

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

State at merge 233: #573 (#1246), #1200 (#1251), #1242 (#1245, #1250) and #1194 (#1247, #1253, #1264) are merged and closed. #1192 has merged five PRs (#1244, #1248, #1254, #1263, #1270) and has a sixth to go, for the sprite-group records ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1192#issuecomment-7842618479)); #1201 has merged two of three (#1249, #1260) and its third is planned; #1227 has merged two of four (#1265, #1268) and its third is planned; #1243's first PR is planned.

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
- #168, #199 and #500 are closed: #565, #717 and #734 owned what remained.
- #693: #1015's work traced the `network-protocol-loopback` stalls to a thread race in the original's `TCPConnecter`, which can stay in `Resolving` for ever when its resolver finishes first (#1016, a `deferred-improvement`: neither build changes). The harness bounds its waits and retries a session once on that signature while the candidate's copy of the file is identical to the pinned original's, counting each retry in the run's report; stocktakes read the rate there. The `content-protocol` evidence misses stay open on #693: that scenario runs without network debug output, so its logs cannot show the race. The allowance ends when #730 ports the connecter, in phase 5.
- #503's coverage continuation runs last.
- #1067 tracks the [fathom](skills/fathom/SKILL.md) cases, one checklist line for each, costliest first. Open: **#1170** (preflight #1 at `33.3%` of port slots / `39.1` job-hours, passing `574.0 s`, `#1103` regressed to `434.5 s`; sent back and restarted by steering 44), **#1277** (19 records reviews across 17 ports = `11.2/10`, max `3`, and `18.3%` port slot time in `FIX@S2+S3`; opened and started by steering 44) and **#1134** (4 consecutive unbuilt macOS cadences after catch-up, 17-merge blind spot; sent back by steering 44 under ADR 0009, open for root to start `/fathom` on resume). Closed in steering 44: **#1222** (on its numbers: closure unread lines fell `92 -> 29.6/PR` overall / `27.6/PR` on ports; escaped defects fell `32.1% -> 8.0%`, `0` game-state divergences; overall FIX `35.1%`). Steering reads each landed fix's number and closes its case or sends it back.
- #939 lists rules that a script, hook or lint could hold instead of a doc. A candidate joins a [tools batch](planning.md#selection) when its rule was broken in the window just ended, with the count; [steering 44's counts](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7864178900) for merges 201 to 237 are the latest (`0` misplaced `Found-by:`, `0` unreviewed base updates, `0` detaches, `0` third-round plan reviews; `87/293` preflight `--keep-going`, `19` root + `52` child `sleep` polling hits, `2` hook-refused `find /`).
- #1077 (the C++ free functions that no code calls): baseline is empty; Steering 44 diagnosed `CheckTakeoverVehicleLimit`'s miss (`tools/orphan-exports.py:229` `free_uses()` not stripping non-macro `#` directives; `0` true production orphans hidden at HEAD; [diagnosis](https://github.com/fetch-laboratories/openttd-rust/issues/1077#issuecomment-7864171864)). Closes with #1278 in the merge-239 tools batch.
- #940 holds the docs cleanup's follow-ups. Root's rulings are recorded there: a worktree is protected only by its whole folder name, and a deep run ends with its session. Its small fixes ride a tools batch where they share its files.
- #860 lists the development-process changes the user approved: the merge queue ([ADR 0019](adr/0019-merge-queue.md)), the per-merge builds ([ADR 0018](adr/0018-builds-before-every-merge.md)), CI scenario comparison ([ADR 0020](adr/0020-scenario-comparisons-on-ci.md)), direct reviewer and implementer messages, and the wind-down-only checkpoint ([ADR 0026](adr/0026-roadmap-commit-timing.md)).
- #896 (paid CI minutes): #1094 and #1095 merged the changes the user approved on 2026-11-26, and `CI_QUEUE_SAVES_CACHES` is `true`; [steering 44's Blacksmith spend measurement](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7864178683) across merges 201 to 237 is `$0.843/merge` (`$31.208 / 37`; `$0.849/merge` Dec 16–19; `$0.719` in steering 43; `+$0.076/m` from bootstrap/workflow PRs and `+$0.053/m` from larger queue builds), `$0.000` paid macOS, with `37/37` (100%) cache hits. The simulation shards are on Blacksmith; which jobs run on paid runners is the user's decision ([ADR 0009](adr/0009-paid-runner-assignment.md)).

Excluded, with issue placement read by steering 44 at merge 237 (`62 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`). Their return conditions, near-full reproduction and the fork's publication of release source packages, are not met; steering 44 checked the conditions against the project, not by reading each issue:
- #12, #26, #41, #67, #71 and #83 are behavior improvements deferred until near-full reproduction under #513's original-default setting policy. #513 needs implementation when the first such improvement is accepted.
- #650 (offline vendoring of crates.io dependencies) is a `deferred-improvement`, reconsidered after near-full reproduction or when the fork publishes release source packages.

## Latest steering actions

Steering 44 is the latest, at merge 237 (`613e35c5f6`, `7caf364b98`). It reviewed merges 201 to 237 (37 merges, 72 running hours) and root's sessions `6f44fe4c` (Dec 16–17) and `9e3f03c4` (Dec 18; 27 implementer PRs, `6,831.0` slot-minutes), with eight independent Gemini Helium (xhigh) audits (`A`, `B`, `C1`–`C5`, `D`) in `.local/steering-44/audits/`; full findings are in the steering 44 commit message on `rust-migration`. Steering 43's standing rules all held (`0` shared-checkout detaches across 204/204 worktree spawns, `0` third-round plan reviews, `0.0%` `DEP-WAIT` — predecessor-merge rule moved into [`docs/team.md`](team.md#ready-queue-and-pipelining), `0/3` `mode: "auto"` in `9e3f03c4`, `#1223`/M1b exceeded speed targets by >4× at `−1,483.5M` Grok / `−1,459.5M` Opus Ir).

- **Cases (#1067).** Root puts no open case in a tools batch and makes no rule for it:
  - **Closed on its numbers:** **#1222** (ADR 0056 held: first 10 re-checked PRs `42.6` unread lines vs `<= 46`; across all 25, closure-check fixes alone fell 70% to `29.6/PR` and `27.6/PR` on ports; escaped defects fell `32.1% -> 8.0%` with `0` game-state divergences; overall FIX `35.1%` vs `<= 38%`, ports `37.9%`). Closed watches `#1168`, `#1072`, `#1104` and `#1138` all held (`0` host-stopped jobs, `0` native freeze/probe escapes, `0` `ar` exit 9); `#1103` regressed (folded into `#1170`); `#1090`/`#1073` returned on ownership ports (opened as `#1277`).
  - **Sent back and restarted (`gemini-helium` xhigh, per user override for this review; [ADR 0053](adr/0053-a-fathom-takes-no-slot.md)):** **#1170** (preflight #1 at `33.3%` of port slots / `39.1` job-hours; passing median `574.0 s` vs `< 380 s` driven by `598–603 s` probes beside heavy Python gates and `#1255`'s `58 s` Clippy ratchet; `#1103` regressed to `434.5 s` via `29.7%` `--keep-going`, parallel `Force-warn` on shared `CARGO_TARGET_DIR`, and build slot taken before `RUST_CHECKS`; keep `#1171` `6/6` and `#1225`'s `0` `test-deep.py` fails).
  - **Opened and started (`gemini-helium` xhigh, per user override; [ADR 0053](adr/0053-a-fathom-takes-no-slot.md)):** **#1277** (`19` records reviews across 17 Phase-3/2 ports = `11.2/10`, max `3` on `#1264` — note `20` total incl. `#1232`, `#1268` took `1`; `FIX@S2+S3` = `18.3%` / `1,025.2 m` of port slots; `9/16` closure checks omitted `cleanup-acceptance`, `14/19` came from post-review `unsafe_code` edits with `2` real UB catches, `3/19` from retiring-owner wording churn on `#1264`, `1/19` from `#1270`'s stale-SHA rerun).
  - **Sent back under ADR 0009 (open on #1067, #3 by cost):** **#1134** (`4` consecutive unbuilt cadences `49832072327`–`50269441407` across 14 since `#1165`, 17-merge macOS blind spot; `13/29` catch-up crons drifted into `10:00–21:00 UTC` **and** off-peak runner acquisition fell to `56.5%`).
- **Direct corrections and issues:**
  - Opened **#1278** (seed items for the merge-239 tools batch): unfixed `#1271` macOS arm64 test sibling (`ship_yapf.rs:1550`, `nodelist.rs:340`, `ship_yapf.rs:1558`), `#1257`'s dropped `fiat-crypto-0.3.0` notice footer (`rust/THIRD_PARTY_NOTICES.txt:385-409`), `#1077`'s diagnosed `tools/orphan-exports.py:229` fix (closing `#1077`), `#1230`/`#1264` escaped tool/probe defects (`admin_protocol.py`, `station-spatial-console.hpp`), `#1245` `legacy_saves.py` checks, `#1258` `check-rust-workspace.py` skip gaps, `code-standards-inventory.py` test-module filter, and minor fidelity hygiene.
  - Recorded Phase 3's five untracked `tools/simulation/*-fixture.hpp` headers (192 code / 329 raw lines) and `windows-abi/sprite.inc` on [#736](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-7864178415), newly enumerated coverage gaps on [#1041](https://github.com/fetch-laboratories/openttd-rust/issues/1041#issuecomment-7864179388) and [#1042](https://github.com/fetch-laboratories/openttd-rust/issues/1042#issuecomment-7864179644), speed attribution on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7864179159), Blacksmith spend on [#896](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7864178683), and rule counts on [#939](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7864178900).
  - Fixed [`docs/components/newgrf.md`](components/newgrf.md) (`check` skips Action 0x0C on `reload`) and moved the predecessor-merge dispatch rule into [`docs/team.md`](team.md#ready-queue-and-pipelining).
- **Fidelity measured (5 ports, 29,367 changed lines, 100% prod diff read line by line):** **`0` reachable divergences (`0.00/1k`)** across Phase 3's first three ports (`#1244` 4,034 lines, `0.99–1.24/1k` minor; `#1246` 5,260 lines, `0.95/1k` merge / `0.76/1k` surviving; `#1245` 6,452 lines, `0.77–1.24/1k`), Phase 3's first Script API port (`#1247` 4,923 lines, `0.61–0.81/1k`), and Phase 2's first port (`#1267` 8,698 lines, `0.57–0.69/1k`, caught `#1271` sibling) — combined `0.72–0.92/1k` minor, holding Steering 43's `0.74–0.98/1k` baseline. Also verified `0` game-state divergences across the 6 user-authorized consultant PRs (`#1255`–`#1258`, `#1273`, `#1274`) and `0` genuine `#734`/`#735` debt regressions.

For root, on resume, beside navigation's actions in [Phases](#phases):
1. Read **#1170** and **#1277** before the first dispatch, and apply any rule or tool fix their fathoms land (run bootstrap Full if either changes `.github/workflows/`). Start a `/fathom` thread for **#1134** under [ADR 0053](adr/0053-a-fathom-takes-no-slot.md) once the host has headroom (`#1134` needs root's bootstrap Full for any workflow fix).
2. Dispatch a platform cadence (`Mac OS (arm64 - Debug)` has not passed since before merge 214), then fill slots from the [ready queue](#ready-queue) (phase 3 first, respecting ADR 0049's two-slot standing limit unless the user lifts it).
3. Fold **#1278** into the merge-239 stocktake's tools batch (two merges away), which closes **#1077** and fixes the `#1271` macOS test sibling and `fiat-crypto-0.3.0` notice footer.
4. Keep `sleep` polling out of root and child commands (`19` root + `52` child hits on `#939`), and keep any future deep check (`#893` exit / Phase 3 exit) from saturating the host beside four implementers (`avg300` peaked at `46.81%` on Dec 17).

Provisional, for steering 45 to judge:
- **#1170**, **#1277** and **#1134** on their numbers once their fixes land.
- **Phase-2 ports #2 and #3:** compare the next two merged phase-2 storage ports line by line with the original (`docs/skills/steer/SKILL.md`; `#1267` was #1).
- **#1278 / merge-239 tools batch:** verify `#1077` closed, `ship_yapf.rs:1550` fixed, and `fiat-crypto-0.3.0` notice preserved across `update-third-party-notices.py --check`.
- **Phase-2 `#736` fixture retirement & `#1070` rebuild reach:** verify Phase-2 pool ports retire existing `tools/` C++ probes and `*-fixture.hpp` headers rather than adding shims, and watch port rebuild reach (`225` median objects).

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit, which the user lifts for a session by their usage: four for the session of 2026-12-18. At 17:29Z that day the user stopped new implementer starts; every slot had cleared by merge 233, and no implementer or planner is running.

Planned, reviewed and ready now, with root's answers to their open questions on their issues. Phase 3 comes first; a phase-2 entry fills a slot phase 3 has no ready entry for ([selection](planning.md#selection)). Each plan names the base it was written against and is read again at the base it starts from:

1. **#1201's third PR** (`NGRF`, `AIPL`, `GSDT` and the script save stream, 320 to 380 net lines); it closes #1201.
2. **#1227's third PR** (airport and airport-tile definitions, 90 to 135; its implementer reports to root under 100). #634 waits on it.
3. **#1243's first PR** (script text encoding with the story button, news and viewport wrappers, 125 to 180).
4. **#906's first PR** (order lists, `ORDR` and `ORDL`, the codec's Rust struct-list handler, 150 to 200). The vehicles wait on it.
5. **#638's first PR** (persistent storage with `ObjectSpec`, 160 to 210). #635 and #1227's fourth PR wait on it.

Ready to plan, in this order, one planner at a time while four implementers run:

- **#1192's sixth PR** (sprite-group records and their pool, 150 to 220), its last; #1268 merged the shared `NewGRFSpriteLayout` it follows.
- **#637/#497** (engines), which followed #1192's fifth PR (#1270, merged).
- **#725's second PR** (about 900 lines of fixtures).
- **#638's fourth and fifth PRs** (depot and sign pools; goal, story and league pools), which wait on nothing; #1243's second PR goes before both.

To plan when the PR each follows is in review:

- **#717** (link graphs) and **#656/#598/#599** (vehicles), after #906's first PR: `LGRP` uses its struct-list handler, and the vehicle record's order fields follow its order list.
- **#906's second PR** (order backups, `BKOR`, 170 to 230), **#638's second and third**, **#1243's second** and **#1227's fourth** (after #498 in #638's first).
- **#634** after #1227's third PR and #717; **#635** after #638's first PR (#1265 merged its house definitions); **#907** (companies and groups), which #1264 unblocked, when a slot's chain reaches it.

Networking (#730, #1199, #668) is phase 5's ([ADR 0057](adr/0057-networking-moves-to-phase-5.md)). Root plans the next entry when a dispatch leaves the queue without a planned one ([team](team.md#ready-queue-and-pipelining)); every agent root starts counts toward the host's five ([slots](team.md#slots)).

Two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

## Resume checkpoint

Paused at the user's request since 22:10Z on 2026-12-18; updated past out-of-cycle merges 235 (#1273) and 236 (#1274, closing #1266) at `5a4af1a1e0` on 2026-12-19. The merge queue is empty, no PR is open, and no merge is waiting for a rollback. No agent or job of root's is running.

| Work | Head | Next action | Jobs and CI |
| --- | --- | --- | --- |
| Open drafts | none | | |
| The five planned entries of the [ready queue](#ready-queue) | their plans, each naming the base it was written against | Dispatch in the queue's order, phase 3 first, reading each plan again at the current base | None |
| The entries ready to plan (#1192's sixth PR, the engine pools, #725's second PR, #638's fourth and fifth) | | One planner each, in the queue's order | None |
| Speed set | anchored at merge 235 (`674fbd1dbc`, #1274) | Ready for merge-239 stocktake projections | None |
| Platform cadence | last run at merge 231, red on the test #1272 fixed | Dispatch one on resume: none has run since merge 231, and `Mac OS (arm64 - Debug)` has not passed since before merge 214 | None |

On resume, root reads **#1170** and **#1277** (fathoms launched by steering 44), dispatches a platform cadence, starts a `/fathom` thread for **#1134** when host headroom allows, fills slots from the ready queue, and starts the planners it lists. After these, in order:

1. The next stocktake is after merge 239 (two merges away); open its tools batch seeded by **#1278** (closing **#1077**).
2. Steering 45 compares phase 2's next two ports (#2 and #3 after `#1267`) line by line and judges **#1170**, **#1277** and **#1134**.

The merge-233 census is in `.local/winddown-233/`, the merge-227 stocktake's counts in `.local/stocktake-227/` with its profile in locked `.local/worktrees/root-stocktake-227`, and the phase-2 plan's counts in `.local/phase2-plan/`. Earlier: `.local/stocktake-215/` with locked `.local/worktrees/root-stocktake-215`, `.local/stocktake-203/`, `.local/winddown-200/`, `.local/stocktake-191/` with `.local/worktrees/root-profile-merge191`, steering 43's audits in `.local/steering-43/audits/` and steering 44's audits in `.local/steering-44/audits/`.

Root's rulings of the session of 2026-12-18 are on their issues and PRs: #1251 and #1259 (suppression records under `expect`), #1250 and #1252 (the seventh TTO engine field), #1201 and #1194 (the order of their third PRs), #1192 (its fourth, fifth and sixth PRs), #638, #906 with #656 and #736, #1227, #1266, #1264 (a third records review), #1134 (the red cadence) and #716 (the phase-2 plan). Those of 2026-12-10/11 are on #1172–#1178, #1190, #1196, #1213, #1216, #893, #669, #1192, #730, #1194, #573, #668 and #1199–#1201. Plan review is capped at two rounds ([planner brief](planner-brief.md#plan-review)).

The standing implementer limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)); the user raised it to four for the session of 2026-12-18, which has ended. The [role table](team.md#roles-and-models) gives each role's model and effort.

`CI_MACOS_HEAVY` is unset, `CI_ON_DEMAND` is `true` and `CI_QUEUE_SAVES_CACHES` is `true`. The hooks of #927 are installed in the shared clone (`python3 tools/git_hooks.py install`).

Flakes and limits carried forward:

- #693: `network-protocol-loopback` stalls are the original's `TCPConnecter` race (#1016); the harness retries once on that signature and counts the retry. `admin-protocol` timed out once on 2026-12-18 waiting for a client-join packet and passed on rerun; it has no such retry. `content-protocol` evidence misses remain unexplained (1 reference-side failure in #1198's queue run, passed on retry). Keep `.local/retained-network-693` and the linked artifacts.
- A system library upgrade or root `Cargo.toml` `[profile]` change trips the speed anchors' identity guard; a quiet pass re-anchors ([speed](#speed)). Anchored at merge 235 (`674fbd1dbc`) by #1274.
- A child's last report can fail to reach root (#710); a `gpt-6.2-sol` reviewer can stop on a host approval prompt (#710).
- An implementer started at medium effort does not see its host effort; root's spawn message names the model and effort to sign.
- P2000 Callgrind counts carry bimodal `±0.45%` wall-clock load noise (`VideoDriver_Null::MainLoop` → `UpdateWindows()`, [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372)); compare base and head under similar load on one day.
- The push hook refuses a push to `rust-migration` while the merge queue holds an entry (#1088).
- Metric scope completeness stays with #736's end-state inventory. No later phase is selected.

Retained state for housekeeping:

- `/` has 3.1 TB free. The locked `.local/worktrees/root-893-deep` and `.local/893/` (31 GB) are free to go: #893 is closed and #1262 has merged. Keep the locked `.local/worktrees/root-speed-anchors-236` and `.local/speed-pass/20261219-merge235-674fbd1` (the merge-235 anchors installed by #1274), the locked `.local/worktrees/root-stocktake-227` with `.local/stocktake-227/` until the next stocktake's profile, and `.local/phase2-plan/` (cited by #716). `.local/worktrees/root-profile-merge210`, `.local/speed-pass/20261216-merge210-a9e33ee`, `.local/worktrees/root-stocktake-215`, `.local/stocktake-215/` and `.local/counts-1228/` are free to go.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge191`, `.local/worktrees/root-profile-merge179`, and `.local/worktrees/root-profile-merge145` (for #275's clock question); `.local/worktrees/root-profile-merge167`, `-merge155`, `-merge131`, `-merge119` and `root-speed-anchors-179` are free to go. Preserve `.local/speed-pass/` anchors (`20261210-merge179-764d26e`, `20261123-hardware-f80cbaf`), `.local/integration-records/`, frozen runtimes and retained simulation evidence.
- Keep `.local/stocktake-191/`, `.local/stocktake-203/notes.md`, `.local/winddown-200/` and `.local/phase3-plan/` until phase 3's first-wave owners have merged. `.local/stocktake-179/`, `-167/`, `-155/` and `.local/winddown-166/` are free to go.
- Keep `.local/steering-44/` (cited by #1170, #1277, #1134, #1278, #1077, #736, #896, #939, #275, #1041, #1042), `.local/steering-43/` (cited by #1170, #1134), `.local/steering-42/` (cited by #1170, #1134), `.local/steering-41/audits/` and `.local/steering-40/work/` until those cases close. `.local/steering-39/` and `.local/steering-38/` are free to go.
- Keep `t3-f6bd08df` (three unpushed docs commits), `t3-f4cf7a0b` (`125ea2440a`), `t3-20fec9ce` (private plan), origin `preserve/housekeeping-foundation-6ab9c20e5d`, `.local/worktrees/root-profile-125`, `-119`, `-113`, `t3-a490295e`, dirty/staged trees (`t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`), `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Keep the pinned original unchanged.
