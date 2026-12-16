# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

Measured by steering 43 at merge 200 (`2dfa4685f9`, #1220) on 2026-12-11, after root's 33-merge session (`842bc67f`, merges 168–200; 36 merges since steering 42 at merge 164, 31 running hours). Navigation took the same census at merge 200 ([Phases](#phases)). Zero rollbacks since merge 32; 0 open PRs; 0 unplaced issues; `/` has 3.2 TB free. The platform cadence after merge 199 (`48751274569`) passed on attempt 2 via the 11:35Z catch-up run, and merge 200's push `Quick validation` passed.

- **Closure has four code PRs plus exit evidence left:** speed repair **#1223**, then #1190's **M1b** (corrected to 133 eager sites), **M3** and **M2** (closing #734, #735, #892 and #500), plus **#1221** (tools batch, before #893), a quiet speed pass to re-anchor the four #1219-changed Padhattan scenarios, and **#893** exit evidence. Every Rust file is finished (421 of 421, 292,970 lines, 0 unfinished), every scalar wrapper field is private (0 surviving M4 write-to-temporary bugs across all 421 `.rs` files), #997 is closed, and #892 is at 0 runtime assertion macro sites (24 const assertions).
- **Fork C++ is at 264,785 lines** (`−879` since merge 164, `−28/h`; `−67` since merge 191, `−8/h` over 8 running hours). Original C++ retired is **63,909 / 284,355 (22.48%)** (simulation 42,176 / 61,148, 68.97%). Boundary: 2,052 callback slots (`−127` since merge 179, `−21` since merge 191) and 1,552 textual exports; rebound-callee baseline is at 52 rows (from 74 at merge 179). Tooling is 95,263 code lines (`+6,776` since merge 164).
- **Slot time and pace (session `842bc67f`, 4,487.7 implementer slot-minutes, 1.16 merges/h across m165–200):** **Preflight is now #1 at 32.6%** (`1,462.5m`: `29.2%` active + `3.4%` slot-wait; 171 full runs since #1171, 59 failed, median `395 s`, `1,154.1` active + `179.8` wait job-min), ahead of **FIX 30.4%** (`1,365.2m`) and **Editing 26.7%** (`1,196.4m`). Idle slot share fell from `7.4%` to **`0.1%`** (`4.6m`, 0 unregistered gaps `>= 60 s`) after #1169; the #1178 two-build-slot lock held CPU stall share under 40% (`0/74` readings `>= 40%`, max `31.8%`, down from `51.3%` peak).
- **Post-recheck unread fixes are the #2 systemic risk (#1222):** across merges 165–200, **28 of 33 re-checks (84.8%)** returned `findings to remediate` (`98.7%` from incomplete or buggy stage-1 fixes, not scope creep), landing **28 of 36 PRs (77.8%)** with unread re-check-triggered commits (`31` operational commits across `23` PRs, only `1/31` reaching root) and **14 confirmed escaped defects across 9/28 PRs (32.1%)**, including three bugs in #1215's `deep --continue` and `port-metrics.py` cache now queued in #1221.
- **Speed rose at merge 200 and its cause is proven (#1223):** fresh merge-200 Callgrind counts show **Opus +1.14% (`+290.7M`)** and **Grok +1.25% (`+306.9M`)** vs merge 191 (`1.2508x` / `1.2803x` projections; records `1.2967x` / `1.3224x` vs `1.520x` band). M1's `+361.8M` Grok / `+351.8M` Opus rise is `World::asserted` passing `&dyn Fn` to `asserted_retry` (stack-spilling closures across 1,659 sites), NOT eager assertions; and `services_assert::asserting()`'s runtime pointer chase risks another `+250–500M` on M1b unless #1223 makes it a build-time feature first ([speed](#speed)).
- **Paid CI (#896):** `$25.896` across merges 165–200 = **`$0.719/merge`** (`$0.707` in steering 41), `$0.000` paid macOS, `35/35` (100%) `CI_QUEUE_SAVES_CACHES` hits.
- **Phase 3 is planned in full (#669)** ([After cleanup](#after-cleanup)): eight first-wave owners have reviewed first-PR plans and three more (F2, afterload's no-pool part, and A5's first-wave part) open at dispatch. `python3 docs/skills/steer/issues.py` reads `70 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`. Near-full reproduction is not met.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 4, `--no-renames` against the pin, cached by revision since #1215).

| Measured quantity | Merge 191 | Merge 200 | Change per running hour (m192–200, 8 h) |
| --- | ---: | ---: | ---: |
| Original C++ remaining | 220,449 | 220,446 | 0 |
| Fork source glue, including generated records | 26,017 | 25,974 | −5 |
| Compiled source and generated records C++ | 246,466 | 246,420 | −6 |
| Tracked tools C++ evidence | 14,606 | 14,610 | +1 |
| ABI-generated non-record C++ evidence | 3,780 | 3,755 | −3 |
| Measured fork C++ series | 264,852 | 264,785 | −8 |
| Original C++ retired, of 284,355 | 63,906 (22.47%) | 63,909 (22.48%) | 0 |
| Simulation C++ retired, of 61,148 | 42,175 (68.97%) | 42,176 (68.97%) | 0 |
| Historical regex exports / callback slots | 1,552 / 2,073 | 1,552 / 2,052 | 0 / −2.6 |
| Shared-accessor / rebound-callee / orphan-export baseline rows | 15 / 58 / 11 | 14 / 52 / 11 | |
| Exports held only by uncalled members (baseline only shrinks) | 19 | 19 | |
| Uncalled C++ free functions in #1077's baseline | 0 | 0 | |
| Candidate-compiled embedded C++ outside census (`COMMAND_SOURCE`) | 857 | 857 | |
| Reference-only oracle recipes outside census | 344 | 344 | |
| Rust / tooling code lines | 244,587 / 91,713 | 245,454 / 95,263 | +108 / +444 |

The census by source area and the phase that removes each is in [Phases](#phases).

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. No retained profile loads a NewGRF or runs a script, so the sprite-group evaluator's cost and #1160's ScriptList iteration cost are unmeasured ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139)). #503 deep checks remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`. Every Rust file has been finished since merge 179, so the tree's figure and the finished files' are one figure. Root adds the next column at its stocktake ([selection](planning.md#selection)).

| Stream | Inventory | Merge 179 | Merge 191 | Merge 200 |
| --- | --- | ---: | ---: | ---: |
| #734 | Workset files with a finished pass | 413 of 413 | 421 of 421 | 421 of 421 |
| #734 | Workset lines in finished files | 287,350 | 292,006 | 292,970 |
| #734 | Lines left in unfinished workset files | 0 | 0 | 0 |
| #734 | Lines in unfinished Rust files no workset holds | 0 | 0 | 0 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 321 | 302 | 301 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 526 | 513 | 512 |
| #734 | Transparent wrapper types / named constants | 459 / 3,855 | 460 / 3,859 | 460 / 3,806 |
| #734 | Literal sites standing for a named value | 0 | 0 | 0 |
| #734 | #892's production assertion macro sites at run time (`debug_assert*!` / `assert*!` / `unreachable!`), with compile-time `assert!` beside them | 36 in 16 files (0 / 14 / 22). Compile-time 23 | 1 in 1 file (0 / 1 / 0). Compile-time 23 | 0 in 0 files (0 / 0 / 0). Compile-time 24 |
| #735 | Functions over seven parameters | 43 (42, 1, 0) | 42 (42, 0, 0) | 42 (42, 0, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 28 / 4 | 27 / 4 | 27 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,604 / 4,738 | 14,606 / 4,733 | 14,610 / 4,731 |
| #738 | Rule corpus lines, without `docs/workflow-lessons/` | 4,409 | 4,409 | 4,420 |
| None | Ruff rows | 282 | 282 | 282 |

`python3 tools/code-standards-inventory.py --worksets` reads `docs/worksets.md`: 421 entries, all finished, none without a file and no Rust file outside them. What the analyzer still counts is what the sweeps read and kept with a record: the 42 long signatures are all exports, which [porting](porting.md#design-faults) allows as positional shims; `#892` is at 0 runtime assertion macro sites (the 24 compile-time assertions are the original's `static_assert`s); the missing comment lines and bare integers are mostly export parameters and ABI records. #734, #735, #892 and #500 close on these figures when closure's last PR (M2) merges.

Counting commands:

- **#734:** the lines left are the `wc -l` of every Rust file under `rust/openttd-kernels/src` that `migration/finished-files.txt` does not list, in a workset or not; `python3 tools/code-standards-inventory.py --worksets [--head REV]` gives both parts. Run `python3 tools/code-standards-inventory.py [--head REV]` for the tree; its `Assertion macros` line gives #892's sites, run-time and compile-time apart.
- **#735:** use the tracked long-signature inventory counter, `migration/clippy-debt.json` (`too_many_arguments` keys) and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy and Ruff rows:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `python3 tools/orphan-exports.py --report-uncalled`, `wc -l` of the three baseline files, and the debt files (keys are `sites` entries, diagnostics the sum of their list lengths). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|workflow-lessons/)') | wc -l`. `docs/workflow-lessons/` holds a report and guide for other repositories, no rule of this fork.

### Speed

Steering 43 Audit D measured merge 200 (`2dfa4685f9`, 6/6 equal on an idle host) against the merge-191 stocktake profile (`037ce3e1d2`, retained in locked `.local/worktrees/root-profile-merge191`) and the quiet speed-pass anchors of merge 179 (`.local/speed-pass/20261210-merge179-764d26e`, 206 observations, installed by #1195). Starting at merge 199 (`#1219`), `prepare_game` clamps off-map save viewports (`input-viewport.sav`), which changed the four Padhattan scenarios' inputs and made their merge-179 anchors and pre-#1219 reference ratios stale until the next quiet speed pass.

| Scenario | Original Ir (m191) | Candidate Ir (m191) | Candidate Ir (m200) | Change m191 → m200 | Change vs m179 anchor | Projected wall ratio (m200) | Record (2-pass mean carried) | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,265,591,419 | 2,740,867,445 | 2,734,156,765 | −0.25% | −0.50% | 1.1576x | 1.1650x | 1.235x |
| Opus | 21,773,203,531 | 25,566,889,501 | 25,857,612,098 | +1.14% | +0.94% | 1.2508x | 1.2967x | 1.52x |
| Grok | 20,969,141,816 | 24,523,729,097 | 24,830,617,620 | +1.25% | +1.08% | 1.2803x | 1.3224x | 1.52x |
| P1996\* | 3,607,882,766\* | 4,367,508,365\* | 4,352,997,693 | −0.33%\* | −0.31%\* | stale\* | stale\* | 1.52x |
| P2000\* | 6,061,039,175\* | 7,178,002,520\* | 7,173,564,494 | −0.06%\* | −0.15%\* | stale\* | stale\* | 1.52x |
| P2016\* | 11,333,340,069\* | 13,307,507,368\* | 13,248,995,557 | −0.44%\* | −0.64%\* | stale\* | stale\* | 1.52x |
| Drawing\* (diagnostic) | 2,149,003,756\* | 2,153,657,511\* | — | — | — | stale\* | | |

\* Padhattan anchors and pre-#1219 reference ratios are stale after #1219's viewport clamp (`+4.66M` Ir / `+0.11%` on P1996 from the input change alone). TGP, Opus and Grok inputs did not change.

No scenario is in its band. A projection is the anchor pass's wall ratio raised by twice any rise in instructions since the anchor ([speed](speed.md#instruction-projections)). Grok's projection rose `+2.16%` since merge 191 (`0.84 pp` under the 3% trigger).

**Attribution and repair (#1223, ordered before M1b):** M4 (`#1211`–`#1217`) improved Opus and Grok by `−0.60%` (`−153.5M` / `−147.3M`), then S6 (`#1218`) added `+92.5M` Opus / `+92.4M` Grok (cross-CGU inlining shifts on four non-`#[inline]` helpers) and M1 (`#1220`) added `+351.8M` Opus / `+361.8M` Grok. Callgrind and x86-64 disassembly prove M1's rise is `World::asserted` / `TileTypeAccess::asserted` (`tile_map.rs:294-317, 369-381`) passing `&read` as `&dyn Fn` to `#[cold] #[inline(never)] fn asserted_retry`, which spills captured locals into pointer-struct closures on the hot path across 1,659 sites (`+388.8M` Grok / `+371.4M` Opus across four callers alone) — M1b will fix `0%` of it on `OPTION_USE_ASSERTS=ON` builds and risks adding another `+250–500M` Ir unless `services_assert::asserting()` becomes a build-time `const` feature first. **#1223** repairs all four causes (`~430–500M` Ir recovery) ahead of M1b; the quiet speed pass re-anchors all seven scenarios at M2's merge right before #893.

**The original's count is cached by the measurement's identity** (`tools/simulation/instructions.py`), and since #1215 requires two agreeing measurements within 0.25% before serving from cache ([speed](speed.md#instruction-projections)). A system library upgrade trips the anchors' identity guard, and unattended upgrades run daily: a quiet pass of about eight minutes re-anchors. The one measured noise figure for a play save is the 0.031% of a repeated candidate count ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)).

## Course

- Execution order: the cleanup stage, then phase 3 readers, then phase 2 storage with each pool's save/load, then phases 4, 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0003](adr/0003-work-order-cleanup-readers-storage.md)).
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
| Network | 12,713 | 3,278 (+6) | 9,435 (−6) | 997 (−78) | 10,432 (−84) | Phase 3; network GUI and platform sockets/HTTP in phase 5 |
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
| 1 | Cleanup | #734: 421 of 421 Rust files finished (292,970 raw lines, 0 unfinished); #892 at 0 runtime assertion sites; #997 closed; #735 at 42 export-only long signatures (0 helpers, 0 commands); #736 at 14,610 tools C++, 4,731 fork test glue, and 857 candidate embedded C++ (`COMMAND_SOURCE`), all classified with retiring owners; #737 and #738 closed. Remaining: **3 PRs of #1190** (M1b, M3, M2) and **#893** exit evidence | #1190's M1b, M3 and M2 merged (closing #734, #735, #892 and #500 on the inventories) and #893's coverage, seeded-fault pilot and all-member deep check read and findings handled under [deep checks](deep-checks.md#policy). #736's classification holds (no movable file remains). Read each end state from the code and inventories, not from issue state | Current (final tail: 3 PRs + #893) |
| 2 | Phase 3: readers (script API, NewGRF, network, content, admin, save/load outside pool chunks) | Planned in full on #669: 419 files (38,467 lines at m177), 27,474 in phase-3 owners (after `#1201`'s ruling moved 402 lines of `gamelog_sl` to phase 4) and 10,993 in later phases (4,384 pool/map chunks phase 2, 550 phase 4, 5,002 GUI/platform phase 5, 1,057 VM shims phase 6). First wave: 8 reviewed first-PR plans (`#1192`, `#730`, `#1199`, `#668`, `#573`, `#1201`, `#1194`, `#1200`; 6,960–8,795 net C++) plus 3 body-counted owners to open at dispatch (F2, 425–830; S3 no-pool afterload, ~1,070; A5 first-wave text/service-backed wrappers, 225–345) | First wave merged and every owner waiting on a pool named in that pool's phase-2 record. Every remaining body in these buckets has a named later owner (VM shims phase 6, GUI/platform phase 5, `gamelog_sl`/`newgrf_profiling` phase 4, pool chunks/afterload/second-wave scripts phase 2). All-member deep check at phase-3 exit ([ADR 0017](adr/0017-deep-checks-on-request.md)) | Next; planned in full; first dispatch waits on #893's report |
| 3 | Phase 2: storage, each pool with its save/load chunks, afterload conversions and second-wave script APIs, then the map | 11,235 compiled lines in storage, 4,384 save/load chunk lines, ~2,200–2,600 pool-specific afterload lines (S3 split), second-wave script APIs (A2, A3, A5 lists), logic residue assigned to pool owners, record field routes in the 12,342-line boundary layer, and 857 embedded `COMMAND_SOURCE` lines (#634) | Rust owns every pool's records, slots, allocation, iteration, lifetime, save/load and afterload, then map allocation and remaining map bodies; no Rust-used field behind a native service | Queued; placement in [reader and pool placement](design/reader-pool-placement.md); root plans in full once phase 3's last first-wave owners are dispatched |
| 4 | Support | About 32,500: support 20,991, graphics and viewport 10,970, `gamelog_sl` (402) and `newgrf_profiling` (148), plus their data tables and startup | As in [planning](planning.md#goal-and-phases) | #3; planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |
| 5 | GUI, drawing and platform | About 64,200: GUI 52,228 and platform 11,935, plus simulation/reader GUI and data-table drawing | As in [planning](planning.md#goal-and-phases) | As phase 4 |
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

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The merge-180–191 batch merged as #1197 (merge 182) and the merge-192–203 batch as #1215 (merge 197). **#1221** is the next batch and merges **before #893's deep run** (and before phase 3): whole-crate code-standards residue gate retiring `migration/finished-files.txt`, `port-metrics.py` candidate embedded C++ (`COMMAND_SOURCE`) and `.rs`/oracle split, plus steering 43's verified tools fixes ([comment on #1221](https://github.com/fetch-laboratories/openttd-rust/issues/1221#issuecomment-7630125488)): `deep.py` empty `scenarios: []` latch, `continuation.py` `.cpp.o` / `compile_commands.json` hashing, `test_budget_ends_the_call_through_the_real_nesting` load flake (5 failed runs), `port-metrics.py` nested cache check, `background-wait-guard.py --audit` chunk reset, `job-stop-guard.py` `<<<` split, `compile-check.py` comparison lock, `generate-abi.py` nested comments/unmasked scan, and `test-preflight.py` signal test. New inventory visibility is not C++ deletion.
2. **The shared-service family:** merged through merge 179 (#982, #1001, #1005, #1008, #995, #1006, #1033, #1020, #1028, #1011). Left: the shared crate (#998, with strgen's port in phase 4).
3. **#734/#735 file passes.** Complete at merge 179 (421 of 421 Rust files finished; #1175 F6a/F6b merged at merges 180 and 183, and #1196 speed repair at merge 189).
4. **#736 test evidence.** No transfer remains; the classification table in #736's body closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)). Console fixtures and Catch2 files reaching live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers; 33 files (3,909 lines) of retained boundary evidence leave with their boundaries; `aircraft-range.cpp` retires with #656, `src/tests/train.cpp` with #725/#656, and `script-list-comparison.cpp` with the script API reader.
5. **#734 closure** (#1190) and **merge-200 speed repair (#1223)**. Completed: sweeps S1–S5 (#1202–#1205, #1208), private wrapper fields M4 A, S2b, S3a, S1, S3b, S2a, Z (#1206, #1209–#1212, #1214, #1217; 0 surviving write-to-temporary bugs), S6 (#1218), and assertion form M1 (#1220, closing #997). Remaining, in this order:
   1. **#1223 speed repair** (alone, **before M1b**): fix `World::asserted` `&dyn Fn` closure spills, make `services_assert::asserting()` a build-time `const` Cargo feature (`native-assert`) so M1b adds 0% overhead, add `#[inline]` to four cross-CGU helpers, and mark `not_reached*`/`bad_variant_access` `#[cold] #[inline(never)]`.
   2. **M1b** (#1190, alone, after #1223): convert the **133** true eager assertion sites ([steering 43 corrections on #1190](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7630126033) — **hoist side-effecting `town.rs:2725` `cmd_landscape_clear` out of the assertion**), with the four duplicate readers of M2 ruling 2 and the small surviving M1/closure defects listed in that comment.
   3. **M3**, then **M2** (#1190, each alone): M3 renames single-definition constants (rerun script at M1b's base); M2 renames `Cost`'s methods and sweep member names. M2's merge closes #734, #735, #892 and #500 on the inventory's figures.
   4. **#1221 tools batch** (may overlap M3/M2 on disjoint Python/tools files, or follow M2; must merge before #893's deep run).

   The three YAPF search-loop copies are #971's and stay; the map slots kept for the tunnel fixture and the link-graph worker are #565's. Closure makes no census of arithmetic sites.
6. **Quiet speed pass and #893 cleanup-exit evidence**, after M2 and #1221 merge and before the first phase-3 reader dispatch: first run the ~8-minute quiet speed pass (`simulate --instructions` + `speed prepare` + `speed collect`) and land the new anchors (replacing the four #1219-staled Padhattan rows and re-anchoring after #1223/M1b/M3/M2), then run one small-member `deep` + `deep --continue` smoke, then #893's coverage measurement, seeded-fault pilot and all-member deep check with implementers paused. Read the report and handle findings under [deep checks](deep-checks.md#policy) before dispatch.

## After cleanup

Phase 3 is planned in full in [the plan on #669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952), which gives each of the 419 remaining source files of the script API, network, NewGRF and save/load areas (38,467 lines) an owner or a named later phase. 27,876 lines are in phase-3 owners; 10,591 belong to later phases (4,384 of pool and map chunks to phase 2, 148 to phase 4, 5,002 of GUI and platform code to phase 5, 1,057 of VM shims to phase 6). The first reader dispatch waits on #893's report.

First wave: four chains with disjoint state, eight owners, each with a reviewed plan of its first PR and root's rulings on its issue. Under two implementers the first two slots take #1192 and #730.

| Chain | Owner | Net fork C++ removed, counted by its planner | Plan |
| --- | --- | ---: | --- |
| NewGRF | **#1192** F1, configuration, publication and actions | 2,350 to 2,900 | Five PRs. The first moves the loader table into a `*_table.h` header before it adds slots. The fourth moves `GRFConfig` and goes before the network and save/load parts that read it |
| Network | **#730** N1, core, content and discovery | 1,400 to 1,820 | Five PRs; closed draft #731's branch is a reference for the second only. The fourth ends #693's retry allowance. The row of `network_action.rs`'s 14 `session.unwrap()` joins the PR that retires the native-driven entries ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7602428847)) |
| Network | **#1199** N3, admin protocol (with `tcp_listen.h` and `ScriptAdmin::Send`) | 830 to 965 | Two PRs, on their merits: the evidence (about 650 lines), which waits on nothing, and the port (about 4,600 changed lines), after #730's third PR |
| Network | **#668** N2, coordinator, STUN and TURN | 740 to 810 | One PR, after #730's fifth; no real-time waits in CI |
| Save/load | **#573** S1, the codec | 400 to 500 | One PR, with growth records for about 35 callback slots |
| Save/load | **#1201** S2, chunk handlers of the families with no pool | 690 to 960 | Three PRs, after #573; `gamelog_sl` (402 lines) moves to phase 4 by root's ruling; the third (`NGRF`, `AIPL`, `GSDT` and the script save stream) after #1192's fourth and #1194's second |
| Scripts | **#1194** A4, discovery, configuration and orchestration | 380 to 610 | Three PRs. About 2,600 lines of its files are VM frames and stack conversions that stay for phase 6 |
| Scripts | **#1200** A1, infrastructure script APIs | 170 to 230 | One PR, beside #1194's second and third |

The eight come to 6,960 to 8,795 lines.

The owners #669 placed in a second wave were sized by a ratio of estimate to envelope, which the planners' counts of two script owners undercut by two thirds. Each is now counted from its bodies, by one agent each and no reviewer, in a comment on #669; the counts change where three of them belong:

| Owner | #669's estimate | Counted | Where it goes |
| --- | ---: | ---: | --- |
| [A2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601538688), world and economy script APIs | 850 to 1,250 | 250 to 390 | Two PRs: town, industry and subsidy after #635; station, airport and company after #634 and #907, which #669 did not name. 688 of its 2,035 lines stay for phase 6 |
| [A3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601568629), vehicle and order script APIs | 950 to 1,500 | 820 to 1,120 | Four PRs: engine after #637, vehicle after #656/#598/#599, order after #906, group after #907 |
| [A5](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601586238), story, text, list, goal and league APIs | 500 to 950 | 300 to 470 | The text encoder with the button, news and viewport wrappers (100 to 150) needs no pool and joins the first wave after #1194's third PR and #1200. The goal, story, league and sign wrappers (125 to 195) read their pools through services already and need not wait on #638. Its station and waypoint lists fold into A2 |
| **#1227** [F2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601670337), remaining feature definitions | 700 to 1,200 | 425 to 830 | **First wave**: no feature waits on a phase-2 record. Four PRs after #1192's second and third; the top 185 lines only after #498 |
| [S3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601623941), afterload and legacy conversion | 1,700 to 2,450 | 3,300 to 3,700 | **Split.** 101 of its statements touch one pool, so each pool port takes its own conversions with its chunks (vehicle 739 lines, town and industry 536, company 383, station 272, engine 141, order 97, small pools 90), and a statement that touches several goes with the last of them. The part that touches no pool is a **first-wave owner**: the 39 map-only conversions (635 lines), the old-savegame reader (243) and the old map fixes (192). `AfterLoadGame`'s own sequence moves last |

The no-pool script bodies the counts found (A2's date, settings, base, industry-type and airport-spec bodies, 25 to 45 lines; A3's cargo and order-rule bodies, about 93) are under [sizing](planning.md#sizing)'s floor alone and ride #1200's PR or the first-wave part of A5. F2 is #1227. Root opens the issues of afterload's no-pool part and of A5's first-wave part (text encoding, button/news/viewport, and the service-backed goal/story/league/sign wrappers; 225 to 345 net lines), and a planner plans each, when the first wave is dispatched. Phase 3 exits when the first wave has merged and each owner that waits on a pool is named in that pool's record.

Then storage, each pool with its save/load chunks and its afterload conversions, redone from current base with each closed draft's branch as reference (the branches are kept on origin, and each PR records its head and state): #656/#598/#599 vehicle (#714), #634 station/road-stop/cargo (#700), #638/#498 small pools (#723), #635 town/industry/subsidy (#704), #637/#497 remaining engine pools, #717 attachment, #725 YAPF with #971's shared search loop ([moved out of cleanup](https://github.com/fetch-laboratories/openttd-rust/issues/971#issuecomment-6860497422)), #906 orders, #907 companies and groups, then the map (#565's remainder). #716 tracks the all-pools closure. Each pool brief follows the [reader and pool placement](design/reader-pool-placement.md) design. Each pool's brief also names the script API bodies and the kept bindings on #734 that wait for it.

## Trackers and exclusions

- #156 (coverage gaps, whose lists are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043), #275 (speed), #724 and #710 (host) stay open trackers. #710 holds [steering 39's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7158594687), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7187324041) and [steering 41's host measurements](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7213331947) (0 lost wakes and 0 approval prompts in merges 115 to 120).
- #1058 owns `CargoSpec::array`, its defaults and its publication in phase 2, queued with the smaller records of #638 and #498; workset 04's growth record for the `CargoSpec` member slots names it.
- #500 closes with #734's closure. #168 and #199 are closed: #565, #717 and #734 own what remained.
- #693: #1015's work traced the `network-protocol-loopback` stalls to a thread race in the original's `TCPConnecter`, which can stay in `Resolving` for ever when its resolver finishes first (#1016, a `deferred-improvement`: neither build changes). The harness bounds its waits and retries a session once on that signature while the candidate's copy of the file is identical to the pinned original's, counting each retry in the run's report; stocktakes read the rate there. The `content-protocol` evidence misses stay open on #693: that scenario runs without network debug output, so its logs cannot show the race. The allowance ends when #730 ports the connecter.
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

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it; closure's parts are comments on #1190. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit, which the user lifts for a session by their usage.

Waiting, in this order:

1. **#1223** (merge-200 speed repair: `World::asserted`, build-time `native-assert`, cross-CGU `#[inline]`, `#[cold]` `not_reached*`), alone, before M1b.
2. **#1226** (#1190's part M1b: 133 corrected eager sites, hoisting `town.rs:2725`, four duplicate readers, and steering 43's surviving closure fixes), alone, after #1223.
3. **#1190 M3**, then **#1190 M2**, each alone (M2 closes #734, #735, #892 and #500).
4. **#1221** (merge-203+ tools batch: whole-crate residue gate, `port-metrics.py`, and steering 43's `deep.py`, `continuation.py`, `background-wait-guard.py`, `job-stop-guard.py`, `compile-check.py`, `generate-abi.py` and `preflight.py` fixes), in the second slot beside #1223 and the closure parts, since it edits tools files and no game code; it must merge before #893.
5. **Quiet speed pass** (re-anchors all seven scenarios including the four #1219-changed Padhattan rows on the post-M2 tip), then **#893** (small-member `deep --continue` smoke, then coverage, seeded-fault pilot and all-member deep check with implementers paused).
6. **#1199's evidence PR** (the admin-protocol scenario; it ports nothing), in a slot that no cleanup item can use, and merged before #893's runs ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1199)).

Planned for phase 3, dispatched after #893's report ([After cleanup](#after-cleanup)): the first PR of each of **#1192**, **#730**, **#573** and **#1194**, then **#1200**, **#1201** and **#668** as their predecessors merge, plus **#1227** (F2), and afterload's no-pool part and A5's first-wave part, opened at dispatch. Their plans cite bodies by file and function and are read again at the base they start from.

Root plans the next entry when a dispatch leaves the queue without a planned one ([team](team.md#ready-queue-and-pipelining)).

#998 is the work order for one host-buildable crate below `openttd-kernels`, selected no later than strgen's port in phase 4. Two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

## Resume checkpoint

Paused at the user's request.

The tip is merge 200 (`2dfa4685f9`), merged at 11:03Z on 2026-12-11, followed by navigation (`5abe5814c3`) and steering 43. No PR is open, no development agent is running and the merge queue is empty. Fathom agents for #1170 and #1222 are launched by steering 43 outside root's slots ([ADR 0053](adr/0053-a-fathom-takes-no-slot.md)).

| Item | Head | Next action | Running jobs or CI |
| --- | --- | --- | --- |
| #1223 speed repair | none | Plan and implement first, alone, before M1b: `World::asserted` by-value generic, build-time `native-assert` Cargo feature, four cross-CGU `#[inline]` helpers, `#[cold]` on `not_reached*`. Recovers `~430–500M` Ir and prevents M1b regression. | None |
| M1b (#1190) | none | After #1223. Write work order from steering 43's corrected 133-site list ([comment on #1190](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7630126033)), **hoisting side-effecting `town.rs:2725` `cmd_landscape_clear` out of the assertion**, plus M2 ruling 2's four duplicate readers and steering 43's surviving closure fixes. Alone, with six scenarios counted. | None |
| M3 (#1190) | none | Planned and ruled ([plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7599970077), [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7600240948)). After M1b, alone; rerun script at base. | None |
| M2 (#1190) | none | Planned and ruled ([plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7612884577), [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7613101463)). After M3, alone. Closes #734, #735, #892 and #500 on the inventories. | None |
| #1221 tools batch | none | Plan and merge before #893 (may run beside M3/M2 on disjoint tools files): navigation's whole-crate residue gate and `port-metrics.py` split, plus steering 43's verified `deep.py`/`continuation.py`/`test-deep.py`/`background-wait-guard.py`/`job-stop-guard.py`/`compile-check.py`/`generate-abi.py`/`test-preflight.py` fixes. | None |
| Quiet speed pass | none | After M2 merges (while implementers pause for #893): `simulate --instructions`, then `speed prepare` and `speed collect` ([speed](speed.md#speed-passes)), and anchor PR replacing the four #1219-staled Padhattan scenarios and capturing #1223's gain. | None |
| #893, exit evidence | none | After M2, #1221 and quiet speed pass: one small-member `deep` + `deep --continue` smoke (steering 43 Audit A already reviewed #1215's `2b78a597a3..5f274f2a48` and placed its bugs in #1221), then coverage, seeded-fault pilot and all-member deep run with implementers paused. | None |
| Phase 3, first wave | none | After #893's report ([After cleanup](#after-cleanup)) and #1222's fix. Open F2, afterload's no-pool part, and A5's first-wave part at dispatch. | None |
| Stocktake | none | After merge 203; root's notes toward it are in `.local/stocktake-203/notes.md`. | None |
| Platform cadence & merge 200 push | `2dfa4685f9` | Cadence `48751274569` (merge 199) passed on attempt 2 via 11:35Z catch-up; merge 200 push `Quick validation` passed. Next cadence after merge 204. | None |

The merge-191 stocktake's counts are in `.local/stocktake-191/` and its profile in `.local/worktrees/root-profile-merge191`; the merge-200 wind-down counts are in `.local/winddown-200/` and steering 43's audits in `.local/steering-43/audits/`.

Root's rulings of the 2026-12-10/11 session are on their issues (#1172–#1178, #1190, #1196, #1213, #1216, #893, #669, #1192, #730, #1194, #573, #668, #1199–#1201). Plan review is capped at two rounds ([planner brief](planner-brief.md#plan-review)).

The implementer limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)). The [role table](team.md#roles-and-models) gives each role's model and effort.

`CI_MACOS_HEAVY` is unset, `CI_ON_DEMAND` is `true` and `CI_QUEUE_SAVES_CACHES` is `true`. The hooks of #927 are installed in the shared clone (`python3 tools/git_hooks.py install`).

Flakes and limits carried forward:

- #693: `network-protocol-loopback` stalls are the original's `TCPConnecter` race (#1016); the harness retries once on that signature and counts the retry. `content-protocol` evidence misses remain unexplained (1 reference-side failure in #1198's queue run, passed on retry). Keep `.local/retained-network-693` and the linked artifacts.
- A system library upgrade trips the speed anchors' identity guard; a quiet pass re-anchors ([speed](#speed)).
- `tools/test-deep.py`'s `test_budget_ends_the_call_through_the_real_nesting` failed 5 full preflights under load; fixed in #1221.
- A child's last report can fail to reach root (#710); a `gpt-6.2-sol` reviewer can stop on a host approval prompt (#710).
- An implementer started at medium effort does not see its host effort; root's spawn message names the model and effort to sign.
- P2000 Callgrind counts carry bimodal `±0.45%` wall-clock load noise (`VideoDriver_Null::MainLoop` → `UpdateWindows()`, [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372)); compare base and head under similar load on one day.
- The push hook refuses a push to `rust-migration` while the merge queue holds an entry (#1088).
- Metric scope completeness stays with #736's end-state inventory. No later phase is selected.

Retained state for housekeeping:

- `python3 tools/housekeeping.py --apply` ran after merge 200's checkpoint commit; `/` has 3.2 TB free.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge191`, `.local/worktrees/root-profile-merge179`, and `.local/worktrees/root-profile-merge145` (for #275's clock question); `.local/worktrees/root-profile-merge167`, `-merge155`, `-merge131`, `-merge119` and `root-speed-anchors-179` are free to go. Preserve `.local/speed-pass/` anchors (`20261210-merge179-764d26e`, `20261123-hardware-f80cbaf`), `.local/integration-records/`, frozen runtimes and retained simulation evidence.
- Keep `.local/stocktake-191/`, `.local/stocktake-203/notes.md`, `.local/winddown-200/` and `.local/phase3-plan/` until merge-203 stocktake / phase-3 dispatch. `.local/stocktake-179/`, `-167/`, `-155/` and `.local/winddown-166/` are free to go.
- Keep `.local/steering-43/` (cited by #1170, #1222, #1134, #1223, #1221, #1190), `.local/steering-42/` (cited by #1170, #1134), `.local/steering-41/audits/` and `.local/steering-40/work/` until those cases close. `.local/steering-39/` and `.local/steering-38/` are free to go.
- Keep `t3-f6bd08df` (three unpushed docs commits), `t3-f4cf7a0b` (`125ea2440a`), `t3-20fec9ce` (private plan), origin `preserve/housekeeping-foundation-6ab9c20e5d`, `.local/worktrees/root-profile-125`, `-119`, `-113`, `t3-a490295e`, dirty/staged trees (`t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc`, `t3-e130d5a3`), `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Keep the pinned original unchanged.
