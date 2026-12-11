# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

Measured by root at the wind-down at merge 200 (`2dfa4685f9`, #1220) on 2026-12-11: the census, the inventory and the baselines below are retaken there. The last stocktake was at merge 191 (`037ce3e1d2`); what it measured and this did not (preflight runs, the fathom numbers, issue placement by `issues.py`, the profile under [speed](#speed)) stands as that stocktake left it, and navigation took the census of merge 164 ([Phases](#phases)). Merges 192 to 200 took 8 running hours, under four implementers at the user's word for the session until the user asked at 08:14Z for the slots to clear. The platform cadence after merge 194 passed on every job; the one after merge 199 read `unbuilt` for one macOS job that no hosted runner took. No rollback has happened since merge 32.

- **Closure has three parts left.** Every Rust file is finished (421 of 421), every scalar wrapper's field is private, and a failed Rust assertion reports its own text and site (#997 is closed). #892 is at no run-time assertion macro site, from 36 at merge 179; the 24 compile-time assertions are the original's `static_assert`s. What the stage still owes is M1b, M3 and M2 of #1190 and then #893's exit evidence ([cleanup work order](#cleanup-work-order), [resume checkpoint](#resume-checkpoint)).
- **Fork C++ is at 264,785 lines** (264,852 at merge 191, 265,425 at merge 179): 67 fewer since merge 191, 8 a running hour. Closure deletes bindings, not ports: the boundary has 2,052 callback slots (21 fewer; 127 fewer than at merge 179) and 1,552 textual exports, and the rebound-callee baseline is at 52 rows (74 at merge 179). Original C++ retired is 63,909 lines, 22.48% (simulation 42,176 of 61,148, 68.97%). Tooling grew by 3,550 code lines, most of it the tools batch's `deep --continue` and its tests. Fork C++ falls by ports again when phase 3 starts.
- **Pace was 0.92 merges a running hour in merges 180 to 191, from 1.33, and 1.1 in merges 192 to 200.** The interval's PRs were closure's sweeps and wrapper-field parts, each across files that several chains share, and preflight shows the cost: 33 of 79 full runs failed (7 of 32 in the window before), 14 of them on the Rust checks and 8 on the Python lint policy, and runs waited 153 minutes in all for a build slot (15). The numbers are on #1170 for steering.
- **Phase 3 is planned further than its first dispatch** ([After cleanup](#after-cleanup)): the first PR of eight first-wave owners is planned and ruled, and the five second-wave owners are counted from their bodies, which moves two of them into the first wave and splits a third across the pool ports. Near-full reproduction is not met. `python3 docs/skills/steer/issues.py` ended `70 open: 4 unplaced, 1 excluded, 0 roadmap exclusions without an issue` before this commit, which places the four (#1199, #1200, #1201 and #1213); the excluded issues were not each read.
- **The host held four implementers.** The five-minute CPU stall share was under 40% at each of root's readings (31.8% at most, with three preflights and an instruction count overlapping). The ten-minute spacing between building starts stays.
- **What reviews did not read.** A fix made after a PR's re-check has no reviewer: #1206 has three such generator fixes, #1211 and #1212 one each, and root read #1203's. `native` passed only at a head before the review fixes on #1205, #1206 and #1208; Quick, preflight and the queue's Full run covered each final head. 13 post-review commits of seven PRs carry no `Found-by:` trailer and 13 of #1204 carry it outside Git's trailer block (#1213).
- **The stocktake's one unexplained failure was the harness's, and is fixed.** Three source saves hold a main viewport off their map, and the original moves it to the map edge only when a millisecond passes between two clock reads, so both games' exit saves depended on host timing (#1216). The harness now launches every save with its viewport where the clamp leaves it; the saves in Git are unchanged. The four Padhattan speed scenarios have a changed input since then and their anchors are stale until a quiet speed pass ([speed](#speed)).
- **Instruction counts rose at the end of the interval and no profile was taken at merge 200.** By their PRs' own counts, the assertion form raised Opus by 1.38% and Grok by 1.48% (about half of it in `movement::Context::get_slope_pixel_z`, which has moved with code layout under four unrelated PRs, the rest in the track follower and the road controller), and S6 raised the three it counted by 0.26% to 0.38%. On the anchors that puts Grok's projection near 1.28x and Opus's near 1.25x against a band that starts at 1.52x. Whether a repair like #1196 is owed is for the next profile to say.
- **The fathom numbers:** 1 turn end left a job unheld (after the tip; the job finished three minutes later and the host stopped none), and 2 same-head probe-compile pairs. Steering reads them.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 4, which pairs no renames against the pin; since #1215 it caches its result by revision).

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
| Uncalled C++ free functions in #1077's baseline | 0 | not recounted | |
| Embedded C++ outside the census: oracle recipes | 344 | 344 | |
| Rust / tooling code lines | 244,587 / 91,713 | 245,454 / 95,263 | +108 / +444 |

The census by source area and the phase that removes each is in [Phases](#phases).

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. No retained profile loads a NewGRF or runs a script, so the sprite-group evaluator's cost and #1160's ScriptList iteration cost are unmeasured ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139)). #503 deep checks remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`. Every Rust file has been finished since merge 179, so the tree's figure and the finished files' are one figure; merge 167's cells give "tree; in finished files". Root adds the next column at its stocktake ([selection](planning.md#selection)).

| Stream | Inventory | Merge 167 | Merge 179 | Merge 191 |
| --- | --- | ---: | ---: | ---: |
| #734 | Workset files with a finished pass | 295 of 409 | 413 of 413 | 421 of 421 |
| #734 | Workset lines in finished files | 252,532 | 287,350 | 292,006 |
| #734 | Lines left in unfinished workset files | 31,834 | 0 | 0 |
| #734 | Lines in unfinished Rust files no workset holds | 0 | 0 | 0 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 463; 301 | 321 | 302 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 662; 502 | 526 | 513 |
| #734 | Transparent wrapper types / named constants | 446 / 4,272; 221 / 2,413 | 459 / 3,855 | 460 / 3,859 |
| #734 | Literal sites standing for a named value | 0; 0 | 0 | 0 |
| #734 | #892's production assertion macro sites at run time (`debug_assert*!` / `assert*!` / `unreachable!`), with compile-time `assert!` beside them | 40 in 18 files (0 / 16 / 24); 36 in 16 (0 / 14 / 22). Compile-time 23; 23 | 36 in 16 files (0 / 14 / 22). Compile-time 23 | 1 in 1 file (0 / 1 / 0). Compile-time 23 |
| #735 | Functions over seven parameters | 45 (42, 3, 0); 41 in finished files (40, 1, 0) | 43 (42, 1, 0) | 42 (42, 0, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 28 / 4 | 28 / 4 | 27 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,601 / 4,738 | 14,604 / 4,738 | 14,606 / 4,733 |
| #738 | Rule corpus lines, without `docs/workflow-lessons/` | 4,409 | 4,409 | 4,409 |
| None | Ruff rows | 282 | 282 | 282 |

`python3 tools/code-standards-inventory.py --worksets` reads `docs/worksets.md`: 421 entries, all finished, none without a file and no Rust file outside them. What the analyzer still counts is what the sweeps read and kept with a record: the 42 long signatures are all exports, which [porting](porting.md#design-faults) allows as positional shims; the one run-time assertion site is the `const` block of `kdtree.rs` the tool miscounts (#1213); the missing comment lines and bare integers are mostly export parameters and ABI records. #734, #735, #892 and #500 close on these figures when closure's last PR merges.

Counting commands:

- **#734:** the lines left are the `wc -l` of every Rust file under `rust/openttd-kernels/src` that `migration/finished-files.txt` does not list, in a workset or not; `python3 tools/code-standards-inventory.py --worksets [--head REV]` gives both parts. Their fall per running hour gives the stream's remainder. Run `python3 tools/code-standards-inventory.py [--head REV]` for the tree and with the finished paths for that subset; its `Assertion macros` line gives #892's sites, run-time and compile-time apart.
- **#735:** use the tracked long-signature inventory counter, `migration/clippy-debt.json` (`too_many_arguments` keys) and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy and Ruff rows:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `python3 tools/orphan-exports.py --report-uncalled`, `wc -l` of the three baseline files, and the debt files (keys are `sites` entries, diagnostics the sum of their list lengths). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|workflow-lessons/)') | wc -l`. `docs/workflow-lessons/` holds a report and guide for other repositories, no rule of this fork.

### Speed

The stocktake's profile of merge 191 (`037ce3e1d2`, `20261211T042205Z-298547`) is the latest: seven scenarios equal to the original, retained in locked `.local/worktrees/root-profile-merge191`. No speed pass ran with it: no projection is near its band and the host was not quiet (four implementers). The quiet pass at merge 179 stands (`.local/speed-pass/20261210-merge179-764d26e`, 206 observations), and its anchors are the ones the projections use since #1195 merged.

| Scenario | Original Ir | Candidate Ir (merge 191) | Change since merge 179 | Candidate / original | Projected wall ratio (merge 191) | Record (mean of the passes at merges 75 and 179) | Band starts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,265,591,419 | 2,740,867,445 | −0.25% | 1.2098 | 1.1576x | 1.1650x | 1.235x |
| Opus | 21,773,203,531 | 25,566,889,501 | −0.19% | 1.1742 | 1.2277x | 1.2727x | 1.52x |
| Grok | 20,969,141,816 | 24,523,729,097 | −0.17% | 1.1695 | 1.2532x | 1.2944x | 1.52x |
| P1996 | 3,607,882,766 | 4,367,508,365 | +0.02% | 1.2105 | 1.2862x | 1.3025x | 1.52x |
| P2000 | 6,061,039,175 | 7,178,002,520 | −0.08% | 1.1843 | 1.3255x | 1.3634x | 1.52x |
| P2016 | 11,333,340,069 | 13,307,507,368 | −0.20% | 1.1742 | 1.3006x | 1.3221x | 1.52x |
| Drawing (diagnostic) | 2,149,003,756 | 2,153,657,511 | −0.02% | 1.0022 | 1.0091x | | |

No scenario is in its band. A projection is the anchor pass's wall ratio raised by twice any rise in instructions since the anchor ([speed](speed.md#instruction-projections)); only P1996 is above its anchor count, by 0.02%.

The interval went up and came back. F6a (#1191) raised generation by 0.82%, Grok by 0.95% and P2016 by 0.58% against its base; F6b (#1198) returned part, and the repair #1196 (#1207) took 387.0M instructions off Grok, 141.7M off P2016 and 12.6M off generation against its own base, more than its test asked (180M, 43M and 7.5M). The sweeps each moved P2016 by a few tenths of a percent either way, attributed in their PR bodies to bodies the compiler inlined differently; `can_enter_new_tile` rose 45.2M on Grok in a body no PR edited ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275)). The first site PRs of private wrapper fields lowered counts (S3a: −0.91% on generation, −0.48% on P2016, after this profile).

**The original's count is cached by the measurement's identity** (`tools/simulation/instructions.py`), and one outlier stood for 24 merges: the count of P2016 used at merges 131 to 155 (11,235,059,297) was 0.875% low. It was replaced only when `unattended-upgrade` installed a new libc6 on 2026-12-10 and changed the identity ([trace on #275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7598209852)). #1213 makes the cache keep two measurements. A system library upgrade also trips the anchors' identity guard, and unattended upgrades run daily: a quiet pass of about eight minutes re-anchors, when the host is quiet before a session's first dispatch or while the slots wait. The one measured noise figure for a play save is the 0.031% of a repeated candidate count ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)): what is open on screen follows wall-clock time, and C++ redraw marking moves with it.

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

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The batch of merges 180 to 191 was #1183, merged as #1197 (merge 182), and the batch of merges 192 to 203 was #1213, merged as #1215 (merge 197). The next batch (merge 203+, merging before phase 3's first port) opens with **#1221** at the top: whole-crate code-standards residue gate retiring `migration/finished-files.txt`, plus `port-metrics.py` candidate embedded C++ accounting (`COMMAND_SOURCE`) and `.rs`/oracle split; beside root's stocktake-203 notes (`test_budget_ends_the_call_through_the_real_nesting` load flake and continuation build-input hashing). New inventory visibility is not C++ deletion.
2. **The shared-service family:** shared services, accessors and string IDs that several files need. Merged: news and script events (#982), windows and sound (#1001), errors (#1005), console and chat (#1008), the string IDs (#995, #1006, #1033), the framerate service (#1020), `BaseStation::xy` (#1028) and `Vehicle::Tick`'s dispatch (#1011). Left: the shared crate (#998, with strgen's port in phase 4). Root opens a new member only with the counts [selection](planning.md#selection) asks for. Until a member merges, a pass keeps the carriers it would replace and names the work order ([design faults](porting.md#design-faults)).
3. **#734/#735 file passes.** One PR per workset in the #734 manifest finishes the files its work order names, with their test modules, applying the [code standards](porting.md#code-standards) to every line. Sizing, splits and single-file passes follow [sizing](planning.md#sizing); proof follows [cleanup proof](porting.md#cleanup-proof). Each pass reports its files' residue from `tools/code-standards-inventory.py`.

   Done at merge 179: every workset's files are finished. Two parts of #1175 followed, which finished no file and edited finished ones: **F6a** (#1191, merge 180), which moved 127 calls of ten shared map slots onto the Rust accessors and deleted the slots, and **F6b** (#1198, merge 183), which removed the callback backend through which fixtures fed tile types with no map. F6a raised the instruction counts where its plan expected a fall; F6b returned part and **#1196** (#1207, merge 189) the rest and more ([speed](#speed)).

   A single-file pass goes ahead of its workset's pass where that pass waits on another chain and the file does not ([sizing](planning.md#sizing)). #734 reports progress in lines finished as well as files.
4. **#736 test evidence.** No transfer remains. The aircraft range probe stays native under #656: #950 projected 10 to 13 changed lines for each net C++ line, above every delivered transfer, and the user approved closing it ([reason](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6860491029)). The classification table in #736's body names each remaining file's owner or boundary, as of 2026-11-14; that closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)).

   What stays native: `tools/migration/aircraft-range.cpp` with `finite_range_probe` (#656 retires it), the Catch2 files that delete whole (#931 closed, since its recipes outweighed the C++ it deleted), `src/tests/train.cpp` (its PBS and reservation cases retire with #725, its speed case with #656), and the ScriptList sections of `tools/migration/script-list-comparison.cpp`, which retire with that file when the script API reader takes the `ScriptList` adapter classes. The console fixtures and Catch2 files that reach live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers. The 33 files and 3,909 lines of retained boundary evidence leave with their boundaries.
5. **#734 closure** (#1190). Its [plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190) holds the list of every residue record on #734 with its disposition, and each part's plan and [root's rulings](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7591027507) are comments on it. In this order:
   1. **The sweep parts. Merged**: S3 (#1204, merge 184), S1 (#1203, 185), S4 (#1205, 186), S2 (#1202, 187) and their remainder S5 (#1208, 190). They took the residue rows, the raw adapters and aliases no file needs, #892's assertion sites, the `unwrap` and `expect` sites compared with the original, #735's long signatures and the three NewGRF division paths of #1040, which now stop with the original's own trap. What each kept is a row on #734 with its owner.
   2. **Private wrapper fields (M4), seven PRs.** A (#1206, merge 188) gave each of 446 wrappers its accessor and constructor and counted the sites with every field private: 9,312 against the plan's 9,250. The five site PRs convert them by file ownership, each reading a raw read against the original and writing the typed operation where the original is typed: S2b (#1210, merge 191), S3a (#1211, 192), S1 (#1209, 193), S3b (#1212, 194) and **S2a, open**. **Z** then makes every field private in one commit, deletes the raw constant copies with no user left (32 stood after S1) and A's anchor constants, and its reviewer checks the 26 writes through a field A's count lists: a write converted to a write to the accessor's temporary compiles and stores nothing. S3a found five by search and S3b one from 28 failed scenarios.
   3. **S6, the site PRs' residue**, beside Z: slot calls in finished files whose callee has a Rust port, found by the site PRs' porting reviews and recorded on #734 ([S2b's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7608925289)). Root writes its work order from those records when S2a has merged.
   4. **The assertion form (M1, #997)**, alone: one PR of 5,500 to 6,000 changed lines that reports the Rust site's own text and location, with `NOT_REACHED` ([plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7599918660), [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7600295961)). **M1b** follows it: the eager assertion sites whose predicate does work the original does not do in a build without assertions become lazy, from M1's list.
   5. **The two renames**, each one mechanical PR with nothing else open: **M3**, the single-definition constants to the original's spelling (1,213 references in 156 files by a script, after a read of 192 owner sites; [plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7599970077), [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7600240948)), and **M2**, `Cost`'s methods and the member names the sweeps' PR bodies list, planned when Z has merged.

   The three YAPF search-loop copies are #971's and stay; the map slots kept for the tunnel fixture and the link-graph worker are #565's. #734, #735, #892, #997 and #500 close on the inventory's figures when closure is done. Closure makes no census of arithmetic sites.
6. **#893 cleanup-exit evidence**, after closure and before the first phase-3 reader dispatch: run the coverage measurement, seeded-fault pilot and all-member deep check. Pause implementers for the two host measurements. Read the report and handle findings under [deep checks](deep-checks.md#policy) before dispatch. Phase-3 planning follows its normal trigger and does not wait for these results.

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
| [F2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601670337), remaining feature definitions | 700 to 1,200 | 425 to 830 | **First wave**: no feature waits on a phase-2 record. Four PRs after #1192's second and third; the top 185 lines only after #498 |
| [S3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601623941), afterload and legacy conversion | 1,700 to 2,450 | 3,300 to 3,700 | **Split.** 101 of its statements touch one pool, so each pool port takes its own conversions with its chunks (vehicle 739 lines, town and industry 536, company 383, station 272, engine 141, order 97, small pools 90), and a statement that touches several goes with the last of them. The part that touches no pool is a **first-wave owner**: the 39 map-only conversions (635 lines), the old-savegame reader (243) and the old map fixes (192). `AfterLoadGame`'s own sequence moves last |

The no-pool script bodies the counts found (A2's date, settings, base, industry-type and airport-spec bodies, 25 to 45 lines; A3's cargo and order-rule bodies, about 93) are under [sizing](planning.md#sizing)'s floor alone and ride #1200's PR or the first-wave part of A5. Root opens the issues of F2, of afterload's no-pool part, and of A5's first-wave part (text encoding, button/news/viewport, and the service-backed goal/story/league/sign wrappers; 225 to 345 net lines), and a planner plans each, when the first wave is dispatched. Phase 3 exits when the first wave has merged and each owner that waits on a pool is named in that pool's record.

Then storage, each pool with its save/load chunks and its afterload conversions, redone from current base with each closed draft's branch as reference (the branches are kept on origin, and each PR records its head and state): #656/#598/#599 vehicle (#714), #634 station/road-stop/cargo (#700), #638/#498 small pools (#723), #635 town/industry/subsidy (#704), #637/#497 remaining engine pools, #717 attachment, #725 YAPF with #971's shared search loop ([moved out of cleanup](https://github.com/fetch-laboratories/openttd-rust/issues/971#issuecomment-6860497422)), #906 orders, #907 companies and groups, then the map (#565's remainder). #716 tracks the all-pools closure. Each pool brief follows the [reader and pool placement](design/reader-pool-placement.md) design. Each pool's brief also names the script API bodies and the kept bindings on #734 that wait for it.

## Trackers and exclusions

- #156 (coverage gaps, whose lists are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043), #275 (speed), #724 and #710 (host) stay open trackers. #710 holds [steering 39's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7158594687), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7187324041) and [steering 41's host measurements](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7213331947) (0 lost wakes and 0 approval prompts in merges 115 to 120).
- #1058 owns `CargoSpec::array`, its defaults and its publication in phase 2, queued with the smaller records of #638 and #498; workset 04's growth record for the `CargoSpec` member slots names it.
- #500 closes with #734's closure. #168 and #199 are closed: #565, #717 and #734 own what remained.
- #693: #1015's work traced the `network-protocol-loopback` stalls to a thread race in the original's `TCPConnecter`, which can stay in `Resolving` for ever when its resolver finishes first (#1016, a `deferred-improvement`: neither build changes). The harness bounds its waits and retries a session once on that signature while the candidate's copy of the file is identical to the pinned original's, counting each retry in the run's report; stocktakes read the rate there. The `content-protocol` evidence misses stay open on #693: that scenario runs without network debug output, so its logs cannot show the race. The allowance ends when #730 ports the connecter.
- #503's coverage continuation runs last.
- #1067 tracks the [fathom](skills/fathom/SKILL.md) cases, one checklist line for each, costliest first. Open: **#1170** (preflight at a quarter of slot time; fix #1171 merged) and **#1168** (an idle slot on an unregistered job; fix #1169 merged), both waiting on their numbers, and **#1134** (the macOS catch-up), sent back. Steering reads each landed fix's number and closes its case or sends it back.
- #939 lists rules that a script, hook or lint could hold instead of a doc. A candidate joins a [tools batch](planning.md#selection) when its rule was broken in the window just ended, with the count; [steering 42's counts](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7578930510) for merges 121 to 164 are the latest.
- #1077 (the C++ free functions that no code calls): its baseline is empty since #1084 deleted the last ten rows. It stays open for [one function the gate passed](https://github.com/fetch-laboratories/openttd-rust/issues/1077#issuecomment-7187265117).
- #940 holds the docs cleanup's follow-ups. Root's rulings are recorded there: a worktree is protected only by its whole folder name, and a deep run ends with its session. Its small fixes ride a tools batch where they share its files.
- #860 lists the development-process changes the user approved: the merge queue ([ADR 0019](adr/0019-merge-queue.md)), the per-merge builds ([ADR 0018](adr/0018-builds-before-every-merge.md)), CI scenario comparison ([ADR 0020](adr/0020-scenario-comparisons-on-ci.md)), direct reviewer and implementer messages, and the wind-down-only checkpoint ([ADR 0026](adr/0026-roadmap-commit-timing.md)).
- #896 (paid CI minutes): #1094 and #1095 merged the changes the user approved on 2026-11-26, and `CI_QUEUE_SAVES_CACHES` is `true`; [root's reading of merges 115 to 119](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7207548059) and [steering 41's Blacksmith spend measurement](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7213331262) (`$1.460` → `$0.707` per merge, merge 120 cache hit verified) confirm the reduction. The simulation shards are on Blacksmith; which jobs run on paid runners is the user's decision ([ADR 0009](adr/0009-paid-runner-assignment.md)).

Excluded, with issue placement read by steering 42 at merge 164 (`71 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`). Their return conditions, near-full reproduction and the fork's publication of release source packages, are not met; steering 42 checked the conditions against the project, not by reading each issue:
- #12, #26, #41, #67, #71 and #83 are behavior improvements deferred until near-full reproduction under #513's original-default setting policy. #513 needs implementation when the first such improvement is accepted.
- #650 (offline vendoring of crates.io dependencies) is a `deferred-improvement`, reconsidered after near-full reproduction or when the fork publishes release source packages.

## Latest steering actions

Steering 42 is the latest, at merge 164 (`e9f655ffc9`). It reviewed merges 121 to 164 and root's sessions of 2026-12-08 and 2026-12-09/10, with audits of slot time, every review report and fathom number, line-by-line fidelity of #1167 and #1160, and the files outside worksets; they are in `.local/steering-42/audits/`, and its findings are in the message of the steering 42 commit on `rust-migration`. Steering 41's actions were all applied: #1102 enqueued first, #1060 part 3 and #1101 part 1 dispatched, its tools items merged in #1110, #1064 part 4b ahead of #1062's parts. Its cases are judged below.

- **Cases** (#1067). Root puts neither open case in a tools batch and makes no rule for it.
  - **Closed on their numbers:** #1073 (0 ordinary findings from records reviews in 10 passes; FIX@S3 2.2% against 2.6%), #1090 (5 scoped reviews after the re-check in its 10-pass window, at the line; 0 asks for `unsafe` on an original precondition), #1072 (0 freeze-step failures in 20 PRs), #1104 (0 probe-compile failures in 20 PRs), #1103 (80 s median Rust-check failure against 120 s) and #1138 (0 `ar` exit 9 in 420 logs).
  - **Sent back:** #1134. Two cadences after #1135 stayed unbuilt through a catch-up tick, from the one-job-per-call rerun #1165 fixed; its window restarts at #1165.
  - **Opened and started, fathom agents on `claude-opus-5-5` high** ([ADR 0053](adr/0053-a-fathom-takes-no-slot.md)): **#1168**, #1166's implementer ended its turn on a build it had not registered, the host stopped the build, and the slot sat idle 235 minutes until the user asked; root's missed-resume check ran at none of its 14 independent wakes (fix in #1169). **#1170**, preflight is back at 26.2% of slot time (25.2% under two implementers; 17.4% at steering 41), with 34 of 45 failed runs on gates #1103's early stop does not reach, while 6 of 10 failed `native` runs failed checks preflight did not select.
- **A file pass finishes its test modules.** [Sizing](planning.md#sizing) and [integration](root-workflow.md#integration) now say so: the plan's Done names each test module and the pass lists each. Passes left 3 of the 15 test modules they created off the finished list because their plans named only the parent file; no rule exempted them.
- **Record wording can be corrected after acceptance.** An acceptance matches every field but the wording fields ([cleanup records](rust-migration.md#cleanup-records)), so a record a review finds wrongly worded is corrected, not left. #1167 left two, and #1099 one, believing a correction voids the acceptance.
- **Recorded elsewhere:** the fidelity audits found no reachable divergence in #1167 or #1160 and 0.63 and 0.00 minor departures per 1,000 changed lines (steering 41: 0.23 and 0.29); their residue, the sprite-group table bound five times, the resolver methods eight objects repeat, `industry_map.rs` and the test modules that miss the standards are on [#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7578697918). #1160's unmeasured ScriptList iteration cost is on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139). Rule counts for the merge-167 tools batch are on [#939](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7578930510): `Found-by: review` missing on 30 commits of 13 PRs, 3 passes not recounted after a fix on the measured path, 1 conflicted base update unreviewed, `impl`-wide `unsafe_code` allows (3) and service tables in `_ffi.h` headers (3).

For root, on resume, beside navigation's first actions in [Phases](#phases):
1. Read #1168 and #1170 before the first dispatch, and follow any rule their fathoms land.
2. At the next refill, give each test module of a finished file the pass its parent's standards ask for, `train/tests.rs` and `fleet/transactions/tests.rs` first.
3. A behaviour difference that a re-check reports goes to root before its fix ([review](workflow.md#review)). #1160 rewrote its value index as a 265-line tree after its re-check without telling root, and no reviewer read it; steering 42 verified it.

Provisional, for steering 43 to judge:
- **#1168, #1170 and #1134** on their numbers once their fixes land; #1134 over the next 10 cadences after #1165, with the scheduled catch-up runs that fired.
- **Fidelity of the NewGRF passes.** #1167's 0.63 minor departures per 1,000 lines is the highest measured; read the next NewGRF pass (#1064 part 6 or 7) line by line if it merges before steering 43.
- **Post-recheck rewrites taken to root.** Count fixing commits after a re-check that change a body's operations, and how many reached root first.
- **Reviews of a conflicted base update** stay: 13 occurred after review in merges 121 to 164, 12 were reviewed and 2 raised findings.
- **Ports.** No phase-3 port has been made under these rules; compare the first three of phase 3 line by line with the original ([steer](skills/steer/SKILL.md)).
- **The implementer limit** follows the user's usage ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)); no review returns it on grounds of pace.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it; closure's parts are comments on #1190. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit, which the user lifts for a session by their usage. The open PRs come first, then the chain in the [work order](#cleanup-work-order)'s order. Residue that passes left in files they did not finish is on #734, one comment for each pass.

At merge 194 (`f37cb939d7`) what is left of the cleanup is one chain, so slots wait where the next part waits on the one before.

In flight:

- **M4's site PR S2a** (worksets 01 and 02), the last of the five.

Waiting, in this order:

1. **#1213**, the tools batch of merges 192 to 203: being planned; dispatched when its plan is ruled and merged before closure's last PR, since #893's deep run needs its first item.
2. **Z** (private fields in one commit) and beside it **S6** (the site PRs' residue), when S2a has merged.
3. **M1** (the assertion form, #997), alone; then **M1b**.
4. **M3**, then **M2**, each alone.
5. **#893**, the cleanup-exit evidence, at the merge of #1190's last PR: coverage and the deep run start together, and implementers pause for them as the user decided in #893's body.

Planned for phase 3, dispatched after #893's report ([After cleanup](#after-cleanup)): the first PR of each of **#1192**, **#730**, **#573** and **#1194**, then **#1199**'s evidence PR, **#1200**, **#1201** and **#668** as their predecessors merge. Their plans cite bodies by file and function and are read again at the base they start from: M4, M1 and the two renames rewrite about 30,000 lines of Rust first.

Root plans the next entry when a dispatch leaves the queue without a planned one ([team](team.md#ready-queue-and-pipelining)).

#998 is the work order for one host-buildable crate below `openttd-kernels`, which removes the copies of three kernels ports that `openttd-strgen` keeps under [root's ruling](https://github.com/fetch-laboratories/openttd-rust/pull/995#issuecomment-6975789181); no second build-time consumer has appeared and it removes no fork C++, so it is selected no later than strgen's port in phase 4. Two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

## Resume checkpoint

Paused at the user's request.

The tip is merge 200 (`2dfa4685f9`), merged at 11:03Z on 2026-12-11. No PR is open, no agent is running and the merge queue is empty. Root's session ran from 08:53Z on 2026-12-10 at merge 167; the user asked at 08:14Z on 2026-12-11 that no new implementer start, and at 10:19Z for the wind-down once the last one, M1, had finished. Nothing below is started.

| Item | Head | Next action | Running jobs or CI |
| --- | --- | --- | --- |
| Quiet speed pass | none | First, while the host is quiet before any dispatch: `simulate --instructions` at the tip, then `speed prepare` and `speed collect` ([speed](speed.md#speed-passes)), and a PR with the printed anchors as #1195 did. The four Padhattan scenarios' input changed with #1219 and their anchors are stale. The profile also says whether the rise under [speed](#where-the-fork-stands) needs a repair before M1b. | None |
| M1b (#1190) | none | Root writes its work order from the 157 eager sites listed in #1220's body: a site whose predicate reads through a pointer, indexes, calls a function or can itself stop becomes `native_assert!` where the original's predicate is inside its assertion. With it, the four duplicate readers of [M2's ruling 2](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7613101463). One PR, alone, with the six scenarios counted. | None |
| M3 (#1190) | none | Planned and ruled ([plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7599970077), [ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7600240948)). After M1b, alone; its script is rerun at its base, where M1's macros are now among the text macros it lists. | None |
| M2 (#1190) | none | Planned and ruled ([plan](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7612884577), [rulings](https://github.com/fetch-laboratories/openttd-rust/issues/1190#issuecomment-7613101463)). After M3, alone. Its merge is #1190's last and closes #734, #735, #892 and #500 on the inventory's figures. | None |
| #893, exit evidence | none | At M2's merge. Before the deep run: a scoped behaviour review of `2b78a597a3..5f274f2a48` (the tools batch's fixes after its re-check, in the continuation code) and a small-member `deep` with one `deep --continue`. Then coverage and the all-member run together, `deep --continue` while it exits 3, with implementers stopped for them as the issue says. | None |
| Phase 3, first wave | none | After #893's report ([After cleanup](#after-cleanup)). Root opens the issues of F2, of afterload's no-pool part, and of A5's first-wave part then. Merge #1221 (the merge-203+ tools batch) before the first port merges. | None |
| Stocktake | none | After merge 203; root's notes toward it are in `.local/stocktake-203/notes.md`. The next tools batch opens with **#1221** at the top (whole-crate code-standards gate and `port-metrics.py` embedded C++ / `.rs`-oracle split), plus a test of `deep`'s budget that failed twice under load (`test_budget_ends_the_call_through_the_real_nesting`) and hashing object files in the continuation check. | None |
| Platform cadence after merge 199 | `e0ec7f3763` | Run 48751274569 passed on attempt 2 via the 11:35Z catch-up run. Next cadence after merge 204. | None |
| Push validation of merge 200 | `2dfa4685f9` | `Quick validation` was in progress at 11:19Z; read it at resume with `python3 tools/ci.py cadence`, whose last line names a failed one. | On GitHub |

The merge-191 stocktake's counts are in `.local/stocktake-191/` and its profile in `.local/worktrees/root-profile-merge191`; this wind-down's counts are in `.local/winddown-200/`.

Root's rulings of this session are on their issues: #1172, #1152, #1173, #1174, #1177 and #1178; #1175, four of them; #1190, on the whole and on each part's plan and questions (S1 to S6, M1 to M4, Z); #1196; #1213; #1216; #893 (the exit plan and `deep --continue`); and for phase 3 #669, #1192, #730, #1194, #573, #668, #1199, #1200 and #1201. Plan review is capped at two rounds ([planner brief](planner-brief.md), the user's instruction).

The implementer limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)); the user lifted it to five for the session of 2026-12-10, with four preferred, and root ran four. The [role table](team.md#roles-and-models) gives each role's model and effort.

`CI_MACOS_HEAVY` is unset, `CI_ON_DEMAND` is `true` and `CI_QUEUE_SAVES_CACHES` is `true`. The hooks of #927 are installed in the shared clone (`python3 tools/git_hooks.py install`).

Flakes and limits carried forward:

- #693: the `network-protocol-loopback` stalls are the original's `TCPConnecter` race (#1016); the harness retries a session once on that signature and counts the retry in the run's report. The `content-protocol` evidence misses are still unexplained. Keep `.local/retained-network-693` and the linked artifacts.
- The profile driver deletes `candidate-runtime/` after every run. A system library upgrade trips the anchors' identity guard, and unattended upgrades run daily; a quiet pass ends it ([speed](#speed)).
- `content-protocol` failed once on the reference side in #1198's merge-queue run and passed unchanged on the next run: #693's evidence miss, still unexplained.
- `tools/test-deep.py`'s `test_budget_ends_the_call_through_the_real_nesting` has failed twice in a full preflight while an instruction count ran beside it, and passes alone.
- A branch that forked before merge 83 runs the old apt action in a requested run and can still lose a job to GitHub's stalling mirror: rerun it.
- A child's last report can fail to reach root (#710): the last of the session of 2026-11-24 did. A `gpt-6.2-sol` reviewer can stop on a host approval prompt that only the user can answer, under a full-access runtime; its parent sees only silence (#710).
- An implementer started at medium effort signs `Reasoning effort: high`: the host does not report the effort to a child, so root's spawn message names the model and effort to sign.
- A GitHub API error in one annotation check fails the three checks after it and the queue run with them (#1100); until that batch merges, queue such a removal again once with `enqueue --retry`.
- P2000 Callgrind counts carry bimodal `±0.45%` wall-clock load noise (`VideoDriver_Null::MainLoop` → `UpdateWindows()` reading `steady_clock`, [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372)); compare a pass's base and head counts taken under similar load on one day.
- The push hook refuses a push to `rust-migration` while the merge queue holds an entry (#1088).
- Metric scope completeness stays with #736's end-state inventory. No later phase is selected.

Retained state for housekeeping:

- `python3 tools/housekeeping.py --apply` ran at this session's start and with the cadences after merges 169, 174, 179, 184, 189 and 194 and after this checkpoint's commit; `/` has 3.2T free.
- Each open PR's checkout stays while its PR is open. The merged PRs' checkouts and the pushed review and plan checkouts go with housekeeping.
- A name below protects a worktree only when it is the whole folder name ([housekeeping](root-workflow.md#housekeeping)). The `t3-` names of eight hex digits in this list are whole folder names from an earlier host version.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge191` (the profile the [speed](#speed) table reads) and `.local/worktrees/root-profile-merge179` (the build the anchors come from, and the previous tip for attribution) until the next profile is recorded; `.local/worktrees/root-profile-merge167` is free to go. `.local/worktrees/root-profile-merge145` holds the two P2016 counts of one binary on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256); keep it while #275's clock question is open. `.local/worktrees/root-profile-merge155`, `.local/worktrees/root-profile-merge131` and `.local/worktrees/root-profile-merge119` are free to go. Preserve all current speed, deep and evidence anchors; the speed anchors live in the main checkout's `.local/speed-pass`: `20261210-merge179-764d26e` is the pass the new anchors come from, and `20261123-hardware-f80cbaf` the pass before it, kept as the first of the three-pass record. `.local/worktrees/root-speed-anchors-179` was #1195's checkout and is free to go. `.local/stocktake-191/` holds the last stocktake's counts, the scripts that took them and root's notes until the merge-203 stocktake, and `.local/stocktake-203/notes.md` root's notes toward that one; `.local/winddown-200/` holds this checkpoint's counts; `.local/stocktake-179/` is free to go; `.local/phase3-plan/` holds the census the phase-3 plan was made from, until phase 3's first wave is dispatched; `.local/stocktake-167/`, `.local/stocktake-155/` and `.local/winddown-166/` are free to go. Keep `.local/steering-42/` (steering 42's audits and transcript digest, cited by #1168, #1170 and #1134) until those cases close, and with it `.local/steering-41/audits/` and `.local/steering-40/work/` (the findings definitions and slot-time labeller steering 42 reused). `.local/steering-39/` and `.local/steering-38/` are free to go: the cases that cited them are closed.
- Keep `t3-f6bd08df`: three unpushed docs commits from 2026-11-10. Keep `t3-f4cf7a0b` (one unique unpushed commit, `125ea2440a`).
- The rest is carried forward as preservation guidance from earlier checkpoints; steering 38 found each dirty tree it names still dirty and did not check the others.
  - Keep the planning checkout `t3-20fec9ce` with its private plan, and origin `preserve/housekeeping-foundation-6ab9c20e5d`. Preserve every checkout with uncommitted or unpushed work.
  - Keep `.local/worktrees/root-profile-125`, `.local/worktrees/root-profile-119` and `.local/worktrees/root-profile-113` with accepted reports, raw Callgrind and frozen runtimes. Keep `t3-a490295e` (profile 131, clean `305ac20c28`) with its HDD `.local` outputs. Profile 119 measures clean `4d3a1d1d41`, not integration 120.
  - Keep main `.local/integration-records/`, `.local/speed-pass/` anchors, frozen runtimes and the retained simulation evidence.
  - Leave dirty or staged trees untouched: `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc` and `t3-e130d5a3`.
  - Keep protected `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Do not push stale root-docs guidance over current main. Keep the pinned original unchanged.
