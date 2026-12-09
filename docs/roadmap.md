# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

Base is at merge 144 (`c377831bde`, #1140), and the project is paused at the user's request ([checkpoint](#resume-checkpoint)). Root took the counts of the stocktake at merge 143 (`b7f93ab6fd`, `.local/stocktake-143/`) and wind-down came before its profile finished, so the figures below are the merge-143 counts beside the merge-131 stocktake, and the [speed](#speed) table is still merge 131's. The interval from merge 131 to merge 143 was 13 running hours ([who decides](../AGENTS.md#who-decides)). The next stocktake follows merge 155. The platform cadence at merge 134 passed on every platform once `ci-macos-catchup.yml` (#1135) had rerun its macOS Debug job; at merge 139 every job passed but macOS Release, which no hosted runner took, and the catch-up reruns it; the cadence after merge 144 was not dispatched before the pause.

- **#734 has 230 of 316 workset files finished and 39,227 lines left** (from 51,497 at merge 131). In merges 132 to 143 the lines left fell by 12,270: 944 a running hour, against 574 over the interval before and 996 in its last eight hours. At 944 an hour the lines left are about 42 running hours of passes, before the 56 unfinished files in no workset (14,605 lines), closure and #893. Worksets 01 to 11, 13, 20, 22 and 23 are finished: 11 closed with #1121 (merge 134, #1107). Unfinished: 12 (3,524 lines in 3 files), 14 (2,340 in 2 at merge 143; #1140 at merge 144 finished `landscape_generation.rs`), 15 (4,865 in 7), 16 (4,520 in 4), 17 (3,553 in 3), 18 (736 in 2), 19 (4,558 in 9), 21 (4,220 in 8) and F (10,911 in 48).
- **Fork C++ is at 266,863 lines** (267,279 at merge 131): 416 fewer, 32 a running hour, the same rate as the interval before. Original C++ retired is 63,461 lines, 22.32% (simulation 42,076 of 61,148, 68.81%). The boundary has 2,387 callback slots (85 fewer) and 1,469 textual exports (10 more). Tracked tools C++ rose by 67 lines to 14,496, on growth records the passes' reviewers accepted. #735 is at 60 functions over seven parameters (from 84), #892 has 58 run-time assertion macro sites in 27 files (from 80 in 34), and the shared-accessor baseline fell from 17 to 16, rebound-callee from 168 to 143 and orphan-export from 15 to 13.
- **The implementer limit and what the session measured.** [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two is the standing limit and holds again from the next session. For root's session from 2026-12-08 06:10Z the user lifted it ("there is no worker limit. number of workers is dictated by system load", then "for this session. not permanent"). Seven implementers held the CPU stall share (`some avg300` in `/proc/pressure/cpu`) at 60% to 73% for hours with a load average of 20 to 30 on eight threads, and the user's desktop reported overload; the user and root settled on five agents, every agent root starts counted ([team](team.md#slots)). Three overlapping builds fill the host whatever the count, so the load read at a dispatch says little.
- **The review allowance is the tighter limit.** Codex reached its usage limit at about 13:00Z on 2026-12-08 and four PRs waited about three hours until the user restored it (#1124, closed). `python3 tools/review-allowance.py` (#1129) now prints it: 7% of the seven-day window used at 17:17Z on 2026-12-08 and 23% at 02:02Z on 2026-12-09, about 16 points for twelve PRs and nine plans. The window resets 2026-12-15 15:17Z. Conflicted base updates between parallel passes each cost a scoped review (#1131 needed three).
- **Defects in how the fork is run, found and repaired in the session:** GitHub's block on `pull_request_target` (#1119); `ci.py` waits that could not end on a conflicted PR, and a head left without its `Full validation` status (#1129); macOS cadence jobs that got no hosted runner in GitHub's daytime shortage (fathom case #1134, #1135); and a tools self-test that failed whenever it ran under `migration.py env` (fathom case #1138, #1141). Both cases stay open for steering to read their numbers.
- **The user's decision in the session:** where the original's map generation differs by platform, Linux's result is the specification ([ADR 0055](adr/0055-linux-order-where-the-original-differs-by-platform.md), from question #1137).
- **Speed:** no profile was taken at merge 143. #1127 closed on a count at merge 135 that puts the road pathfinder's slope read back below merge 119 without a change, and #1128 closed unmerged ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1127#issuecomment-7531939666)). Four per-pass counts on `play-padhattan-ridge-2016-manual` rose by 0.1% to 0.4% in C++ redraw marking the passes did not touch; #1136's found more viewport windows open on average, which fits news windows closing on wall-clock time in runs of different length. Root's notes are on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7534426823); the next profile confirms it from two counts of one binary and says whether the harness should pin that clock.
- No rollback has happened since merge 32. Full phase-3 planning is not triggered, and near-full reproduction is not met. `python3 docs/skills/steer/issues.py` ended `74 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue` before this commit. Root read the one excluded line's issues' states only, not each issue, so its return conditions are not re-checked here. Not done at this stocktake, for the pause: the profile, the fan-in recount, the unmerged-branch count, #939's counts and the tools batch for merges 144 to 155, which root picks at resume.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 3).

| Measured quantity | Merge 131 | Merge 143 | Change per running hour (m132–143, 13 h) |
| --- | ---: | ---: | ---: |
| Original C++ remaining | 220,961 | 220,894 | −5 |
| Fork source glue, including generated records | 27,562 | 27,278 | −22 |
| Compiled source and generated records C++ | 248,523 | 248,172 | −27 |
| Tracked tools C++ evidence | 14,429 | 14,496 | +5 |
| ABI-generated non-record C++ evidence | 4,327 | 4,195 | −10 |
| Measured fork C++ series | 267,279 | 266,863 | −32 |
| Original C++ retired, of 284,355 | 63,394 (22.29%) | 63,461 (22.32%) | +5 |
| Simulation C++ retired, of 61,148 | 42,011 (68.70%) | 42,076 (68.81%) | +5 |
| Historical regex exports / callback slots | 1,459 / 2,472 | 1,469 / 2,387 | +0.8 / −6.5 |
| Shared-accessor / rebound-callee / orphan-export baseline rows | 17 / 168 / 15 | 16 / 143 / 13 | |
| Exports held only by uncalled members (baseline only shrinks) | 19 | 19 | |
| Uncalled C++ free functions in #1077's baseline | 0 | 0 | |
| Embedded C++ outside the census: oracle recipes | 302 | 302 | |
| Rust / tooling code lines | 222,091 / 85,286 | 225,907 / 86,738 | +294 / +112 |

| Source area / phase relationship (merge 143) | Original | Retired | Remaining | Fork glue |
| --- | ---: | ---: | ---: | ---: |
| Simulation logic (phase 1) | 47,424 | 38,316 | 9,108 | 3,824 |
| Simulation storage (phase 2) | 13,724 | 3,760 | 9,964 | 1,328 |
| NewGRF, save/load, script API and network (phase 3) | 51,794 | 13,109 | 38,685 | 3,204 |
| Support, graphics and viewport (phase 4) | 32,602 | 1,130 | 31,472 | 538 |
| GUI and platform (phase 5) | 64,120 | 424 | 63,696 | 466 |
| Vendored (phase 6) | 55,148 | 2,317 | 52,831 | 0 |
| Data tables | 17,295 | 4,391 | 12,904 | 14 |
| Upstream tests and fork test glue | 2,248 | 14 | 2,234 | 4,748 |
| Boundary layer | 0 | 0 | 0 | 13,156 |

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. This interval's passes added: to #1040, the two divisions `EvalAdjustT` leaves undefined ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7508332072)) and the range-search assertion that cannot fail; to #1042, the three PBS level-crossing reads no witness places, `IsDepotTypeTile`'s air arm and the order of the house rerandomisation's two tile reads; to #1043, `CmdShowStoryPage` in execute mode. No retained profile loads a NewGRF, so the sprite-group evaluator's own cost is unmeasured: #1118 counted the generation scenario, which never reaches it. #503 deep checks remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`, given as "tree; in finished files". Their "in finished files" parts rise as files finish and are mostly rows a reviewer would dismiss, such as export parameters and raw adapters. Root adds the next column at its stocktake ([selection](planning.md#selection)).

| Stream | Inventory | Merge 119 | Merge 120 | Merge 131 |
| --- | --- | ---: | ---: | ---: |
| #734 | Workset files with a finished pass | 186 of 318 | 188 of 318 | 208 of 316 |
| #734 | Workset lines in finished files | 166,485 | 169,289 | 183,934 |
| #734 | Lines left in unfinished workset files | 61,257 | 59,465 | 51,497 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 1,153; 267 | 1,124; 267 | 1,022; 259 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 1,141; 416 | 1,138; 437 | 1,104; 436 |
| #734 | Transparent wrapper types / named constants | 398 / 4,182; 153 / 1,909 | 399 / 4,180; 154 / 1,924 | 418 / 4,289; 172 / 2,090 |
| #734 | Literal sites standing for a named value | 0; 0 | 0; 0 | 0; 0 |
| #734 | #892's production assertion macro sites at run time (`debug_assert*!` / `assert*!` / `unreachable!`), with compile-time `assert!` beside them | 89 in 41 files (6 / 30 / 53); 37 in 16 (0 / 14 / 23). Compile-time 18; 15 | 88 in 40 files (6 / 30 / 52). Compile-time 18 | 80 in 34 files (3 / 30 / 47); 37 in 16 (0 / 14 / 23). Compile-time 18; 17 |
| #735 | Functions over seven parameters | 91 (61 FFI, 12 helpers, 18 commands) | 90 (61, 11, 18) | 84 (57, 11, 16); 34 in finished files (33, 1, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 28 / 6 | 28 / 6 | 28 / 6 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,395 / 4,735 | 14,395 / 4,735 | 14,429 / 4,714 |
| #738 | Rule corpus lines | 4,362 | 4,362 | 5,477 |
| None | Ruff rows | 282 | 282 | 282 |

The workset count is one command since #1065 (`docs/worksets.md`): 316 entries, none without a file. At merge 131, 21 finished files (10,348 lines) and 56 unfinished Rust files (14,508 lines) are in no workset; `.local/stocktake-131/4-worksets.txt` lists them, and [closure](#cleanup-work-order) places them. The lines left are the measure ([selection](planning.md#selection)).

#738's corpus rose by 1,115 lines above its end state. 1,103 of them are `docs/workflow-lessons/report.md` and `guide.md`, which another thread added on 2026-12-02 for other repositories at the user's request: they hold no rule an agent of this fork follows, and the counting command counts every Markdown file under `docs/` but the roadmap and the components. The rule docs themselves grew by 12 lines. Steering decides whether the command excludes that folder; root changes neither.

Counting commands:

- **#734:** reconcile the issue workset manifest with merged complete-file pass PRs, then count current files with `wc -l`; a deleted finished entry remains in the denominator, and mechanical caller edits do not finish a file. The lines left are the `wc -l` of the workset files that `migration/finished-files.txt` does not list; their fall per running hour gives the stream's remainder. Run `python3 tools/code-standards-inventory.py [--head REV]` for the tree and with the finished paths for that subset; its `Assertion macros` line gives #892's sites, run-time and compile-time apart. The scripts of the merge-95 count are in `.local/stocktake-95/`.
- **#735:** use the tracked long-signature inventory counter, `migration/clippy-debt.json` (`too_many_arguments` keys) and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy and Ruff rows:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `python3 tools/orphan-exports.py --report-uncalled`, `wc -l` of the three baseline files, and the debt files (keys are `sites` entries, diagnostics the sum of their list lengths). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/)') | wc -l`.

### Speed

The merge-131 profile on clean `a496792bf7` is the latest: root took it twice, under load and then on a quiet host, and the quiet one (`20261208T143041Z-3751543`) is the record. All seven exit saves compared with no difference in both. The driver exited 1 on its anchor identity guard for every scenario, as it has since an unattended upgrade of the system's `libssh-4` on 2026-11-24 changed the digest of one linked library (#275), so these projections are computed from the report's instruction counts and the anchors by the [formula](speed.md#instruction-projections). Both profiles' output is retained in locked `.local/worktrees/root-profile-merge131`, the previous tip for attribution at the next profile; the merge-119 profile checkout `.local/worktrees/root-profile-merge119` is kept unlocked until #1127 has compared against it.

| Scenario | Original Ir (merge 131) | Candidate Ir (merge 131) | Change since merge 119 | Candidate / original (merge 119) | Candidate / original (merge 131) | Projection (merge 131) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,266,577,837 | 2,753,705,425 | −0.75% | 1.2246 | 1.2149 | 1.172488x |
| Opus | 21,771,918,946 | 26,274,292,590 | +1.55% | 1.1883 | 1.2068 | 1.332503x |
| Grok | 20,967,883,055 | 25,232,942,514 | +1.55% | 1.1850 | 1.2034 | 1.353905x |
| P1996 | 3,607,247,865 | 4,412,961,587 | +0.56% | 1.2185 | 1.2234 | 1.319243x |
| P2000 | 6,063,087,431 | 7,241,331,830 | +0.50% | 1.1872 | 1.1943 | 1.401373x |
| P2016 | 11,235,059,297 | 13,468,679,878 | +0.45% | 1.1816 | 1.1988 | 1.343582x |
| Drawing (diagnostic) | 2,149,049,882 | 2,153,759,985 | −0.04% | 1.0026 | 1.0022 | 1.004577x |

Generation and three play scenarios run fewer instructions than their anchors, so their projections are their anchors' ratios. Opus and Grok run 0.56% and 0.69% more than their anchors, the first scenarios above an anchor since the hardware change, which moves their projections to 1.333x and 1.354x (+1.12% and +1.37%). None is in its band: generation is at 1.172x against 1.235x and the highest play record, P2000, at 1.401x against 1.52x. No projection rose by 3%, so [speed policy](speed.md#policy) asks for no attribution; root attributed the rise all the same, since one pass had merged unmeasured.

The rise is real and is inside road vehicle ticks ([per-function counts on #275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7520673586)). The candidate's counts on Opus, Grok and generation agree to 0.01% between the loaded and the quiet profile; only P2000 differed, by its known 0.45% wall-clock reading. `road::tick_part` costs 421M more instructions on Opus and 376M more on Grok than at merge 119, of whole-run rises of 401M and 384M. Two causes account for it:

- **The slope height on the vehicle path:** `movement::Context::get_slope_pixel_z` rose by 218M on Opus and 231M on Grok, over half of each rise. #1111 (merge 128) finished `landscape.rs` with `GetPartialPixelZ`'s 20 named slope arms, and its play-save count did not finish inside a two-hour job on the loaded host, so it merged unmeasured. **#1127** is the maintenance work order that repairs it, dispatched when reviews can run.
- **The road map readers #1115 (merge 129) typed,** about 170M to 240M: `is_level_crossing` with the original's nested assertions and the `road_map.rs` reads inlined into `tick_part` and the road pathfinder. #1115 measured +0.69% on Grok at its own base and head after two fixes took out a +15% rise from readers that had stopped inlining. #1121 (`road_cmd.rs`) found the same loss in the shared readers it now also calls (+0.70% on Grok) and forces them inline before its review.

The other per-pass counts ([ADR 0054](adr/0054-per-pass-counts-run-beside-review.md)): #1111 −0.16% and #1118 −0.13% on generation. The original's counts in this table are a cached reference result produced again since merge 119 (P2016's is 0.98% lower, P1996's 0.16% higher) and are identical in both of today's profiles.

Until a quiet pass re-anchors, `simulate --instructions` exits 1 after recording its counts, and a pass compares raw candidate counts at base and head, taken under similar load on one day. A count that cannot finish on a loaded host is taken again on a quiet one before the pass merges: an unmeasured merge cost this interval its largest rise.

## Course

- Execution order: the cleanup stage, then phase 3 readers, then phase 2 storage with each pool's save/load, then phases 4, 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0003](adr/0003-work-order-cleanup-readers-storage.md)).
- Yardstick: net fork C++ removed, counting C++ under `tools/` and `src/tests` ([cost decisions](planning.md#cost-decisions), [ADR 0022](adr/0022-progress-is-net-cpp-removed.md)).
- Limits: [implementer slots](team.md#slots) and the [stocktake cadence](root-workflow.md#cadences).

## Phases

Agent: /root (Claude Code navigation) | Model: claude-fable-5-2 | Reasoning effort: 80 (host-reported number)

Phase numbers name content; the execution order sets the sequence. Phase 1 (simulation logic) exited at integration 63.

Position at merge 75 (`00494f6c23`), measured on 2026-11-23. Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 3): comments, blanks and preprocessor lines are excluded, and the scope is `src/` plus generated records for all platforms, not one executable. Parentheses compare the last navigation, `c80ace14b8` (merge 59, `f24c05dbe9`), recounted with the same metric; the recount matches its published figures. Areas are accounting buckets; the last column names what removes each.

| Area | Original | Retired (change) | Remaining (change) | Fork glue (change) | Compiled C++ (change) | Removed by |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 38,015 (+154) | 9,409 (−154) | 5,070 (−520) | 14,479 (−674) | Phase 1 has exited; its residue goes with its consumers: drawing functions in phase 5, startup (`openttd.cpp`) in phase 4, facades and other bodies with their phase-2 owners |
| Simulation storage | 13,724 | 3,463 (+221) | 10,261 (−221) | 1,380 (−4) | 11,641 (−225) | Phase 2 |
| Save/load | 13,388 | 1,440 (+5) | 11,948 (−5) | 1,070 (0) | 13,018 (−5) | Phase 3, except about 4,300 lines of pool and map chunks and their compat tables, which go with phase 2 |
| Script API | 14,908 | 2,399 (−7) | 12,509 (+7) | 750 (0) | 13,259 (+7) | Phase 3; VM and binding shims in phase 6 |
| Network | 12,713 | 3,272 (+12) | 9,441 (−12) | 1,075 (−83) | 10,516 (−95) | Phase 3 |
| NewGRF | 10,785 | 5,986 (+12) | 4,799 (−12) | 368 (−4) | 5,167 (−16) | Phase 3 |
| Support | 21,617 | 1,054 (+81) | 20,563 (−81) | 539 (−5) | 21,102 (−86) | Phase 4 |
| Graphics and viewport | 10,985 | 19 (+12) | 10,966 (−12) | 4 (0) | 10,970 (−12) | Phase 4 |
| Data tables | 17,295 | 4,367 (0) | 12,928 (0) | 14 (0) | 12,942 (0) | Each table with its last C++ consumer, in phases 2 to 5 |
| GUI | 52,179 | 415 (0) | 51,764 (0) | 463 (0) | 52,227 (0) | Phase 5 |
| Platform | 11,941 | 8 (+8) | 11,933 (−8) | 2 (0) | 11,935 (−8) | Phase 5 |
| Vendored | 55,148 | 2,317 (0) | 52,831 (0) | 0 (0) | 52,831 (0) | Phase 6 |
| Upstream tests and fork test glue | 2,248 | 14 (0) | 2,234 (0) | 4,857 (+87) | 7,091 (+87) | Fork tests with the pools and readers they reach ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md)). Upstream tests go with the code they test; Catch2 goes when the last C++ test leaves |
| Boundary layer | 0 | 0 (0) | 0 (0) | 15,919 (−370) | 15,919 (−370) | Each side's owner; the final exit |
| **Source total** | **284,355** | **62,769 (22.07%, +498)** | **221,586 (−498)** | **31,511 (−899)** | **253,097 (−1,397)** | |
| C++ under `tools/` | | | | 14,473 (−21) | 14,473 (−21) | With the pools, readers and boundaries each file reaches (#736's classification) |
| ABI-generated non-record C++ | | | | 5,130 (−173) | 5,130 (−173) | With the records and layouts it checks |
| **Fork C++ census** | | | | | **272,700 (−1,591)** | |

Inventory correction, apart from retirement: no original C++ came back. The script API row shows 7 lines fewer retired although no file under `src/script`, `src/ai` or `src/game` changed between the endpoints: the metric now counts the constructor of `ScriptRailTypeList`, whose file #666 deleted, as remaining. That is a counting effect, and its cause is not traced. The rates table below is recounted with version 3 at every endpoint.

Of the 19,603 evidence lines, 17,976 are candidate or shared, none is reference-only and 1,627 are unresolved, which the census counts as candidate. Outside the census are 836 raw lines of C++ in Python strings and 302 lines of oracle recipes, which compile only against the pinned original. The boundary has 1,467 exports (−34) and 3,039 callback slots (−139). Rust has 200,156 code lines (+9,860) and tooling 77,314 (+3,781).

Rates are per running hour ([who decides](../AGENTS.md#who-decides)), counted between code endpoints from `git log --all --format=%at`. An hour on a boundary counts in both periods, so the periods sum to a few hours more than the totals. Every period ran before the [hardware change](rust-migration.md#hardware) of 2026-11-23, since the last code commit is from 2026-11-19; the next navigation's first period spans it. The last column is the lines left in #734's unfinished workset files, with their fall per running hour.

| Period | Running hours | Original retired | Per hour | Fork C++ census change | Per hour | #734 lines left (fall per hour) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fork start `6ced7c097e` to the stop before cleanup, `e800717540` | 339 | +62,150 | 183 | −4,600 | −14 | |
| Cleanup to `61c6d2c598` (integration 146) | 32 | −40 | −1 | −2,711 | −85 | |
| To steering 34, `3a2d52b870` | 39 | +109 | 3 | −1,509 | −39 | |
| To steering 35, `5b0b8427b8` (merge 47) | 23 | +2 | 0 | −457 | −20 | 116,327 |
| To merge 59, `f24c05dbe9` (the last navigation; steering 36 followed) | 9 | +50 | 6 | −787 | −87 | 105,623 (1,189) |
| To merge 71, `603724a3fd` (the stocktake) | 36 | +472 | 13 | −1,333 | −37 | 100,290 (148) |
| To merge 75, `00494f6c23` | 6 | +26 | 4 | −258 | −43 | 98,024 (378) |
| **Since the last navigation** | **42** | **+498** | **12** | **−1,591** | **−38** | **−7,599 (181)** |
| **Cleanup stage so far** | **139** | **+619** | **4** | **−7,055** | **−51** | |
| **Whole history** | **478** | **+62,769** | **131** | **−11,655** | **−24** | |

What set the rate:
- The cleanup stage retires no original C++ by design ([ADR 0004](adr/0004-cleanup-before-porting.md)). It has run 139 of the fork's 478 running hours. The 619 lines retired in it are forwarding bodies that design-fault repairs removed.
- #734's pace fell to about a sixth after merge 59: the lines left fell by 1,189 a running hour in merges 48 to 59 and by 181 in merges 60 to 75. Merges per session hour fell from 1.6 to about 0.6. Three measured changes account for it, each by about a factor of two:
  - **Fewer PRs in flight.** On average 4.0 PRs were open in the session of merges 48 to 59, then 2.7 and 2.2 in the sessions of 2026-11-14 and 2026-11-18, under the limit of two implementers ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md), the user's).
  - **Each PR takes longer.** The median time from a PR's opening to its merge rose from 1.6 hours to 2.3 in merges 60 to 65 and 3.0 in merges 66 to 75. Review reports for each PR rose from 3.2 to 8.5 and 7.8, the share of reports with findings from 38% to 49% and 88%, and review-fix commits for each PR from 1.8 to 4.7 and 11.8. Two reviewers for each group came with steering 36, after merge 59, and the `gpt-6.2-sol` reviewer at merge 66.
  - **Fewer merges were file passes.** Nine of 12 before and 6 of 16 after. The other 10 were shared services, string IDs, two tools batches, #994 and the tile-loop repair, which are cleanup work that leaves the lines-left count where it was.

  Twelve of the 41 distinct running hours also had only Markdown commits.

  Steering 37 audited the review load named here; its result and rule changes are under [latest steering actions](#latest-steering-actions).
- At 181 lines a running hour the 98,024 lines left are about 540 running hours of passes, before closure and #893; at the 378 of merges 72 to 75 they are about 260. The fork's whole history is 478 running hours. The last navigation's "about seven more days" used the pace of merges 48 to 59.
- The merge-71 stocktake projected that remainder from finished lines per running hour, which also count the growth of files already finished: it gave 285 running hours where the lines left gave 680. [Selection](planning.md#selection) now measures the lines left.
- Ownership ports retired 183 original lines a running hour before the cleanup, at which the 221,586 lines left are about 1,210 running hours. That is not a forecast: it produced the code the cleanup is redoing, no port has been made under the current review rules, and the GUI, platform and vendored code have no measured pace.
- ADR 0049's compile times predate the hardware change and do not compare with later ones ([hardware](rust-migration.md#hardware)); a later measurement of the limit starts from the new hardware.

| Order | Stage | Size now | Exit (end state) | Status |
| ---: | --- | --- | --- | --- |
| 1 | Cleanup | #734: 142 of 319 workset files finished; 176 files and 98,024 lines are left, about 540 running hours at the pace since merge 59. #735: 115 long functions, 42 debt keys and 9 allows at merge 71. #736: 14,473 counted tools C++ lines and 4,857 fork test lines, plus separately inventoried embedded C++. #737 and #738 are closed at their end states | #734: all 319 files finished and [closure](#cleanup-work-order) done; #735 closes with it. #736: no file the [classification](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6804817013) calls movable remains, as [steering 35 amended it](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910); each remaining C++ file under `tools/` and `src/tests`, and any embedded C++, either checks the calling boundary itself or reaches a live native pool, reader or production caller, and names the owner or boundary whose retirement removes it ([evidence](porting.md#evidence)). The 65 pool and reader fixtures stay native until their owners retire them. Lint ratchets shrink per PR but set no exit, and the structural Clippy rows are outside it. Read each end state from the code and inventories, not from issue state | Current |
| 2 | Phase 3: readers (script API, NewGRF, network, content, admin, save/load outside pool chunks) | About 37,700 compiled lines: script API 13,259, network 10,516, NewGRF 5,167, and save/load 13,018 less the pool and map chunks. The [queued owners](#after-cleanup) estimate 4,600 to 7,000 net C++ removed, so about 31,000 to 33,000 lines have no owner yet | Readers run in Rust with evidence for their observable outputs. Every remaining body in these buckets has a named later owner: VM and binding shims phase 6, script and network GUI phase 5, pool chunks phase 2 | Next. Plan it in full before cleanup's last items are dispatched ([goal and phases](planning.md#goal-and-phases)), and no sooner: the user declined planning it during cleanup as far too early. |
| 3 | Phase 2: storage, each pool with its save/load chunks, then the map | 11,641 compiled lines in storage, about 4,300 save/load chunk lines, the logic residue assigned to pool owners, and record field routes in the 15,919-line boundary layer | Rust owns every pool's records, slots, allocation, iteration, lifetime and save/load, then map allocation and remaining map bodies; no Rust-used field behind a native service | Queued; placement in the [reader and pool placement](design/reader-pool-placement.md) design |
| 4 | Support | About 32,100: support 21,102 and graphics and viewport 10,970, plus their data tables and startup | As in [planning](planning.md#goal-and-phases) | #3; planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |
| 5 | GUI, drawing and platform | About 64,200: GUI 52,227 and platform 11,935, plus simulation and data-table drawing | As in [planning](planning.md#goal-and-phases) | As phase 4 |
| 6 | Vendored and final retirement | Vendored 52,831, plus whatever boundary, test and evidence C++ remains | Every original and fork-written C++ line retired and candidate native targets removed ([goal and phases](planning.md#goal-and-phases)) | As phase 4 |

Verdict at this navigation (cited at `ca752b114a`):
1. **Goal: holds.** `AGENTS.md:3-4`, [goal and phases](planning.md#goal-and-phases) and `/start-development` name the same end: a Rust-only game with every original and fork-written C++ line retired.
2. **Plan: holds.** Every remaining line has a phase that removes it, and phase 3 is planned in full before the cleanup's last items are dispatched.
3. **Rules: hold.** ADR 0004 keeps original retirement near zero through the cleanup by design. That cost is known and accepted, and the user confirmed it at this navigation.
4. **Metrics: one failed and is corrected.** `docs/roadmap.md:13` and `docs/planning.md:27` measured #734 by files and lines finished, which more than halved its projected remainder.
5. **Rate: the cleanup's own pace is the finding.** It fell to about a sixth after merge 59, from the three measured changes above.
6. **Autonomy: holds.** `docs/roadmap.md:13` left the cleanup's pace to steering 37 unmeasured; this navigation measured its causes and leaves steering 37 the audit of the review load.

Root's first actions on resume:
1. Follow the [resume checkpoint](#resume-checkpoint) and the [latest steering actions](#latest-steering-actions), and continue the cleanup. Plan phase 3 at its recorded trigger.
2. At each stocktake, record the lines left in #734's unfinished files and their fall per running hour, and project the stage's remainder from that ([selection](planning.md#selection)).

## Cleanup work order

Each stream issue holds its batches, rules, proof and inventory. [Selection](planning.md#selection) ranks cleanup work by stream inventory. File ownership and file-set checks follow [team](team.md#ready-queue-and-pipelining); what a cleanup PR needs to merge is in [integration](root-workflow.md#integration).

Slots: one [implementer slot](team.md#slots) always runs a #734/#735 file pass when one is ready, because the stage exits when the file passes do. With every slot on file passes the lines left fell by 947 a running hour in merges 84 to 89 and by 789 in merges 90 to 96; with file passes at 43% of slot time they rose in merges 76 to 83. Another slot takes, in this order: a defect that fails other PRs' runs, a member of the shared-service family below, and otherwise a file pass of its own chain. Each slot works its own chain of passes, on worksets that do not call the other chains' ([sizing](planning.md#sizing)); the [ready queue](#ready-queue) names the chains. #738 is closed at its end state.

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The batch of merges 120 to 131 was #1100, merged as #1110 (merge 124): its six items are delivered, and #1119 (merge 125) was the interval's second tools PR, allowed as a defect that failed other PRs' pushes (#1117). The batch of the interval starting at merge 132 is **#1125**: `ci.py` waits that cannot end on a conflicted PR (2 stalls, about 125 slot-minutes), `ready` and `enqueue` dispatching `ci-invalidate.yml` for a head with no `Full validation` status (root made the call by hand 7 times), and moving what names #1040's list to cover its continuation #1126. Root adds items with their counts when steering's counts for merges 121 to 131 show them. Plan and dispatch #1125 within merges 132 to 143 on a slot whose chain waits or ahead of lower-cost work. New inventory visibility is not C++ deletion.
2. **The shared-service family:** shared services, accessors and string IDs that several files need. Merged: news and script events (#982), windows and sound (#1001), errors (#1005), console and chat (#1008), the string IDs (#995, #1006, #1033), the framerate service (#1020) and `BaseStation::xy` (#1028). Left: `Vehicle::Tick`'s dispatch (#1011, after the `ship_control.rs` pass) and the shared crate (#998, with strgen's port in phase 4). The family is closed at these two: root opens a new member only with the counts [selection](planning.md#selection) asks for. Until a member merges, a pass keeps the carriers it would replace and names the work order ([design faults](porting.md#design-faults)).
3. **#734/#735 file passes.** One PR per workset in the #734 manifest finishes every file it touches, applying the [code standards](porting.md#code-standards) to every line. Sizing, splits and single-file passes follow [sizing](planning.md#sizing); proof follows [cleanup proof](porting.md#cleanup-proof). Each pass reports its files' residue from `tools/code-standards-inventory.py`.

   Order, by fan-in (measured at `5af17025a3`). Delivered: the 03 remainder and its residue pass, 23's remainder (#884), 13 Map/terrain with 23's type-bearing files, except 23's `native_test_support.rs` and `native_test_support/movement.rs` (#973), and 09.
   - (c) 08, 07, 06, 10, 04, 05: all finished. Workset 05 closed with #1113 (merge 131, #1060).
   - (d) The rest by fan-in ([sizing](planning.md#sizing)), the files outside a workset that reference it. Counted at merge 131 (`.local/stocktake-131/11-fanin-output.txt`): 16 at 106, 21 at 83, 15 at 55, 18 at 49, 17 at 41, 12 at 33, 14 at 32, 11 at 28 and 19 at 2, with F last of all at 284 referencing files, since closure takes it. The order of merge 119 holds but for 11, which fell from 38 to 28 as its first part merged. A finished caller is edited whenever its callee's workset passes, so it ranks no workset over another; the callers the order spares are the unfinished ones (steering 39). The order ranks what a free slot takes first, and a workset lower in it starts when the worksets above it wait on a merge: on 2026-12-08, with the user's session-only lift of the implementer limit, root opened 11 (#1107), 18 (#1108), 14 (#1109) and 17 (#1120) beside 15, 16 and 21, each as a chain of its own. #1109's `landscape_cmd.rs` went ahead of the three passes it is cheapest after, because the seven call sites they share are edited twice in either order ([count](https://github.com/fetch-laboratories/openttd-rust/issues/1109#issuecomment-7516088875)). Under the standing two slots, the chains continue in this order: 16 with 15 (the NewGRF chain, [#1064](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7173604267)), 21, 18, 17, then 12 after 11's `road_cmd.rs`, 14 and 19. Root counts again at the merge-143 stocktake.

   The unfinished files over 1,500 lines, each with a single-file pass, are `objects.rs` (2,774, planned in #1108), `road_cmd.rs` (2,600, #1121 in progress), `newgrf_vehicle.rs` (2,208), `newgrf_loading.rs` (1,848), `tunnelbridge_cmd.rs` (1,656), `landscape_generation.rs` (1,571) and `services.rs` (1,669, with F); `test_tables.rs` is in no workset. A single-file pass goes ahead of its workset's pass where that pass waits on another chain and the file does not ([sizing](planning.md#sizing), changed on 2026-12-08 for `objects.rs`). #734 reports progress in lines finished as well as files.
4. **#736 test evidence.** No transfer remains. The aircraft range probe stays native under #656: #950 projected 10 to 13 changed lines for each net C++ line, above every delivered transfer, and the user approved closing it ([reason](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6860491029)). The classification table in #736's body names each remaining file's owner or boundary, as of 2026-11-14; that closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)).

   What stays native: `tools/migration/aircraft-range.cpp` with `finite_range_probe` (#656 retires it), the Catch2 files that delete whole (#931 closed, since its recipes outweighed the C++ it deleted), `src/tests/train.cpp` (its PBS and reservation cases retire with #725, its speed case with #656), and the ScriptList sections of `tools/migration/script-list-comparison.cpp`, which retire with that file when the script API reader takes the `ScriptList` adapter classes. The console fixtures and Catch2 files that reach live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers. The 33 files and 3,909 lines of retained boundary evidence leave with their boundaries.
5. **#734 closure**, after the last workset pass: private wrapper fields, generator support, and removal of the raw adapters and aliases. At merge 131, 56 unfinished Rust files (14,508 lines) are in no workset, most of them test modules that passes moved out of their files; `.local/stocktake-131/4-worksets.txt` lists them. `engine_loading/tests/mappings.rs` joins workset 17 (#1120). Each joins one before closure, the type files with F ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6767381933)). The end state and later stocktakes and steering measure with `tools/code-standards-inventory.py`. The closure residue sweep takes the recorded residue lists ([steering 34's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6789587702), [steering 35's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6834079997), [steering 36's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6847188216), [steering 37's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7119259564), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409) and [steering 41's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774)) unless a later pass touches the file; its macro sites are #892's, and the three YAPF search-loop copies are #971's and stay. #892 rides remaining file passes, then that sweep and closure; no unrecorded production assertion macro site remains at closure, measured as #892 specifies.

   #734 also owns the `unwrap`/`expect` and release-overflow fidelity gaps recorded in #156: remaining file passes handle their selected files, and closure handles recorded residue in already-finished files. Compare each with the original's preconditions and observable failure behaviour; an occurrence alone is not a defect. This ownership does not expand #892's macro scope or add a census, lint rule or gate.
6. **#893 cleanup-exit evidence**, after closure and before the first phase-3 reader dispatch: run the coverage measurement, seeded-fault pilot and all-member deep check. Pause implementers for the two host measurements. Read the report and handle findings under [deep checks](deep-checks.md#policy) before dispatch. Phase-3 planning follows its normal trigger and does not wait for these results.

## After cleanup

Readers first, in this order, re-estimated by fork C++ when selected:

| Rank | Owner | Issue estimate | Notes |
| ---: | --- | ---: | --- |
| 1 | #669 afterload/legacy | 1,800 to 2,600 | Conditional rank: re-check all-pool writes against boundary falls or holds before selection; pool records remain C++-owned until phase 2, so this owner may need to follow storage |
| 2 | #730 network core/discovery/resource | 700 to 1,100 | Resume from closed draft #731's branch |
| 3 | #669 GRF configuration/common publication/actions | 500 to 800 | Remaining SpriteGroupPool lifetime |
| 4 | #573 continuation | 350 to 550 | Codec, corrupt input, LoadCheck and wrappers; pool chunks move with their pool |
| 5 | #668 coordinator/STUN/TURN | 400 to 600 | |
| 6 | #669 admin, then script discovery/configuration | 350 to 550; 500 to 800 | Admin includes its socket pool policy |

Then storage, each pool with its save/load chunks, redone from current base with each closed draft's branch as reference (the branches are kept on origin, and each PR records its head and state): #656/#598/#599 vehicle (#714), #634 station/road-stop/cargo (#700), #638/#498 small pools (#723), #635 town/industry/subsidy (#704), #637/#497 remaining engine pools, #717 attachment, #725 YAPF with #971's shared search loop ([moved out of cleanup](https://github.com/fetch-laboratories/openttd-rust/issues/971#issuecomment-6860497422)), #906 orders, #907 companies and groups, then the map (#565's remainder). #716 tracks the all-pools closure. Each pool brief follows the [reader and pool placement](design/reader-pool-placement.md) design.

## Trackers and exclusions

- #156 (coverage gaps, whose lists are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043), #275 (speed), #724 and #710 (host) stay open trackers. #710 holds [steering 39's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7158594687), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7187324041) and [steering 41's host measurements](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7213331947) (0 lost wakes and 0 approval prompts in merges 115 to 120).
- #1058 owns `CargoSpec::array`, its defaults and its publication in phase 2, queued with the smaller records of #638 and #498; workset 04's growth record for the `CargoSpec` member slots names it.
- #500 closes with #734's closure. #168 and #199 are closed: #565, #717 and #734 own what remained.
- #693: #1015's work traced the `network-protocol-loopback` stalls to a thread race in the original's `TCPConnecter`, which can stay in `Resolving` for ever when its resolver finishes first (#1016, a `deferred-improvement`: neither build changes). The harness bounds its waits and retries a session once on that signature while the candidate's copy of the file is identical to the pinned original's, counting each retry in the run's report; stocktakes read the rate there. The `content-protocol` evidence misses stay open on #693: that scenario runs without network debug output, so its logs cannot show the race. The allowance ends when #730 ports the connecter.
- #503's coverage continuation runs last.
- #1067 tracks the [fathom](skills/fathom/SKILL.md) cases, one checklist line for each, costliest first. Closed at steering 41: #1070 (cold builds / table headers) and #1091 (a slot in trouble). Open: **#1073** (settleable pre-review findings, restarted by steering 41 with a fathom agent), **#1103** (preflight failure rate and 268 s Python step, opened and started by steering 41), **#1104** (run-time-compiled scenario probes failing `native`, opened not started), **#1090** (reviews of where `unsafe` sits, holds strongly across 6 of 10 passes) and **#1072** (`native` freeze-step failures and `ready-wait`, holds across 18 of 20 PRs). Steering reads each landed fix's number and closes its case or sends it back. Fixes landed since steering 41: #1105 (merge 121, for #1073), #1106 (merge 122, for #1103) and #1116 (merge 126, for #1104, whose fathom root started on 2026-12-08); none is read yet.
- #939 lists rules that a script, hook or lint could hold instead of a doc. A candidate joins a [tools batch](planning.md#selection) when its rule was broken in the window just ended, with the count; [steering 41's counts](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7213329612) for merges 111 to 120 plus #1102 are the latest (Steering 40's top remaining item, bare `simulate` with no scenario, moved into #1100). [Root's count of 2026-12-08](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7516377609), the waits that cannot end on a conflicted PR, is #1125's first item.
- #1077 (the C++ free functions that no code calls): its baseline is empty since #1084 deleted the last ten rows. It stays open for [one function the gate passed](https://github.com/fetch-laboratories/openttd-rust/issues/1077#issuecomment-7187265117).
- #1032 (the economy date as a type through `delete_stale_links`) rides #1101's part 2 (the linkgraph files: `linkgraph/live.rs`, `linkgraph.rs`, `linkgraph/job.rs`), per [root's split ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1101#issuecomment-7208053608).
- #940 holds the docs cleanup's follow-ups. Root's rulings are recorded there: a worktree is protected only by its whole folder name, and a deep run ends with its session. Its small fixes ride a tools batch where they share its files.
- **#1124 is a question for the user, open:** which model or provider reviews PRs while Codex is at its usage limit until 2026-12-10 07:56 ([ADR 0011](adr/0011-model-and-effort-per-role.md) is the user's). Root's recommendation is the same model through the host's other provider that lists it. Until it is answered no review starts, implementers stop at the point of review and root dispatches no further pass.
- #1117 (GitHub blocks `pull_request_target` on public repositories) is closed by #1119: `ci-invalidate.yml` runs on `workflow_run` from a PR's Quick run and on a dispatch that takes a PR number. Not yet seen: the `workflow_run` trigger marking a head on an ordinary push with no dispatch; root reads it on the first PR opened after merge 131.
- #860 lists the development-process changes the user approved: the merge queue ([ADR 0019](adr/0019-merge-queue.md)), the per-merge builds ([ADR 0018](adr/0018-builds-before-every-merge.md)), CI scenario comparison ([ADR 0020](adr/0020-scenario-comparisons-on-ci.md)), direct reviewer and implementer messages, and the wind-down-only checkpoint ([ADR 0026](adr/0026-roadmap-commit-timing.md)).
- #896 (paid CI minutes): #1094 and #1095 merged the changes the user approved on 2026-11-26, and `CI_QUEUE_SAVES_CACHES` is `true`; [root's reading of merges 115 to 119](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7207548059) and [steering 41's Blacksmith spend measurement](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7213331262) (`$1.460` → `$0.707` per merge, merge 120 cache hit verified) confirm the reduction. The simulation shards are on Blacksmith; which jobs run on paid runners is the user's decision ([ADR 0009](adr/0009-paid-runner-assignment.md)).

Excluded, with exclusion return conditions last read by steering 40 at merge 110 and current issue placement read by steering 41 at merge 120 (`70 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`); near-full reproduction and fork release-source publication triggers are not met:
- #12, #26, #41, #67, #71 and #83 are behavior improvements deferred until near-full reproduction under #513's original-default setting policy. #513 needs implementation when the first such improvement is accepted.
- #650 (offline vendoring of crates.io dependencies) is a `deferred-improvement`, reconsidered after near-full reproduction or when the fork publishes release source packages.

## Latest steering actions

Steering 41 is the latest, at merge 120 (`4f3f8f1620`). It timed every minute of the 8 implementer slots in root's 8.12-hour session (`84ea9335`, merges 115 to 120 plus #1102 and #1060 part 3), verified all 143 findings across 33 valid review reports (merges 111 to 120 plus #1102), audited all 12 unreviewed post-recheck commits, audited root's 27 turns, merge-119 stocktake and 7 plans, and compared #1084 and #1099 line by line against the pinned original. Its findings are in the message of the steering 41 commit on `rust-migration`. Earlier standing actions from steering 40 now live in their owning docs ([root-workflow](root-workflow.md#cadences) now holds verbatim `issues.py` output, honest exclusion claims and checking #939 at stocktakes; [team](team.md#spawning) gives planners the same non-doc-repeating `Facts` clause as implementers).

- **Cases** (#1067). Two closed on their numbers; two held and stay open; two fathom agents launched on `claude-opus-5-5` high ([ADR 0053](adr/0053-a-fathom-takes-no-slot.md)); one new case opened not started. Root puts none of the open cases in a tools batch and makes no rule for them.
  - **Closed:** **#1070** (cold builds / table headers: `--reach` 21, 14, 18, 11 of 574 at merge 119 against fail `> 50`; 6-merge median 204.5; build share 15.2% → 8.1%) and **#1091** (slot in trouble: 0 post-fix `VOID` reports, 0 unapproved `Past the limits` on 9 merged PRs + #1102, 0 user-found stalls).
  - **Started now:** **#1073** (settleable pre-review findings, restarted: `FIX` = 31.1% of slot time, 85.3% file-pass serious/medium settleable, K1 repeated resolution 4 → 17 rows driving both post-recheck scoped cycles) and **#1103** (local preflight: 17.4% of slot time at 2 slots, 40% failure rate burning 92.3 of 217.0 job-minutes while 36 s Rust failures wait 251–571 s, Python step at 268.4 s).
  - **Opened, not started:** **#1104** (run-time-compiled scenario probes such as `aircraft-range.cpp` failing `native` after passing preflight — 3rd recurrence on #1102 after #1035 and #1087).
  - **Holding, stay open:** **#1090** (3 post-recheck scoped reviews on 6 merged passes, max 2; 0 original-precondition `unsafe` findings; 4 passes left in 10-PR bar) and **#1072** (0 freeze-step failures on 18 PRs, 2 left; `ready-wait` passed at 2 of 10 / 2 of 20; adapter step 229.6 s < 240 s).
- **Tools batch #1100 updated** with four proven items needing no diagnosis: `migration.py simulate` bare-run guard (#939, 68 min on #1084), stopping `tools/cleanup_contract.py:173` from auto-deleting other merged PRs' cleanup-record files into file passes (#1099 +5,313 lines), aligning `ci-build.yml:255` 32-bit Clippy flags with `migration.py` (#1098, sharing #1100's bootstrap Full), and `review_start.py` refusing `records` before `recheck` posts (#1096).
- **Work order & plans settled:** #1064 part 4b (7 industry carriers, ~2,000 lines) goes directly after part 4a and before #1062 parts 2 to 4 ([#1064](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7213332719)); all 6 findings of part 4a's second plan review are verified true and must be applied and checked against `#1102`'s base before dispatch. Root's stale `get_asserted` directive on #1060 part 3 is retired (`fleet.rs:1460` already holds it in merge 120).
- **Recorded elsewhere:** #1084 and #1099 closure residue on [#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774), P2000 `steady_clock` bimodal jitter on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372), Blacksmith spend (`$0.707/merge`) on [#896](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7213331262), rule counts on [#939](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7213329612), host counts on [#710](https://github.com/fetch-laboratories/openttd-rust/issues/710#issuecomment-7213331947).

For root, on resume:
1. Start housekeeping with the routine agent and refresh #3's status comment.
2. Enqueue **#1102** immediately: its `native` run `45935847797` passed at `0bb80ebbfc` after wind-down, `Quick` `45935780444` is green, and `0bb80ebbfc` is audited sound.
3. Resume **#1060 part 3** on `t3/fleet-transactions-pending-port` (`2b4d5eed8a`) from [its status comment](https://github.com/fetch-laboratories/openttd-rust/issues/1060#issuecomment-7209290879) — do not re-issue the obsolete `fleet.rs` `get_asserted` directive.
4. Apply the six verified blockers from [Plan Review 2](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7209311621) to **#1064 part 4a** (verifying every newly written signature, table link and fixture symbol against the repo), re-read at the base holding #1102, and dispatch 4a after #1102; plan and dispatch **part 4b** directly after 4a and before #1062 parts 2 to 4.
5. Dispatch **#1101 part 1** after #1060 part 3, plan and dispatch **#1100** within merges 120 to 131, run the platform cadence after merge 124, and take stock after merge 131.

Provisional, for steering 42 to judge:
- **The cases.** Read #1090 once 10 passes adding `unsafe_code` records merge after `4ade3941e5` (4 left); read #1072 once 20 PRs have requested `native` after #1079 (2 left); read the landed fixes' numbers for #1073 and #1103; track whether #1104 recurs again. Baseline is steering 41: of 924.4 slot-minutes, editing took 47.3%, `FIX` 31.1%, preflight 17.4%, builds 8.1%, base updates 3.5%, queue 9.9%, blocked speed 0.5%.
- **Codex reviewer truncation and `ci.py report` bypass.** On #1084, `gpt-6.2-sol` read >90% of `orders.rs` in 6.6–8.1 min with 0 compactions, but ~10k-token per-call truncation silently dropped slices (5,445 tok of `Leaves`, 84% of `order_base.h`) while both reviewers still listed them on "Bodies compared"; 10 of 33 Codex reviewers bypassed `ci.py report` via MCP `pull_request_respond`; and 2 findings (`1084-R1-5`, `1097-R2-1`) were verified false. Watch whether truncation or false findings cause regressions on large passes.
- **Per-pass speed recounts (ADR 0054).** #1099 did not recount P2016 after 6 review-fix commits edited per-tick-reachable `fleet/pending.rs::drain` and other P2016 paths; watch compliance on passes whose fixes touch measured hot paths.
- **Reviews of a conflicted base update.** Still 5 of 10 (0 occurred in merges 111 to 120). At 10 with none, the rule goes ([integration](workflow.md#integration)).
- **Ports.** No phase-3 port has been reviewed under these rules; compare the first three of phase 3 line by line with the original ([steer](skills/steer/SKILL.md)).
- **The implementer limit, effort and paid runners** remain the user's ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md), [ADR 0011](adr/0011-model-and-effort-per-role.md), [ADR 0009](adr/0009-paid-runner-assignment.md)); all three held cleanly in merges 115 to 120.

## Ready queue

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit. For root's session from 2026-12-08 06:10Z the user lifted it ("there is no worker limit. number of workers is dictated by system load", "for this session. not permanent"), and each workset below ran as a chain of its own. From the next session two slots hold again: the open PRs come first, then the chains in the [work order](#cleanup-work-order)'s order. A pass planned on an open PR's head is dispatched when that PR merges. Residue that passes left in files they did not finish is on #734, one comment for each pass since [merges 66 to 75](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6976329602), [steering 40's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409) and [steering 41's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774); two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

In flight at merge 136 (`0298298128`); since merge 131, #1114 (132), #1129 (133, the tools batch #1125), #1121 (134, closing #1107), #1122 (135) and #1123 (136) merged, and #1128 closed unmerged with #1127 ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1127#issuecomment-7531939666)):

- **Objects chain:** **#1131** (#1108's `objects.rs`), in review. The animated-tile files follow #1062's part 3.
- **Engines chain:** **#1130** (#1120's part 1: `engine/access.rs`, `engine/records.rs`, `engine/bindings.rs`, `engine_capabilities.rs`), queued. Part 3 goes after #1064's part 4b and not beside a pass that edits `newgrf_loading.rs`, `newgrf_act3/loading.rs` or `newgrf_vehicle.rs` ([answer](https://github.com/fetch-laboratories/openttd-rust/issues/1120#issuecomment-7514899401)).
- **Clocks chain:** **#1133** (#1101's part 2, the linkgraph files; carries and closes #1032), reviewed. Part 3 settles the form of the job's `join_date` ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/1101#issuecomment-7514367864)); part 4 (the command files) is free of #1060 now.
- **NewGRF chain:** **#1136** (#1062's part 2a, `newgrf_station.rs`), draft. The plan makes workset 16 five PRs: 2a, 2b (`newgrf_airport.rs`), 3 (after #1131) and 4 (`newgrf_vehicle.rs`, 2,208 lines); 2b and 4 edit `newgrf_vehicle.rs` and do not run beside #1120's part 3. They move the 26 `GRFFile` member slots of three finished definition files to the handle ([root's second answers](https://github.com/fetch-laboratories/openttd-rust/issues/1062#issuecomment-7154092829)). #1064's parts 5 to 7 follow them.
- **Water/bridge chain:** **#1132's part 1** (the six header modules), stopped half written for host load, uncommitted in its worktree ([status](https://github.com/fetch-laboratories/openttd-rust/issues/1132#issuecomment-7533025199)); resumed first when an agent finishes. Part 2 (`water.rs` with `water_cmd.rs`) and part 3 (`tunnelbridge_cmd.rs`, after #1131) are planned at part 1's head. Workset 19 (Scripts) follows 11 and 12.
- **Fathom:** **#1135**, the fix for case #1134 (the cadence's macOS Debug job gets no hosted runner).

Waiting on a merge or a plan:

1. **#1109's part 3** (`landscape_generation.rs`): the plan is drafted as a [comment](https://github.com/fetch-laboratories/openttd-rust/issues/1109#issuecomment-7533066526) with [root's answers](https://github.com/fetch-laboratories/openttd-rust/issues/1109#issuecomment-7533104067); its planner, stopped for host load, still moves it into the body and has it reviewed. It ports the sea set on Linux's order, and **#1137** asks the user which platform's order is the specification. Part 4 (`genworld.rs`) follows #1101's parts 3 and 5.
2. **#1120's parts 2 and 3**, after #1130.
3. **#1101's part 3**, after #1133.

The tools batch for merges 132 to 143 has merged; a second tools PR in the interval needs a defect that fails other PRs' runs or pushes ([selection](planning.md#selection)).

Root plans the next entry when a dispatch leaves a chain without one ([team](team.md#ready-queue-and-pipelining)).

The train passes take their sites of #999 (order destination reads at the original's observation point). #998 is the work order for one host-buildable crate below `openttd-kernels`, which removes the copies of three kernels ports that `openttd-strgen` keeps under [root's ruling](https://github.com/fetch-laboratories/openttd-rust/pull/995#issuecomment-6975789181); no second build-time consumer has appeared and it removes no fork C++, so it stays behind the passes, selected no later than strgen's port in phase 4. #997 (the native assertion service reports neither the Rust site nor its predicate) is on #892's checklist and rides the closure residue sweep.

Full phase-3 planning remains untriggered: worksets 12, 19 and F, the later parts of 15, 16, 17, 18 and 21, and the 56 files in no workset have no dispatched entry yet.

## Resume checkpoint

Paused at the user's request, 2026-12-09 about 02:25Z.

Root sent each child its stop and wrote this section from GitHub without waiting for their reports. Base is merge 144 (`c377831bde`). At the pause its `Migration baseline validation` had passed and its push Quick and `CI - Build` were still running; merges 143 and 142 are green. The merge queue is empty, no merge stop is in force and no rollback happened. Where GitHub is newer than this section, GitHub is right.

| Item | Head | Next action | Running jobs or CI at the pause |
| --- | --- | --- | --- |
| #1142 (#1101's part 3: `linkgraph_schedule.rs`, `history.rs`, `openttd.rs`), `/root/clocks-1101-3` | `47139d28d1`, draft | Preflight passed 17 of 17 at `46308a73c2`; the head is a base merge over #1136 and #1140 that resolved one spelling line in `session.rs`, with `cargo check` passing and no preflight. Run preflight at the head and push, request `native` and mark ready, start both reviewers (they cover the conflict resolution), then take the base and head counts | None. Quick skipped at the draft head |
| #1143 (#1132's part 2: `water.rs` with `water_cmd.rs`), `/root/water-1132-2` | `7fec201ca5`, draft checkpoint | The Rust side is written, `cargo build` is clean and `cargo test -p openttd-kernels` passes; the C++ is unbuilt. Build it, then the inventory, cleanup records, orphan check, `finished-files.txt` and preflight; update the base onto #1140, which edits `src/landscape.cpp`; then `native`, ready, both reviewers and the `generate-tgp-256-1` count. Part 3 (`tunnelbridge_cmd.rs`, planned in #1132's body) is dispatched beside it and merges after it | None |
| #1144 (#1120's part 2: `engine.rs`), `/root/engines-1120-2` | `296c32a7b5`, draft checkpoint | Mid-pass: `engine.rs` is rewritten and the five tests are written, checked only by `cargo check` before the test file was finished. Its `cargo test ... engine::tests` had run over eight minutes when it was stopped: first run each test alone with a timeout to find whether one hangs. Then the C++ build (one line fixed since its only, failed, build), the steps of the PR's status comment, preflight, `native`, ready and both reviewers | None |

Not started, and root's next actions after them:
- The profile of the merged tip and the rest of the stocktake that the pause cut short ([where the fork stands](#where-the-fork-stands)): fan-in, unmerged branches, #939's counts and the tools batch for merges 144 to 155. Root stopped the merge-143 profile about fifteen minutes in; `.local/worktrees/root-profile-merge143` holds only its unfinished build.
- The platform cadence after merge 144: first `python3 tools/ci.py cadence`, which at the pause read the merge-139 cadence `unbuilt` (macOS Release, no hosted runner) and the merge-134 cadence `passed`.
- #1132's part 3 beside #1143, then a planner for #1062's part 2b (`newgrf_airport.rs`); #1109's part 4 waits on #1101's parts 3 and 5. The [ready queue](#ready-queue) section is as root left it at merge 136 and names #1137 as open: the user answered it ([ADR 0055](adr/0055-linux-order-where-the-original-differs-by-platform.md)), and #1131, #1133, #1136, #1139 and #1140 have merged since.

Root's rulings of the session are on their issues and PRs: the tram count on #1121, #1127's closing ruling, the answers on #1125, #1132 and #1109's part 3, and the workflow reviews and bootstrap Fulls of #1110, #1119 and #1135.

Agent: /root | Model: claude-fable-5-2 | Reasoning effort: high

The implementer limit is two ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)), and the [role table](team.md#roles-and-models) gives each role's model and effort.

`CI_MACOS_HEAVY` is unset, `CI_ON_DEMAND` is `true` and `CI_QUEUE_SAVES_CACHES` is `true`. The hooks of #927 are installed in the shared clone (`python3 tools/git_hooks.py install`).

Flakes and limits carried forward:

- #693: the `network-protocol-loopback` stalls are the original's `TCPConnecter` race (#1016); the harness retries a session once on that signature and counts the retry in the run's report. The `content-protocol` evidence misses are still unexplained. Keep `.local/retained-network-693` and the linked artifacts.
- The profile driver exits 1 on its anchor identity guard until a quiet pass re-anchors (#275), and deletes `candidate-runtime/` after every run. A system library upgrade is enough to trip it: `libssh-4`'s on 2026-11-24 did, one day after #1024's pass ([speed](#speed)).
- A branch that forked before merge 83 runs the old apt action in a requested run and can still lose a job to GitHub's stalling mirror: rerun it.
- A child's last report can fail to reach root (#710): the last of the session of 2026-11-24 did. A `gpt-6.2-sol` reviewer can stop on a host approval prompt that only the user can answer, under a full-access runtime; its parent sees only silence (#710).
- An implementer started at medium effort signs `Reasoning effort: high`: the host does not report the effort to a child, so root's spawn message names the model and effort to sign.
- A GitHub API error in one annotation check fails the three checks after it and the queue run with them (#1100); until that batch merges, queue such a removal again once with `enqueue --retry`.
- P2000 Callgrind counts carry bimodal `±0.45%` wall-clock load noise (`VideoDriver_Null::MainLoop` → `UpdateWindows()` reading `steady_clock`, [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7213330372)); compare a pass's base and head counts taken under similar load on one day.
- The push hook refuses a push to `rust-migration` while the merge queue holds an entry (#1088).
- Metric scope completeness stays with #736's end-state inventory. No later phase is selected.

Retained state for housekeeping:

- `python3 tools/housekeeping.py --apply` ran at the session's start, with the platform cadences at merges 114 and 119, and after wind-down; `/` has 3.3T free.
- Keep the three open PRs' checkouts: `t3-7a1de3af-9c76db6e394b6193` (#1142), `t3-534eac2f-a17a7077c43e7818` (#1143) and `t3-4ce45932-dcb41e1c8e2d7554` (#1144). The merged PRs' checkouts and the pushed review and plan checkouts go with housekeeping.
- A name below protects a worktree only when it is the whole folder name ([housekeeping](root-workflow.md#housekeeping)). The `t3-` names of eight hex digits in this list are whole folder names from an earlier host version.
- Keep the locked merge-131 profile checkout `.local/worktrees/root-profile-merge131` until the next profile is recorded; it is the one the [speed](#speed) table and #275's notes read. `.local/worktrees/root-profile-merge119` is free to go now that #1127 is closed. `.local/worktrees/root-profile-merge143` holds only a stopped build: root removes it or reuses it for the profile at resume. Preserve all current speed, deep and evidence anchors; the speed anchors live in the main checkout's `.local/speed-pass`, and `20261123-hardware-f80cbaf` there is the pass the current anchors come from. `.local/stocktake-143/` holds the merge-143 stocktake's counts until the merge-155 stocktake, with `.local/stocktake-131/` beside it for the helper scripts it reused. Keep `.local/steering-41/` (steering 41's audits, cited by #1072, #1073, #1090, #1103, #1104), `.local/steering-40/` (cited by #1090), `.local/steering-39/` (cited by #1072, #1073) and `.local/steering-38/` (the findings-table definitions they use) until those cases close.
- Keep `t3-f6bd08df`: three unpushed docs commits from 2026-11-10. Keep `t3-f4cf7a0b` (one unique unpushed commit, `125ea2440a`).
- The rest is carried forward as preservation guidance from earlier checkpoints; steering 38 found each dirty tree it names still dirty and did not check the others.
  - Keep the planning checkout `t3-20fec9ce` with its private plan, and origin `preserve/housekeeping-foundation-6ab9c20e5d`. Preserve every checkout with uncommitted or unpushed work.
  - Keep `.local/worktrees/root-profile-125`, `.local/worktrees/root-profile-119` and `.local/worktrees/root-profile-113` with accepted reports, raw Callgrind and frozen runtimes. Keep `t3-a490295e` (profile 131, clean `305ac20c28`) with its HDD `.local` outputs. Profile 119 measures clean `4d3a1d1d41`, not integration 120.
  - Keep main `.local/integration-records/`, `.local/speed-pass/` anchors, frozen runtimes and the retained simulation evidence.
  - Leave dirty or staged trees untouched: `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc` and `t3-e130d5a3`.
  - Keep protected `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Do not push stale root-docs guidance over current main. Keep the pinned original unchanged.
