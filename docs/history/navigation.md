# Navigation log

Archive of the latest macro navigation audit and historical rate table moved out of [docs/roadmap.md](../roadmap.md). Add new navigation entries at the top; older entries and archived phase plans stay in Git history.

---

## Navigation at merge 277 (`860be5a5cd`, 2026-12-22)

Agent: /root/navigation | Model: claude-opus-5-6 | Reasoning effort: not-reported-by-host

Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 5: comments, blanks and preprocessor lines excluded, minimal diff, `--no-renames` against the pin; scope is `src/` plus generated records for all platforms, plus tracked C++ outside `src/` and generated non-record ABI checks as evidence, and candidate-compiled `*_SOURCE` Python strings in `candidate_cpp_upper_bound`). Changes compare merge 237 (`613e35c5f6`), recounted today with the same tool: its figures are unchanged, so no line of the change is an inventory correction.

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
