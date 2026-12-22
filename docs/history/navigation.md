# Navigation log

Archive of macro navigation audits, historical rate tables and phase-planning records moved out of [docs/roadmap.md](../roadmap.md). Add new navigation entries at the top; keep `docs/roadmap.md` forward-looking.

---

## Navigation at merge 277 (`860be5a5cd`, 2026-12-22)

Agent: /root/navigation | Model: claude-opus-5-6 | Reasoning effort: not-reported-by-host

Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 5, scope as in the entry below). Changes compare merge 237 (`613e35c5f6`), recounted today with the same tool: its figures are unchanged, so no line of the change is an inventory correction.

### Position

| Area | Original | Retired (change) | Remaining | Fork glue (change) | Compiled C++ (change) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Simulation logic | 47,424 | 38,860 (+393) | 8,564 | 3,273 (−142) | 11,837 (−535) |
| Simulation storage | 13,724 | 5,068 (+443) | 8,656 | 1,370 (+13) | 10,026 (−430) |
| Save/load | 13,388 | 5,872 (+2,022) | 7,516 | 1,266 (−18) | 8,782 (−2,040) |
| Script API | 14,908 | 4,463 (+743) | 10,445 | 1,339 (+230) | 11,784 (−513) |
| Network | 12,713 | 3,297 (+7) | 9,416 | 1,015 (+7) | 10,431 (0) |
| NewGRF | 10,785 | 9,094 (+230) | 1,691 | 350 (−78) | 2,041 (−308) |
| Support | 21,617 | 1,842 (+56) | 19,775 | 619 (+44) | 20,394 (−12) |
| Graphics and viewport | 10,985 | 45 (+6) | 10,940 | 31 (+6) | 10,971 (0) |
| Data tables | 17,295 | 5,032 (+559) | 12,263 | 56 (+38) | 12,319 (−521) |
| GUI | 52,179 | 763 (+218) | 51,416 | 816 (+218) | 52,232 (0) |
| Platform | 11,941 | 8 (0) | 11,933 | 2 (0) | 11,935 (0) |
| Vendored | 55,148 | 2,317 (0) | 52,831 | 0 (0) | 52,831 (0) |
| Upstream tests and fork test glue | 2,248 | 109 (0) | 2,139 | 3,540 (−973) | 5,679 (−973) |
| Boundary layer | 0 | 0 | 0 | 11,765 (−576) | 11,765 (−576) |
| **Source total** | **284,355** | **76,770 (27.00%, +4,677)** | **207,585** | **25,442 (−1,231)** | **233,027 (−5,908)** |
| Tracked `tools/` C++ / ABI non-record C++ | | | | | 15,778 (+346) / 2,928 (−523) |
| **Fork C++ census** | | | | | **251,733 (−6,085)** |
| Embedded candidate C++ (`COMMAND_SOURCE`) | | | | | 859 (+2) |
| **Candidate C++ upper bound** | | | | | **252,592 (−6,083)** |

Outside the census: reference-only oracle recipes 610 (+78). Exports 1,747 (+24), callback slots 1,425 (−422). Rust `.rs` 262,891 (+19,348), oracle text 26,052 (+727), tooling 110,717 (+4,831). Simulation retired 43,928 of 61,148 (71.84%).

### Rate per running hour

Method as below: clock hours with a commit on any ref, boundary hours counted in both periods. All periods are on the hardware of 2026-11-23.

| Period | Running hours | Original retired (per h) | Fork C++ change (per h) | Merges |
| --- | ---: | ---: | ---: | ---: |
| Merges 238–255: tools, CI and cleanup, no port | 28 | +9 (0) | +241 (+9) | 18 |
| Merges 256–265: four implementers | 13 | +2,117 (+163) | −2,992 (−230) | 10 (10 ports) |
| Merges 266–277: four implementers, Opus 5.6 from merge 267 | 15 | +2,551 (+170) | −3,334 (−222) | 12 (10 ports) |
| **Both port sessions** | **27** | **+4,668 (+173)** | **−6,326 (−234)** | **22 (0.81 per h)** |
| **Since last navigation** | **54** | **+4,677 (+87)** | **−6,085 (−113)** | **40** |
| Earlier sustained slice, merges 222–233 | 18 | +4,601 (+256) | −4,095 (−228) | 12 |
| Whole history | about 752 | +76,770 (+102) | −32,622 (−43) | |

- **Half the hours carried no port.** The 28 hours of merges 238 to 255 added 3,289 tooling lines. Porting afterwards ran at −234 an hour against −228 before, so that stretch bought no net pace. At −234 an hour it cost about 6,500 lines of removal. [Selection](../planning.md#selection) has since held tools to one batch an interval: two of the 22 merges after 255.
- **Pool ports remove as much net C++ as reader ports did, but fewer original lines** (173 against 256 an hour), because a pool frees glue and slots while its headers stay for the C++ that reads them.
- **Review got cheaper.** Over the 20 ports of merges 256 to 277: 4.3 reports a port (5.47 before), 9 first re-checks with findings (16 of 17 before), 2 of 9 closure checks with findings (10 of 16), and a median 2.6 hours from draft to merge.
- **Preflight got dearer.** 136 full runs took 18.9 active hours and 1.7 waiting in those 27 hours (`#1170` below).

### What phase 2 will and will not retire

`port-metrics.py --functions` at `f5c9288dd6` (merge 222, the phase-2 plan's base) and today, over the files [the plan](https://github.com/fetch-laboratories/openttd-rust/issues/716#issuecomment-7831767431) gives each owner:

| Owner | Merge 222 | Merge 277 | State |
| --- | ---: | ---: | --- |
| #725 YAPF templates | 694 | 40 | closed |
| #717 link graphs | 319 | 77 | closed |
| #906 orders | 800 | 447 | closed |
| #637 engines | 941 | 720 | closed |
| #638 small pools | 1,509 | 813 | last PR open |
| #907 companies and groups | 1,454 | 1,203 | two of four PRs merged |
| #634 stations and cargo | 3,247 | 2,908 | first PR merged |
| #656 vehicles | 3,513 | 3,319 | first PR merged |
| #635 towns, industries, subsidies | 2,230 | 2,158 | first PR open |
| #565 map | 7,171 | 7,160 | not started |

- **Finished pools keep about half their lines.** In #638, #906, #717 and #637, without the rail and road type files, save/load fell from 1,071 to 49, `.cpp` bodies from 989 to 773 and headers from 1,257 to 987. The rest is type headers and command facades that GUI, drawing and network code still reads.
- **Phase 2 has about 8,000 to 10,000 original lines left to retire** (an estimate): the open pools' 2,701 save/load lines at 95%, the map chunks (297), headers at 21% and bodies at 22% of the open pools (about 1,500, more if #656 PR 5 and #634 PR 5 move their bodies), the map's bodies (about 300), about 2,000 of the 2,193 lines of `afterload.cpp` and `oldloader_sl.cpp`, and about 1,700 script API lines. At 173 an hour that is some 50 to 60 running hours with four implementers.
- **About 11,000 lines of these files pass to phase 5,** 3,276 of them drawing functions by name, and about 7,500 script lines to phase 6.
- **Vendored is not 52,831 lines of work.** Squirrel is 8,774. `nlohmann` (14,452), `fmt` (12,020), `catch2` (11,529), `opengl` (5,604) and three small ones are deleted with their last C++ user.

### Verdict (cited at `f5bdaa8d99`, before the edits)

1. **Goal: holds.** `AGENTS.md`, planning, ADR 0001 and `/start-development` agree with the destination.
2. **Plan: three gaps, corrected.**
   - The script APIs that waited on pools (1,000 to 1,430 net fork C++ lines) were named only in comments on #669 and #716. They had no issue, no pool issue's PR table took them, and the ready queue omitted them (`docs/roadmap.md:85-91`) though #637 and #906 are closed. They are now #1345.
   - #907 PR 3 was listed as waiting (`docs/roadmap.md:90`) after its last predecessor merged. It heads the ready list.
   - Sizes misled: `docs/roadmap.md:47` gave all of simulation storage to phase 2, `:57` read as 52,831 lines of vendored work, and `:67` left out what phase 2 hands to phase 5. The tables now say where lines retire.
3. **Rules: one held back ready work, corrected.** `docs/planning.md:8` and `docs/design/world-state.md:75` put the map after every pool. No state requires it, and none of 14 merged pool PRs touched a map file. #565's first PR is ready to plan. The phase-4 trigger (`docs/planning.md:14`) counted entries that still wait on drafts as ready; it now counts those waiting on no open PR, and phase exits place each later owner in its own issue.
4. **Metrics: hold.** Version 5 needs no correction. Watch: port sessions added 17,291 `.rs` lines for 4,668 original lines retired, 3.7 to one. Nothing says how much of that is boundary code that later retires.
5. **Rate: holds when porting.** The cost was the 28 hours without a port, which the tools-batch rule now bounds. Preflight is the largest measured drag.
6. **Autonomy: one wait removed, two remain with the user.** Preflight's probe compile was listed as waiting on the user (`docs/roadmap.md:137`) though root had ruled on it. The browser-build question that ADR 0044 requires before phase 4 is planned is open as #1344, so the answer can arrive before it is needed; without one, phase 4 is planned with that build kept. Root also asked the user whether housekeeping may delete, which `docs/root-workflow.md:54` already allows; the user's word settles it.
7. **Steering and fathoms: no steering since merge 237.** Two cases are open:

   | Case | Fails at | Since | Verdict |
   | --- | --- | --- | --- |
   | `#1170` preflight | Passing median `>= 380 s` over 30 runs; Rust-fail median `> 120 s`; `--keep-going` on 10% | Port sessions: **575.5 s** over 76 passing runs (553 s on 12-21, 727 s over 33 on 12-22). Rust-fail 77 s over 28. `--keep-going` 0 of 187 | **First line crossed;** the other two hold |
   | `#1277` records reviews | `> 5` in 10 ports, or `> 2` on one port | **7 in 20 ports** (3.5 in 10); **3 on #1328** | **Rate holds, maximum crossed once,** by bodies an automatic merge changed, which #1340 item 1 addresses |

**After the report,** the user answered both questions on 2026-12-22. The browser build is dropped for the rewrite (ADR 0044, #1346), and housekeeping removes what its tool lists without asking in every session. The user also asked why bundled libraries wait for the end. No record gives a reason except for Squirrel, and Monocypher was replaced by crates on 2026-11-02. [Planning](../planning.md#goal-and-phases) now frees each library with its last C++ user; `nlohmann`, the largest, is #1347 in phase 4.

### Handed to Steering 45

1. **Fidelity audit first.** No line-by-line audit has run since phase 2's first port and no all-member deep check since merge 210, and the next is at phase 2's exit. Twenty ports have merged since merge 237; Opus 5.6 wrote the last nine, four of them at low effort (#1327, #1328, #1329, #1331) and five at medium. That meets [steer](../skills/steer/SKILL.md)'s conditions (a) and (b). No divergence is known.
2. **#1170.** Send it back with the figures above. Settling test: #1340 item 2's two timed runs of the probe compile, on an empty cache and unchanged. If the second saves under 20%, the cause is elsewhere.
3. **#1277.** Close it if no port takes a third records review in the ten after #1340 merges.
4. **#736 slippage.** `tools/` C++ rose 346 lines while `src/tests` fell 973: pool ports add fixture headers and leave the consoles to each owner's last PR (#634 PR 5, #635 PR 4, #656 PR 5). Test: tracked `tools/` C++ is below 15,432 once those three merge.
5. **Rust growth.** Split what one pool port adds into records, exports, tests and moved bodies, and say what retires with the boundary.
6. **Roadmap "Latest steering actions"** still describes Steering 44.

---

## Navigation at merge 237 (`613e35c5f6`, 2026-12-19)

Agent: /root/navigation | Model: gemini-4-neon | Reasoning effort: xhigh

Position at merge 237 (`613e35c5f6`), measured on 2026-12-19. Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 5: comments, blanks and preprocessor lines excluded, minimal diff, `--no-renames` against the pin; scope is `src/` plus generated records for all platforms, not one executable, plus tracked C++ outside `src/` and generated non-record ABI checks as evidence, and candidate-compiled `*_SOURCE` Python strings in `candidate_cpp_upper_bound`). Parentheses compare the last navigation, `5abe5814c3` (merge 200, `2dfa4685f9`), recounted with metric version 5.

### Area census changes (merge 200 to merge 237)

| Area | Original | Retired (change) | Remaining (change) | Fork glue (change) | Compiled C++ (change) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Simulation logic | 47,424 | 38,467 (+94) | 8,957 (−94) | 3,415 (−85) | 12,372 (−179) |
| Simulation storage | 13,724 | 4,625 (+822) | 9,099 (−822) | 1,357 (+43) | 10,456 (−779) |
| Save/load | 13,388 | 3,850 (+2,408) | 9,538 (−2,408) | 1,284 (+213) | 10,822 (−2,195) |
| Script API | 14,908 | 3,720 (+1,324) | 11,188 (−1,324) | 1,109 (+406) | 12,297 (−918) |
| Network | 12,713 | 3,290 (+12) | 9,423 (−12) | 1,008 (+11) | 10,431 (−1) |
| NewGRF | 10,785 | 8,864 (+2,629) | 1,921 (−2,629) | 428 (+145) | 2,349 (−2,484) |
| Support | 21,617 | 1,786 (+618) | 19,831 (−618) | 575 (+33) | 20,406 (−585) |
| Graphics and viewport | 10,985 | 39 (+20) | 10,946 (−20) | 25 (+21) | 10,971 (+1) |
| Data tables | 17,295 | 4,473 (+82) | 12,822 (−82) | 18 (+4) | 12,840 (−78) |
| GUI | 52,179 | 545 (+123) | 51,634 (−123) | 598 (+127) | 52,232 (+4) |
| Platform | 11,941 | 8 (0) | 11,933 (0) | 2 (0) | 11,935 (0) |
| Vendored | 55,148 | 2,317 (0) | 52,831 (0) | 0 (0) | 52,831 (0) |
| Upstream tests and fork test glue | 2,248 | 109 (+52) | 2,139 (−52) | 4,513 (−218) | 6,652 (−270) |
| Boundary layer | 0 | 0 (0) | 0 (0) | 12,341 (−1) | 12,341 (−1) |
| **Source total** | **284,355** | **72,093 (25.35%, +8,184)** | **212,262 (−8,184)** | **26,673 (+699)** | **238,935 (−7,485)** |
| C++ under `tools/` | | | | 15,432 (+822) | 15,432 (+822) |
| ABI-generated non-record C++ | | | | 3,451 (−304) | 3,451 (−304) |
| **Fork C++ source census** | | | | | **257,818 (−6,967)** |
| Candidate-compiled embedded C++ (`COMMAND_SOURCE`) | | | | 857 (0) | 857 (0) |
| **Candidate C++ upper bound** | | | | | **258,675 (−6,967)** |

### Metric v4 to v5 correction and evidence breakdown

Inventory correction from metric version 4 to version 5 (`#1221`, merged in `#1229` at merge 203), apart from retirement: recounting merge 200 (`2dfa4685f9`), merge 164 (`e9f655ffc9`), merge 75 (`00494f6c23`) and the stop before cleanup (`e800717540`) on metric v5 changes **0 lines** of original retired, source glue or `fork_cpp`. Version 5 moves candidate-compiled `COMMAND_SOURCE` (`857` code lines at m164–m237; `836` at `e800717540` and m75) into `candidate_cpp_upper_bound`, splits `rust` into `.rs` and `.txt`, and drops `REFERENCE_ONLY_CPP` (deleted `tools/migration/crypto-vectors.cpp`, removed at `fbba823f7e` on 2026-11-08, is already counted in `e800717540`'s `fork_cpp`).

Evidence, omitted C++ and Rust totals: of the 18,883 counted evidence lines, 17,769 are candidate or shared (+712) and 1,114 are unresolved (−194, kept conservatively in `candidate_cpp_upper_bound`). Outside `port-metrics.py`'s `*_SOURCE` scan, an AST audit of `tools/` finds only ~6 code lines of candidate-shared inline C++ (`tools/simulation/multiplayer.py`, `fixture-revision.cpp` wrapper) and ~20 lines of `probe.body()` wrapper snippets (`admin-conversion-comparison.py`, `core-boundary-comparison.py`, `script-list-comparison.py`), beside 16 `probe.body(` extraction sites (unchanged) and **532 code lines of reference-only oracle recipes** (`tools/oracle-recipes/*.patch`, +188 from `yapf_base.patch`, compiled only against the pinned original). The boundary has 1,723 textual exports (+171) and 1,847 callback slots (−205); baselines stand at 12 shared-accessor, 44 rebound-callee, 11 orphan-export, 19 uncalled-export, 0 uncalled-function and 0 uncalled-free-function rows; `migration/clippy-debt.json` holds 2,103 rows (7,005 diagnostics) and `migration/ruff-debt.json` 278 rows. `rust/` has 268,914 code lines (+23,460): **243,543 `.rs` code lines** (+23,214), **25,325 `.txt` oracle and notice lines** (+233) and 46 `.toml` lines (+13). Tooling has **105,886 code lines** (+10,623). Simulation retired is **43,092 of 61,148 (70.47%, +916)**. Code-standards inventory at HEAD: 404 missing comment lines, 530 bare-integer sites, 495 wrappers, 4,012 named constants, 0 literal sites, 0 runtime assertion sites (25 const), 45 export-only functions over 7 parameters; rule corpus 4,500 lines (down from 4,506 after this navigation's pruning).

### Running-hour rate history (fork start to merge 237)

Rates are per running hour ([cadences](../root-workflow.md#cadences)), counted between code endpoints from `git log --all --format=%at`, with every endpoint recounted on metric version 5. An hour on a boundary counts in both periods, so periods sum to more than totals. Every period through merge 75 ran on the earlier hardware and every period since merge 75 ran on the [hardware](../rust-migration.md#hardware) of 2026-11-23, so comparisons across merge 75 span that hardware change.

| Period | Running hours | Original retired (per h) | Fork C++ census change (per h) | Merges (per h) |
| --- | ---: | ---: | ---: | ---: |
| Fork start to stop before cleanup (`e800717540`, earlier hw) | 340 | +62,163 (+183) | −4,611 (−14) | |
| Cleanup to merge 75 (`00494f6c23`, earlier hw) | 140 | +628 (+4) | −7,066 (−50) | |
| Cleanup merges 76–164 (`e9f655ffc9`, steering 37–42, 2026-11-23 hw from here) | 121 | +1,089 (+9) | −7,014 (−58) | 89 (0.74) |
| Cleanup merges 165–200 (`2dfa4685f9`, last navigation, steering 43) | 31 | +29 (+1) | −879 (−28) | 36 (1.16; 421/421 finished + closure) |
| Cleanup tail, merges 201–211 (`e1c7b3f222`: M1b/M3/M2, #1223, #1239, fathoms/tools) | 18 | 0 (0) | −1 (0) | 11 (0.61; cleanup exited) |
| To merge 215 (`c24a7b4f0c`: #893 deep check + first 4 phase-3 ports) | 21 | +2,231 (+106) | −1,584 (−75) | 4 (0.19; 4 ports beside deep check) |
| To merge 221 (`44fe75cac4`: 2 phase-3 ports in 3 h + 4 standards PRs in 9 h) | 11 | +1,352 (+123) | −1,287 (−117) | 6 (0.55; 2 ports, 4 standards) |
| To merge 227 (`a503eead70`: phase-3 wave 1) | 11 | +2,553 (+232) | −1,957 (−178) | 6 (0.55; 6 ports) |
| To merge 233 (`81e7d3f95f`: phase-3 wave 1 + phase-2 #1267 YAPF) | 8 | +2,048 (+256) | −2,138 (−267) | 6 (0.75; 5 ports, 1 tools) |
| To merge 237 (`613e35c5f6`: #1272 test, #1273/#1274 tools/anchors, #1276 skills) | 8 | 0 (0) | 0 (0) | 4 (0.50; maintenance) |
| **Sustained porting slice (m221–m233, no deep check or standards PRs)** | **18** | **+4,601 (+256)** | **−4,095 (−228)** | **12 (0.67; 11 ports)** |
| **Post-cleanup overall (m211–m237, incl. #893 & standards PRs)** | **55** | **+8,184 (+149)** | **−6,966 (−127)** | **26 (0.47; 17 ports)** |
| **Since last navigation (m200–m237)** | **72** | **+8,184 (+114)** | **−6,967 (−97)** | **37 (0.51; 17 ports)** |
| **Whole cleanup stage (`e800717540`–m211)** | **307** | **+1,746 (+6)** | **−14,960 (−49)** | |
| **Whole history (fork start–m237)** | **700** | **+72,093 (+103)** | **−26,537 (−38)** | |

What set the rate since merge 200 (measured from the 37 merges, 217 preflight runs and 129 review reports):

- **Cleanup finished on forecast and paid off in net-removal efficiency.** The closure tail (`m201–m211`) took 18 running hours against the 15–23 h horizon projected at merge 200. Once porting resumed (`m211–m237`, 55 h, under the user's temporary lift to four implementers), net fork C++ fell by **85.1% of original C++ retired** (`−6,966 / +8,184`, and `104.4%` in `m227–m233` when `#1267` YAPF retired glue and tests too) against only **7.4%** pre-cleanup (`−4,611 / +62,163` on earlier hardware). During sustained porting (`m221–m233`, 18 h), pace reached **+256 original/h and −228 net fork C++/h** (16× pre-cleanup's net removal rate). Standing 2-implementer pace under ADR 0049 will be lower; at 127–228 net fork C++/h, the remaining 258,675 candidate C++ lines are on the order of 1,130–2,040 running hours (still not a forecast: GUI, platform and vendored areas have no measured pace).
- **Preflight regressed sharply on ownership ports (`#1170` and `#1103`).** On 2026-12-16 (cleanup closure just after `#1225` merged), passing full preflights dropped to `368.5 s` median and Rust failures to `51.0 s`. Once Phase-3 ports began (2026-12-17/18), passing median jumped to **`574.0 s`** over 136 passing runs since `#1225` (`703.5 s` on 12-17 beside `#893`, `576.0 s` on 12-18 without it; **1,953.6 active min + 393.7 slot-wait min = 39.1 job-hours**), and **Rust-check failures surged to `434.5 s` median** across 26 failures (`14/26` ran `371–1,005 s` and failed `Force-warn Rust lint debt ratchet` alongside `Rust formatting, check, warnings and tests`, breaking `#1103`'s `120 s` bar). Only `test-deep.py` (`0` failures vs `5`) held.
- **Review and records-review cycles surged on ownership ports (`#1222`).** Across the 17 Phase-3/2 ports (`#1244–#1270`), draft-to-merge lead time ranged from `3.0` to `18.0` hours (`#1264` took `10.4 h` for `152` net lines in `6,634` changed lines), averaging **`5.47` review reports per port** (93 reports vs `3.52` on cleanup passes), with **`16/17` (94%)** re-checks returning findings, **`10/16` (63%)** closure checks still returning findings, and **`20` separate `records` reviews** (`#1264` took 3).
- **Tooling and `tools/` C++ outgrew net removal.** Tooling grew **`+10,623`** code lines (`95,263 -> 105,886`, 1.5× the `−6,967` fork C++ fall), and tracked `tools/` C++ **grew `+822`** (`14,610 -> 15,432`) as Phase-3 ports added five new `#ifdef WITH_RUST` fixture headers (`grf-file-fixture.hpp`, `station-spec-fixture.hpp`, `grf-config-fixture.hpp`, `change-info-fixture.hpp`, `house-spec-fixture.hpp`) and extended console probes to keep C++ pool fixtures compiling after specs moved to Rust.

### Verdict (cited at `613e35c5f6` before edits)

1. **Goal: holds.** `AGENTS.md`, `docs/planning.md` and `/start-development` align on retiring every original and fork C++ line while preserving observable behavior; roadmap and planning docs updated to mark the cleanup stage exited.
2. **Plan: mostly holds; three gaps corrected.** Every remaining C++ line maps to a phase, Phase 3 is 6 PRs from exiting, and Phase 2 is planned in full (`#716`) and started (`#1267`). Three gaps fixed at source: (a) `docs/planning.md`, `docs/skills/start-development/SKILL.md` and `docs/roadmap.md` omitted [ADR 0044](../adr/0044-supported-targets-no-releases.md)'s mandatory user question on whether the browser (Emscripten) build stays before planning Phase 4 graphics/support; (b) `docs/planning.md` still carried spent `#893` / Phase-3-start wording and lacked the `< 3 ready items` trigger for Phase 4; (c) Phase 3 added five new `tools/simulation/*-fixture.hpp` C++ headers (`+822` `tools/` C++ overall) outside `#736`'s retiring-owner table while `#906` deferred 421 lines of order fixtures to Phase 5 — `docs/porting.md` and `docs/design/reader-pool-placement.md` now require `#736` tracking on every new fixture header and retiring pool fixtures inside Phase-2 pool ports rather than layering shims.
3. **Rules: four doc/sediment failures corrected now; three runtime failures handed to Steering 44.**
   - Pruned dead `#734`/`#735`/`#892`/`#893`/`#500` file-pass and cleanup-stream procedures now that cleanup has exited.
   - Updated lint ratchet / workspace-check docs (`check-rust-workspace.py`, `update-third-party-notices.py --check`, Cargo-gated `rustsec/audit-check`).
   - Marked Phases 4–6 crate seams and external-crate suggestions in `docs/design/reader-pool-placement.md` and `docs/porting.md` as non-binding reference candidates evaluated only when each phase becomes next.
   - Updated stale closed-draft `#714` citation in `docs/design/world-state.md` to `#716`.
   - Handed to Steering 44 (runtime causes need transcript/log diagnosis): preflight regression (`#1170` + `#1103`), port review and records-review surge (`#1222` + `#1090`/`#1073`, plus 6 unreviewed PRs `#1255–#1258`, `#1273`, `#1274`), and macOS cadence failure (`#1134`).
4. **Metrics: holds.** `#1221` (merged in `#1229`) delivered metric version 5 (`COMMAND_SOURCE` in `candidate_cpp_upper_bound`, `.rs`/`.txt` split, stale `REFERENCE_ONLY_CPP` dropped); full-repo audit found only ~6 candidate inline lines (`tools/simulation/multiplayer.py`) outside `*_SOURCE`.
5. **Rate: strong porting acceleration, dragged by preflight and review cycles.** Sustained porting reached `+256` original/h and `−228` net fork C++/h in `m221–m233` (85.1% net-removal efficiency across `m211–m237` vs 7.4% pre-cleanup), while preflight (39.1 job-hours since `#1225`), 5.47 reports/port (`#1264` 10.4 h), and `+10,623` tooling / `+822` `tools/` C++ growth remain the primary measured drags.
6. **Autonomy: holds, with one watch.** Zero open PRs, 0 unplaced issues (`issues.py`: `61 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`), 0 rollbacks since merge 32, and seamless Phase-2 overlap (`#716` planned before Phase 3 ran dry). Watch: `#1134`'s 17-merge macOS blind spot and `#1077` sitting open since 2026-11-26 with an empty baseline.
7. **Steering and fathoms (at navigation time, prior to Steering 44 verdicts):**

   | Review or case | Number it aimed at | Then | Since (m201–m237) | Verdict |
   | --- | --- | --- | --- | --- |
   | Steering 43, `#1223` speed repair + M1b (`#1228`, `#1232`) | Grok / Opus Ir recovery & M1b ~0% overhead | Opus `25,858M`, Grok `24,831M` (m200) | Opus `24,398M` (m210) / `24,596M` (m235, `1.203x`); Grok `23,347M` / `23,563M` (`1.209x`) | **Moved and stayed** |
   | Steering 43, `#1221` tools batch (`#1229`) + planner isolation | Whole-crate gate, metric v5, 0 shared-checkout detaches | Unlisted files bypassed gate; v4 omitted `COMMAND_SOURCE` | Landed at m203 before `#893` and Phase 3; 0 reported detaches | **Moved and stayed** |
   | `#1168` idle slot (closed steer 43) | Host-stopped unheld jobs (fail `>= 1`) | 0 across 36 merges | 0 reported (Steering 44 verifies transcripts) | **Holding** |
   | `#1103` Rust-check early stop (closed steer 42) | Median Rust-check failure (fail `> 120 s`) | `53.0 s` (m167–200) | **`434.5 s` median** over 26 failures since `#1225` (`526.5 s` 12-17, `371.0 s` 12-18; `14/26` ran `371–1,005 s` with `Force-warn Rust lint debt ratchet`) | **Regressed / failed** (Steering 44 folded into `#1170`) |
   | `#1090` / `#1073` unsafe & records reviews (closed steer 42) | Scoped reviews after re-check (fail `> 5` in 10, max 2/PR) | 10 across 7 PRs | **20 records reviews across 17 ports** (11.8 per 10, max **3** on `#1264`; `#1268`/`#1264`/`#1270` took 2/3/2 even after `#1262` fixed `#1259`) | **Came back on ports** (Steering 44 opened `#1277`) |
   | `#1170` preflight (open on `#1067`, fix `#1225` m202) | Passing full median (fail `>= 380 s` over `>= 30`); `test-deep.py` fails (`>= 2`) | `400 s`; 5 `test-deep.py` fails | **`574.0 s` median** over 136 passing runs (`368.5 s` 12-16, `703.5 s` 12-17, `576.0 s` 12-18; `393.7m` slot-wait, 2 probe pairs `43657eece3`/`14247c8796`); **`0` `test-deep.py` fails** | **Failure line crossed** (Steering 44 sent back) |
   | `#1222` unread post-recheck fixes (fix `#1224` m201) | Unread lines per re-checked PR (fail `> 46` over first 10); FIX slot share (`> 38%`) | `92` lines/PR (`30.4%` FIX) | First 10: `42.6`; **all 25: `57.8`** (`1,446` lines); **17 ports: `68.5`** (`1,165` lines), `16/17` closures, `10/16` closure findings, `5.47` reports/port | **Closed in Steering 44** after separating closure vs post-closure fixes |
   | `#1134` macOS cadence (restarted at `#1165`) | Cadences seen by catch-up tick still unbuilt (fail `> 1` in 10); failed catch-up runs | 8/10 cadences, `0` unbuilt | **14 cadences since `#1165`: 4 consecutive unbuilt after catch-up** (`49832072327` att 5, `50071550636` att 2, `50220681871` att 2, `50269441407` att 2); 0 failed catch-up runs; 17-merge macOS blind spot | **Superseded by ADR 0044 / `#1281`** (macOS CI retired) |

### Handed to Steering 44 (archived — executed in Steering 44)

- **`#1170` and regressed `#1103` (`tools/preflight.py`, `tools/lint-ratchet.py`).** History: `#1103` (closed S42 at 80 s, held S43 at 53 s) halted preflight on Rust-check failures; `#1225` (m202) split Python tests and fixed the compile-check lock, holding at `368.5 s` / `51.0 s` on 12-16 before Phase-3 ports and `#1255`–`#1258` pushed passing runs to `574.0 s` and Rust-fail runs to `434.5 s`.
- **`#1222` and returned `#1090`/`#1073` records reviews (`docs/workflow.md`), plus unreviewed PRs `#1255–#1258`, `#1273`, `#1274`.** Tested in Steering 44 (see [steering.md](steering.md)).
- **`#1134` macOS cadence (`4` consecutive unbuilt cadences after catch-up).** Later superseded by [ADR 0044](../adr/0044-supported-targets-no-releases.md) and `#1281` retiring macOS CI.
- **Phase-3 `tools/` C++ growth (`+822` lines, five new `*-fixture.hpp` headers) and `#1077`.** Recorded on `#736` and diagnosed on `#1077` in Steering 44.

### Phase-3 wave planning history (archived from roadmap)

Phase 3 was planned in full in [the plan on #669](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7590355952), which assigned each of the 419 remaining source files of the script API, network, NewGRF and save/load areas (38,467 lines) an owner or named later phase. Networking (`#730`, `#1199` and `#668`, 5,521 lines) moved to phase 5 on 2026-12-17 ([ADR 0057](../adr/0057-networking-moves-to-phase-5.md)), and `gamelog_sl` (402) to phase 4 by root's ruling, leaving 21,953 lines in phase-3 owners and 16,514 in later phases (4,384 pool/map chunks in phase 2, 550 in phase 4, 10,523 network/GUI/platform in phase 5, 1,057 VM shims in phase 6). The user released the first dispatch from waiting on `#893`'s report on 2026-12-17.

First-wave initial plan (3,990 to 5,200 counted net lines):

| Chain | Owner | Net fork C++ removed, counted by its planner | Plan |
| --- | --- | ---: | --- |
| NewGRF | **#1192** F1, configuration, publication and actions | 2,350 to 2,900 | Five PRs (later six with sprite-group records). The first moved the loader table into a `*_table.h` header; the fourth moved `GRFConfig` before save/load readers while keeping C++ access for networking. |
| Save/load | **#573** S1, the codec | 400 to 500 | One PR, with growth records for about 35 callback slots. |
| Save/load | **#1201** S2, chunk handlers of the families with no pool | 690 to 960 | Three PRs, after `#573`; `gamelog_sl` (402 lines) moved to phase 4; third (`NGRF`, `AIPL`, `GSDT`, script save stream) after `#1192` PR 4 and `#1194` PR 2. |
| Scripts | **#1194** A4, discovery, configuration and orchestration | 380 to 610 | Three PRs. About 2,600 lines of its files are VM frames and stack conversions staying for phase 6. |
| Scripts | **#1200** A1, infrastructure script APIs | 170 to 230 | One PR, beside `#1194` PRs 2 and 3. |

State at merge 233: `#573` (`#1246`), `#1200` (`#1251`), `#1242` (`#1245`, `#1250`) and `#1194` (`#1247`, `#1253`, `#1264`) merged and closed. `#1192` merged five PRs (`#1244`, `#1248`, `#1254`, `#1263`, `#1270`) with a sixth for sprite-group records ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1192#issuecomment-7842618479)); `#1201` merged two of three (`#1249`, `#1260`); `#1227` merged two of four (`#1265`, `#1268`).

Second-wave body recounts on `#669`:

| Owner | `#669` estimate | Counted | Disposition |
| --- | ---: | ---: | --- |
| [A2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601538688), world and economy script APIs | 850 to 1,250 | 250 to 390 | Two PRs: town, industry and subsidy after `#635`; station, airport and company after `#634` and `#907`. 688 of 2,035 lines stay for phase 6. |
| [A3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601568629), vehicle and order script APIs | 950 to 1,500 | 820 to 1,120 | Four PRs: engine after `#637`, vehicle after `#656/#598/#599`, order after `#906`, group after `#907`. |
| [A5](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601586238), story, text, list, goal and league APIs | 500 to 950 | 300 to 470 | First-wave part (`#1243`, 225–345 net lines): text encoder + button/news/viewport + service-backed goal/story/league/sign wrappers; station/waypoint lists folded into A2. |
| **#1227** [F2](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601670337), remaining feature definitions | 700 to 1,200 | 425 to 830 | Moved to **first wave**: four PRs after `#1192` PRs 2 and 3; top 185 lines after `#498`. |
| [S3](https://github.com/fetch-laboratories/openttd-rust/issues/669#issuecomment-7601623941), afterload and legacy conversion | 1,700 to 2,450 | 3,300 to 3,700 | **Split:** 101 single-pool statements move with each Phase-2 pool port; no-pool conversions became first-wave `#1242` (merged). |
