# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

Stocktake at merge 155 (`6ac1401d4e`, #1156), taken 2026-12-09 about 21:50Z in `.local/stocktake-155/`. The interval from merge 143 to merge 155 was 15 running hours ([who decides](../AGENTS.md#who-decides)): one hour before the pause and 14 in root's session from 09:34Z, which merged 145 to 155. The next stocktake follows merge 167. The [speed](#speed) section holds the stocktake's profile of merge 155: all saves equal, every scenario below its anchor, no projection risen. The platform cadences after merges 144 and 149 built and passed on Linux, Windows and the 32-bit Rust tests; GitHub's macOS arm64 runners took neither macOS job, so neither cadence is a merge stop, although `ci.py cadence` reads both as `red` where a runnerless job carries no annotation ([#1134](https://github.com/fetch-laboratories/openttd-rust/issues/1134#issuecomment-7557240607)). The cadence after merge 154 is run 48416580475.

- **#734 has 248 of 316 workset files finished and 25,981 lines left** (from 39,227 at merge 143). In merges 144 to 155 the lines left fell by 13,246: 883 a running hour, against 944 over the interval before. At 883 an hour the lines left are about 29 running hours of passes, before the 57 unfinished files in no workset (15,599 lines, from 56 and 14,605: passes split test modules out of the files they finish), closure and #893. Worksets 01 to 13, 17, 20, 22 and 23 are finished: 12 closed with #1132 (#1150, merge 152) and 17 with #1120 (#1155, merge 153). Unfinished: 14 (770 lines in 1 file, `genworld.rs`), 15 (4,868 in 7), 16 (3,334 in 2), 18 (792 in 2), 19 (3,029 in 6), 21 (1,938 in 2) and F (11,250 in 48).
- **Fork C++ is at 266,236 lines** (266,863 at merge 143): 627 fewer, 42 a running hour, against 32 in each of the two intervals before. Original C++ retired is 63,626 lines, 22.38% (simulation 42,134 of 61,148, 68.90%). The boundary has 2,274 callback slots (113 fewer) and 1,486 textual exports (17 more, each with a growth record naming the owner that retires it). Tracked tools C++ rose by 26 lines to 14,522. #735 is at 52 functions over seven parameters (from 60), #892 has 47 run-time assertion macro sites in 22 files (from 58 in 27), and the rebound-callee baseline fell from 143 to 115 and orphan-export from 13 to 12.
- **This session's limits, the user's and for this session only:** up to four implementers from about 18:00Z ([ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two stands, and [team](team.md#slots)'s five agents on this host), and planners on `claude-opus-5-5` at high effort from about 18:00Z to 20:05Z while Fable's usage ran low ([ADR 0011](adr/0011-model-and-effort-per-role.md) and the role table unchanged). The user also ruled that the Codex review allowance will not run out, and root no longer reads it before a dispatch (#1147, `42028dc48d`).
- **Found in how the fork is run, this interval:** `ci.py cadence` reads a cancelled macOS job with no runner and no annotation as `red` (2 cadences, each a root judgment, on #1134); a routine agent's background wait ended without resuming it, so its cadence report never came (1); a fresh implementer resuming a paused PR cannot take over the earlier agent's status comment with `ci.py comment` (2 PRs); a plan left a #734 residue record its pass owned to closure, which a review found and [root ruled](https://github.com/fetch-laboratories/openttd-rust/pull/1148#issuecomment-7553578914) back into the pass (1); review fixes without `Found-by: review` (#1143, #1144). Three passes (#1148, #1151, #1153) attributed P2016 rises of 0.1% to 0.27% to redraw marking that follows wall-clock time ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)). The tools batch for merges 156 to 167 is picked from these and the #939 counts for merges 144 to 155.
- No rollback has happened since merge 32. Full phase-3 planning is not triggered: F, the later parts of 15, 16, 18, 19 and 21, #1109's part 4 and the 57 files in no workset have no dispatched entry yet. Near-full reproduction is not met. `python3 docs/skills/steer/issues.py` ended `74 open: 1 unplaced, 1 excluded, 0 roadmap exclusions without an issue` before this commit; the unplaced issue, #1152 (workset 19), is placed below. Root did not read the excluded line's issues, so their return conditions are not re-checked here.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 3).

| Measured quantity | Merge 143 | Merge 155 | Change per running hour (m144–155, 15 h) |
| --- | ---: | ---: | ---: |
| Original C++ remaining | 220,894 | 220,729 | −11 |
| Fork source glue, including generated records | 27,278 | 26,894 | −26 |
| Compiled source and generated records C++ | 248,172 | 247,623 | −37 |
| Tracked tools C++ evidence | 14,496 | 14,522 | +2 |
| ABI-generated non-record C++ evidence | 4,195 | 4,091 | −7 |
| Measured fork C++ series | 266,863 | 266,236 | −42 |
| Original C++ retired, of 284,355 | 63,461 (22.32%) | 63,626 (22.38%) | +11 |
| Simulation C++ retired, of 61,148 | 42,076 (68.81%) | 42,134 (68.90%) | +4 |
| Historical regex exports / callback slots | 1,469 / 2,387 | 1,486 / 2,274 | +1.1 / −7.5 |
| Shared-accessor / rebound-callee / orphan-export baseline rows | 16 / 143 / 13 | 16 / 115 / 12 | |
| Exports held only by uncalled members (baseline only shrinks) | 19 | 19 | |
| Uncalled C++ free functions in #1077's baseline | 0 | 0 | |
| Embedded C++ outside the census: oracle recipes | 302 | 341 | |
| Rust / tooling code lines | 225,907 / 86,738 | 236,763 / 87,696 | +724 / +64 |

| Source area / phase relationship (merge 155) | Original | Retired | Remaining | Fork glue |
| --- | ---: | ---: | ---: | ---: |
| Simulation logic (phase 1) | 47,424 | 38,336 | 9,088 | 3,702 |
| Simulation storage (phase 2) | 13,724 | 3,798 | 9,926 | 1,326 |
| NewGRF, save/load, script API and network (phase 3) | 51,794 | 13,113 | 38,681 | 3,222 |
| Support, graphics and viewport (phase 4) | 32,602 | 1,184 | 31,418 | 536 |
| GUI and platform (phase 5) | 64,120 | 430 | 63,690 | 472 |
| Vendored (phase 6) | 55,148 | 2,317 | 52,831 | 0 |
| Data tables | 17,295 | 4,391 | 12,904 | 14 |
| Upstream tests and fork test glue | 2,248 | 57 | 2,191 | 4,732 |
| Boundary layer | 0 | 0 | 0 | 12,890 |

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. This interval's passes added to #1041 the script host paths no scenario reaches (#1156) and the vehicle handler properties no scenario GRF sets (#1155), and to #1042 the build-above branches of bridges over water, road, station and object tiles (#1150), the water flood events and wide airports (#1143) and the Action 4 airport-tile name store (#1148). #1005's three order cases moved to #634's station port ([ruling](https://github.com/fetch-laboratories/openttd-rust/pull/1148#issuecomment-7553578914)). No retained profile loads a NewGRF, so the sprite-group evaluator's own cost is unmeasured. #503 deep checks remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`, given as "tree; in finished files". Their "in finished files" parts rise as files finish and are mostly rows a reviewer would dismiss, such as export parameters and raw adapters. Root adds the next column at its stocktake ([selection](planning.md#selection)); merge 143's column holds the tree counts its stocktake took.

| Stream | Inventory | Merge 131 | Merge 143 | Merge 155 |
| --- | --- | ---: | ---: | ---: |
| #734 | Workset files with a finished pass | 208 of 316 | 230 of 316 | 248 of 316 |
| #734 | Workset lines in finished files | 183,934 | 204,345 | 223,713 |
| #734 | Lines left in unfinished workset files | 51,497 | 39,227 | 25,981 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 1,022; 259 | 781 | 585; 274 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 1,104; 436 | 898 | 689; 484 |
| #734 | Transparent wrapper types / named constants | 418 / 4,289; 172 / 2,090 | 420 / 4,305 | 435 / 4,289; 202 / 2,292 |
| #734 | Literal sites standing for a named value | 0; 0 | 0 | 0; 0 |
| #734 | #892's production assertion macro sites at run time (`debug_assert*!` / `assert*!` / `unreachable!`), with compile-time `assert!` beside them | 80 in 34 files (3 / 30 / 47); 37 in 16 (0 / 14 / 23). Compile-time 18; 17 | 58 in 27 files (0 / 21 / 37). Compile-time 18 | 47 in 22 files (0 / 19 / 28); 36 in 16 (0 / 14 / 22). Compile-time 22; 22 |
| #735 | Functions over seven parameters | 84 (57 FFI, 11 helpers, 16 commands); 34 in finished files (33, 1, 0) | 60 (50, 8, 2) | 52 (47, 5, 0); 43 in finished files (42, 1, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 28 / 6 | 28 / 4 | 28 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,429 / 4,714 | 14,496 / 4,748 | 14,522 / 4,732 |
| #738 | Rule corpus lines | 5,477 | 5,509 | 5,510 |
| None | Ruff rows | 282 | 282 | 282 |

The workset count is one command since #1065 (`docs/worksets.md`): 316 entries, none without a file. At merge 155, 33 finished files (12,391 lines) and 57 unfinished Rust files (15,599 lines) are in no workset; `.local/stocktake-155/4-worksets.txt` lists them, and [closure](#cleanup-work-order) places them. The lines left are the measure ([selection](planning.md#selection)).

#738's corpus is 1,148 lines above its end state, 1,103 of them `docs/workflow-lessons/report.md` and `guide.md`, which another thread added on 2026-12-02 for other repositories at the user's request: they hold no rule an agent of this fork follows, and the counting command counts every Markdown file under `docs/` but the roadmap and the components. Steering decides whether the command excludes that folder; root changes neither.

Counting commands:

- **#734:** reconcile the issue workset manifest with merged complete-file pass PRs, then count current files with `wc -l`; a deleted finished entry remains in the denominator, and mechanical caller edits do not finish a file. The lines left are the `wc -l` of the workset files that `migration/finished-files.txt` does not list; their fall per running hour gives the stream's remainder. Run `python3 tools/code-standards-inventory.py [--head REV]` for the tree and with the finished paths for that subset; its `Assertion macros` line gives #892's sites, run-time and compile-time apart. The scripts of the merge-155 count are in `.local/stocktake-155/`.
- **#735:** use the tracked long-signature inventory counter, `migration/clippy-debt.json` (`too_many_arguments` keys) and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy and Ruff rows:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `python3 tools/orphan-exports.py --report-uncalled`, `wc -l` of the three baseline files, and the debt files (keys are `sites` entries, diagnostics the sum of their list lengths). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/)') | wc -l`.

### Speed

The stocktake's profile of merge 155 (`6ac1401d4e`, `20261209T215359Z-198411`) is the latest: one run beside three implementers. All seven exit saves compared with no difference. The driver exited 1 on its anchor identity guard for every scenario, as it has since an unattended upgrade of the system's `libssh-4` on 2026-11-24 changed the digest of one linked library (#275), so these projections are computed from the report's instruction counts and the anchors by the [formula](speed.md#instruction-projections). The original's counts equal merge 145's and merge 131's. The output is retained in locked `.local/worktrees/root-profile-merge155`, with merge 145's in `.local/worktrees/root-profile-merge145` as the previous tip for attribution.

| Scenario | Original Ir | Candidate Ir (merge 155) | Change since merge 145 | Against its anchor | Candidate / original (merge 145) | Candidate / original (merge 155) | Projection (merge 155) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,266,577,837 | 2,758,270,464 | −0.25% | −1.06% | 1.2200 | 1.2169 | 1.172488x |
| Opus | 21,771,918,946 | 25,665,409,472 | −0.23% | −1.77% | 1.1816 | 1.1788 | 1.317818x |
| Grok | 20,967,883,055 | 24,614,563,591 | −0.27% | −1.78% | 1.1771 | 1.1739 | 1.335597x |
| P1996 | 3,607,247,865 | 4,385,002,658 | −0.04% | −0.90% | 1.2161 | 1.2156 | 1.319243x |
| P2000 | 6,063,087,431 | 7,239,051,699 | +0.13% | −1.29% | 1.1924 | 1.1940 | 1.401373x |
| P2016 | 11,235,059,297 | 13,468,429,589 | +0.39% | −0.99% | 1.1941 | 1.1988 | 1.343582x |
| Drawing (diagnostic) | 2,149,049,882 | 2,153,742,263 | −0.02% | −0.02% | 1.0023 | 1.0022 | 1.004577x |

Every scenario runs fewer instructions than its anchor, so every projection is its anchor's ratio, as at merge 145. None is in its band: generation is at 1.172x against 1.235x and the highest play record, P2000, at 1.401x against 1.52x. No projection rose, so [speed policy](speed.md#policy) asks for no attribution. P2016's +0.39% since merge 145 is the sum the passes measured and explained one by one (#1148 +0.26%, #1151 about +0.1%, #1153 +0.27%, less the falls of #1142 and #1156), most of it redraw marking that follows wall-clock time.

A play save's count is not a pure function of the binary. A second count of `play-padhattan-ridge-2016-manual` on the same executable came 4.2M lower (−0.031%) with the same end state, all of it in C++ redraw marking, vehicle sprite and window lookups and the allocator ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)): what is open on screen follows wall-clock time. The 0.1% to 0.4% rises in redraw marking that four passes met on P2016 in merges 132 to 143 fit it. A pass attributes such a rise to this noise and says so; whether the harness pins the clock is a tools-batch candidate counted by the attributions it costs. #1145 gives passes a count that needs no anchor; until a quiet speed pass re-anchors, the stocktake's `simulate --instructions` exits 1 after recording its counts.

## Course

- Execution order: the cleanup stage, then phase 3 readers, then phase 2 storage with each pool's save/load, then phases 4, 5 and 6 ([goal and phases](planning.md#goal-and-phases), [ADR 0003](adr/0003-work-order-cleanup-readers-storage.md)).
- Yardstick: net fork C++ removed, counting C++ under `tools/` and `src/tests` ([cost decisions](planning.md#cost-decisions), [ADR 0022](adr/0022-progress-is-net-cpp-removed.md)).
- Limits: [implementer slots](team.md#slots) and the [stocktake cadence](root-workflow.md#cadences).

## Phases

Agent: /root/navigation | Model: claude-fable-5-2 | Reasoning effort: 80 | Host: T3-Code

Phase numbers name content; the execution order sets the sequence. Phase 1 (simulation logic) exited at integration 63.

Position at merge 164 (`e9f655ffc9`), measured on 2026-12-10 while root's session still held #1166 open. Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 3): comments, blanks and preprocessor lines are excluded, and the scope is `src/` plus generated records for all platforms, not one executable. Parentheses compare the last navigation, `30a9d87d34` (merge 75, `00494f6c23`), recounted with today's tool. Areas are accounting buckets; the last column names what removes each.

| Area | Original | Retired (change) | Remaining (change) | Fork glue (change) | Compiled C++ (change) | Removed by |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Simulation logic | 47,424 | 38,340 (+325) | 9,084 (−325) | 3,643 (−1,427) | 12,727 (−1,752) | Phase 1 has exited; its residue goes with its consumers: drawing functions in phase 5, startup (`openttd.cpp`) in phase 4, facades and other bodies with their phase-2 owners |
| Simulation storage | 13,724 | 3,797 (+334) | 9,927 (−334) | 1,315 (−65) | 11,242 (−399) | Phase 2 |
| Save/load | 13,388 | 1,442 (+2) | 11,946 (−2) | 1,072 (+2) | 13,018 (0) | Phase 3, except about 4,300 lines of pool and map chunks and their compat tables, which go with phase 2 |
| Script API | 14,908 | 2,410 (+11) | 12,498 (−11) | 715 (−35) | 13,213 (−46) | Phase 3; VM and binding shims in phase 6 |
| Network | 12,713 | 3,272 (0) | 9,441 (0) | 1,075 (0) | 10,516 (0) | Phase 3 |
| NewGRF | 10,785 | 6,224 (+238) | 4,561 (−238) | 284 (−84) | 4,845 (−322) | Phase 3 |
| Support | 21,617 | 1,166 (+112) | 20,451 (−112) | 527 (−12) | 20,978 (−124) | Phase 4 |
| Graphics and viewport | 10,985 | 19 (0) | 10,966 (0) | 4 (0) | 10,970 (0) | Phase 4 |
| Data tables | 17,295 | 4,391 (+24) | 12,904 (−24) | 14 (0) | 12,918 (−24) | Each table with its last C++ consumer, in phases 2 to 5 |
| GUI | 52,179 | 422 (+7) | 51,757 (−7) | 470 (+7) | 52,227 (0) | Phase 5 |
| Platform | 11,941 | 8 (0) | 11,933 (0) | 2 (0) | 11,935 (0) | Phase 5 |
| Vendored | 55,148 | 2,317 (0) | 52,831 (0) | 0 (0) | 52,831 (0) | Phase 6 |
| Upstream tests and fork test glue | 2,248 | 57 (+43) | 2,191 (−43) | 4,739 (−118) | 6,930 (−161) | Fork tests with the pools and readers they reach ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md)). Upstream tests go with the code they test; Catch2 goes when the last C++ test leaves |
| Boundary layer | 0 | 0 (0) | 0 (0) | 12,728 (−3,191) | 12,728 (−3,191) | Each side's owner; the final exit |
| **Source total** | **284,355** | **63,865 (22.46%, +1,096)** | **220,490 (−1,096)** | **26,588 (−4,923)** | **247,078 (−6,019)** | |
| C++ under `tools/` | | | | 14,601 (+128) | 14,601 (+128) | With the pools, readers and boundaries each file reaches (#736's classification) |
| ABI-generated non-record C++ | | | | 3,998 (−1,132) | 3,998 (−1,132) | With the records and layouts it checks |
| **Fork C++ census** | | | | | **265,677 (−7,023)** | |

Inventory correction, apart from retirement: none. The recount of merge 75 gives the last navigation's published figures to the line (62,769 retired, 272,700 in the census).

Of the 18,599 evidence lines, 17,297 are candidate or shared, none is reference-only and 1,302 are unresolved, which the census counts as candidate. Outside the census are 836 raw lines of C++ in Python strings and 341 lines of oracle recipes, which compile only against the pinned original. The boundary has 1,511 exports (+44, each with a growth record) and 2,188 callback slots (−851). Rust has 239,394 code lines (+39,238) and tooling 88,487 (+11,173).

Rates are per running hour ([who decides](../AGENTS.md#who-decides)), counted between code endpoints from `git log --all --format=%at`. An hour on a boundary counts in both periods, so the periods sum to a few hours more than the totals. Every period since merge 75 ran on the [hardware](rust-migration.md#hardware) of 2026-11-23 and every period before it on the earlier one, so the comparison with the last navigation spans that change. The lines left are those of #734's workset files, from `python3 tools/code-standards-inventory.py --worksets --head REV` at each endpoint; it gives 97,906 at merge 75, where root's manifest count gave 98,024.

| Period | Running hours | Original retired | Per hour | Fork C++ census change | Per hour | Workset lines left (fall per hour) | File passes merged (per hour) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fork start to the stop before cleanup | 339 | +62,150 | 183 | −4,600 | −14 | | |
| Cleanup to merge 75 (the last navigation) | 139 | +619 | 4 | −7,055 | −51 | 97,906 | |
| To merge 89 (steering 37 before it, steering 38 after) | 24 | +119 | 5 | −2,058 | −86 | 89,923 (333) | 7 (0.29) |
| To merge 97 (steering 39) | 16 | +111 | 7 | −761 | −48 | 82,038 (493) | 6 (0.38) |
| To merge 110 (steering 40) | 22 | +203 | 9 | −1,021 | −46 | 73,029 (410) | 5 (0.23) |
| To merge 120 (steering 41) | 15 | +161 | 11 | −1,179 | −79 | 59,465 (904) | 6 (0.40) |
| To merge 131 | 15 | +31 | 2 | −402 | −27 | 51,497 (531) | 6 (0.40) |
| To merge 143 | 13 | +67 | 5 | −416 | −32 | 39,227 (944) | 9 (0.69) |
| To merge 155 | 15 | +165 | 11 | −627 | −42 | 25,981 (883) | 11 (0.73) |
| To merge 164 | 8 | +239 | 30 | −559 | −70 | 17,170 (1,101) | 8 (1.00) |
| **Since the last navigation** | **121** | **+1,096** | **9** | **−7,023** | **−58** | **−80,736 (667)** | **58 (0.48)** |
| **Cleanup stage so far** | **260** | **+1,715** | **7** | **−14,078** | **−54** | | |
| **Whole history** | **598** | **+63,865** | **107** | **−18,678** | **−31** | | |

What set the rate:
- The cleanup stage retires no original C++ by design ([ADR 0004](adr/0004-cleanup-before-porting.md)). It has run 260 of the fork's 598 running hours. Its own pace is the lines left: they fell by 181 a running hour in merges 60 to 75 and by 667 since, 883 to 1,101 in the last three intervals.
- **Review load a PR halved and stayed there.** Review reports for each game-code PR were 7.8 in merges 66 to 75 and 3.5 to 5.2 in every period since; review-fix commits were 11.8 and 3.2 to 6.2 ([ADR 0051](adr/0051-review-whole-pr.md), steering 37).
- **More of the merges are file passes.** Six of 16 in merges 60 to 75; 30 of 56 in merges 76 to 131, beside 22 tools, CI and fathom fixes and 4 shared services; 28 of 33 since merge 132.
- **Each pass carries more.** The median pass changed 1,890 lines in merges 60 to 75 and 3,840 to 9,253 since ([sizing](planning.md#sizing), steering 38). The time from a PR's opening to its merge did not fall: a median 1.9 to 5.7 hours for a pass, against 3.2.
- **The implementer limit: its effect is not settled by these counts.** [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two held to merge 122; the user lifted it for the session of 2026-12-08 (up to seven, then five agents) and to four from 18:00Z on 2026-12-09. Two comparisons each give about 40% more with it lifted, and neither is clean. On 2026-12-09 the lines left fell by 877 an hour under two (09:34Z to 18:00Z) and 1,222 under four (to 04:47Z), with passes begun under one limit merging under the other. Over merges 98 to 120 (two) they fell by 610 a running hour and over merges 132 to 164 (lifted but for eight hours) by 950, with tools fixes at 11 of 23 merges against 5 of 33. A full local preflight took a median 295 s in steering 41's window under two, 399 s on 2026-12-09 and 733 s on 2026-12-08.
- **What is left of the cleanup is twice the figure the stocktakes project from.** Beside the 17,170 lines in 60 workset files stand 15,461 lines in 56 unfinished Rust files that no workset holds: test modules that #736's transfers and the passes created (11 files, 10,253 lines) and shared-service and type modules the cleanup added. They were 12,318 lines at merge 75, and the count of such files has stayed between 56 and 60. The 32,631 lines together are about 27 running hours of passes at the pace under four implementers and 37 under two, before the closure sweep and #893.
- Ownership ports retired 183 original lines a running hour before the cleanup, at which the 220,490 lines left are about 1,200 running hours. That is not a forecast: no port has been made or reviewed under the current rules, and the GUI, platform and vendored code have no measured pace.

| Order | Stage | Size now | Exit (end state) | Status |
| ---: | --- | --- | --- | --- |
| 1 | Cleanup | #734: 256 of 316 workset files finished; 32,631 lines are left, 17,170 in 60 workset files (15: 3,022; 18: 720, in #1166; 19: 2,000; F: 11,428) and 15,461 in 56 files outside every workset. #735: 52 long functions at merge 155. #736: 14,601 counted tools C++ lines and 4,739 fork test lines, plus separately inventoried embedded C++. #737 and #738 are closed at their end states | #734: every Rust file under `rust/openttd-kernels/src` finished, the workset entries and the files outside them alike, or recorded on #734 with the reason it needs no pass, and [closure](#cleanup-work-order) done; #735 closes with it. #736: no file the [classification](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6804817013) calls movable remains, as [steering 35 amended it](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910); each remaining C++ file under `tools/` and `src/tests`, and any embedded C++, either checks the calling boundary itself or reaches a live native pool, reader or production caller, and names the owner or boundary whose retirement removes it ([evidence](porting.md#evidence)). The 65 pool and reader fixtures stay native until their owners retire them. Lint ratchets shrink per PR but set no exit, and the structural Clippy rows are outside it. Read each end state from the code and inventories, not from issue state | Current |
| 2 | Phase 3: readers (script API, NewGRF, network, content, admin, save/load outside pool chunks) | About 37,300 compiled lines: script API 13,213, network 10,516, NewGRF 4,845, and save/load 13,018 less the pool and map chunks. The [queued owners](#after-cleanup) estimate 4,600 to 7,000 net C++ removed, so about 30,000 to 33,000 lines have no owner yet | Readers run in Rust with evidence for their observable outputs. Every remaining body in these buckets has a named later owner: VM and binding shims phase 6, script and network GUI phase 5, pool chunks phase 2 | Next. Root plans it in full once every #734 file pass is dispatched and only the closure sweep and #893 remain ([goal and phases](planning.md#goal-and-phases)), and no sooner: the user declined planning it during cleanup as far too early. The first reader dispatch waits on #893's report alone |
| 3 | Phase 2: storage, each pool with its save/load chunks, then the map | 11,242 compiled lines in storage, about 4,300 save/load chunk lines, the logic residue assigned to pool owners, and record field routes in the 12,728-line boundary layer | Rust owns every pool's records, slots, allocation, iteration, lifetime and save/load, then map allocation and remaining map bodies; no Rust-used field behind a native service | Queued; placement in the [reader and pool placement](design/reader-pool-placement.md) design |
| 4 | Support | About 31,900: support 20,978 and graphics and viewport 10,970, plus their data tables and startup | As in [planning](planning.md#goal-and-phases) | #3; planned when it becomes the next phase ([ADR 0005](adr/0005-plan-only-the-next-phase.md)) |
| 5 | GUI, drawing and platform | About 64,200: GUI 52,227 and platform 11,935, plus simulation and data-table drawing | As in [planning](planning.md#goal-and-phases) | As phase 4 |
| 6 | Vendored and final retirement | Vendored 52,831, plus whatever boundary, test and evidence C++ remains | Every original and fork-written C++ line retired and candidate native targets removed ([goal and phases](planning.md#goal-and-phases)) | As phase 4 |

Verdict at this navigation (cited at `e9f655ffc9`):
1. **Goal: holds.** `AGENTS.md:3-4`, `docs/planning.md:5`, the [course](#course) and `/start-development` name the same end: a Rust-only game with every original and fork-written C++ line retired.
2. **Plan: holds.** Every remaining line has a phase that removes it, and nothing is planned beyond phase 3 ([ADR 0005](adr/0005-plan-only-the-next-phase.md)). The trigger for planning phase 3 read "before the cleanup stage's last items are dispatched" (`docs/planning.md:15`, `docs/skills/start-development/SKILL.md:36`); both now name the event root already reads it as, every file pass dispatched, which the inventory shows.
3. **Rules: hold.** None keeps C++ without an owner that retires it. ADR 0004's cost is the stage's design.
4. **Metrics: one failed and is corrected.** `docs/planning.md:27` and `docs/roadmap.md:11` measured #734's remainder by workset files alone, which left out 47% of the unfinished lines. [Selection](planning.md#selection) now counts every unfinished Rust file. A smaller one: `docs/roadmap.md:72` and `:79` count 1,103 lines of `docs/workflow-lessons/` in #738's rule corpus and leave the choice to steering; those files hold no rule of this fork, so the count leaves them out.
5. **Rate: the cleanup's pace recovered**, from 181 lines a running hour to 667 since the last navigation and about 900 to 1,100 now, from the three measured changes above. The implementer limit's part is not established.
6. **Autonomy: one failure came back.** On 2026-12-10 #1166's implementer ended a turn on a build it had not registered with the host, the host stopped the build, and the slot sat idle from 02:23Z to 06:18Z until the user asked. Root's check for idle children runs only on a wake that is not a child's report (`docs/team.md:48`): its wakes at 02:40Z, 02:46Z and 04:47Z were children's reports, and after the last of them nothing woke it. That is #1091's problem, closed by steering 41 at no user-found stall in nine PRs.
7. **Steering and fathoms:**

   | Review or case | Number it aimed at | Then | Since | Verdict |
   | --- | --- | --- | --- | --- |
   | Steering 37, whole-PR review | Review reports and review-fix commits for each game-code PR | 7.8 and 11.8 | 3.5 to 5.2 and 3.2 to 6.2 in eight periods | Moved and stayed |
   | Steering 37, a file pass in one slot always | File passes among merges | 6 of 16 | 30 of 56 to merge 131, 28 of 33 since | Moved; stayed from merge 132 |
   | Steering 38, sized plans | Median changed lines a pass | 1,890 | 3,840 to 9,253 | Moved and stayed |
   | #1069 local preflight, closed by steering 40 | Median full run, failed above 330 s | 302 s | 733 s on 2026-12-08 and 399 s on 2026-12-09 | Came back with the lifted limit |
   | #1070 cold builds, closed by steering 41 | Median objects a merge rebuilds, from 431 | 204.5 | 213 over the 34 merges since 2026-12-08 that change any | Held |
   | #1091 a slot in trouble, closed by steering 41 | Stalls the user finds | 0 in 9 PRs | 1, of 3.9 hours | Came back |
   | #1103 preflight failures, open | Median full run that fails the Rust checks, failed above 120 s | 361 s | 264.5 s over 16 runs on 2026-12-08, 77 s over 10 on 2026-12-09 | Failed under five to seven implementers, held under two to four |
   | #1138 the `ar` exit 9, open | Step logs with the failure after #1141 | 3 | 0 | Holds |

   #1071 (per-pass counts) needs a slot-time audit and is not read here. Open on #1067 by the cost each was opened at: #1073 (31.1% of slot time), #1103 (17.4%), #1104, #1090, #1072, #1138 and #1134. No steering has run since merge 120, so the fixes of #1105, #1106, #1116, #1135 and #1141 are unread beyond the rows above.

Handed to steering 42, each with the test that settles it:
- **Whether the implementer limit of two costs pace on this hardware.** ADR 0049 is the user's and stands. Its compile times predate the hardware change, and the counts above give about 40% more under a lifted limit from two comparisons with other changes in them. The test: a slot-time audit of the session of 2026-12-09 on each side of 18:00Z, as steering 41 took of its session, giving changed lines merged for each slot hour and the shares of preflight, builds and waiting under two and under four. The result goes to the user with the cost in host load.
- **#1091 came back.** The rule is `docs/team.md:46-49`, written on 2026-11-11 (`f8f223e099`); #1091's fix (#1092) has `ci.py reviewer` send root a review series past its limits, which an agent that is not running never calls. The test: replay 2026-12-10 against a check at every wake (root had wakes at 02:40Z, 02:46Z and 04:47Z) and against one that needs no wake.
- **Whether passes shed test modules.** `train/tests.rs`, `ship_control/tests.rs` and `engine/tests.rs` (2,299 lines) were created by the passes that finished their parent files (#1036, #1059, #1144) and are not on the finished list, where a pass "finishes every file it touches" (`docs/root-workflow.md:16`). The test: whether each meets the [code standards](porting.md#code-standards) as it stands, and which ruling let the pass leave it unlisted.

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) and the [latest steering actions](#latest-steering-actions), and continue the cleanup in its work order.
2. Count #734's remainder as [selection](planning.md#selection) now does: at each stocktake give the lines left in every unfinished Rust file as one figure with its fall per running hour, and project the stage's remainder from that. At the next ready-queue refill, place the 56 files outside every workset in [`docs/worksets.md`](worksets.md), each test module with the file it tests and the type files with F, or record on #734 why a file needs no pass.
3. At the next roadmap commit, take `docs/workflow-lessons/` out of #738's counting command and drop the sentence that leaves it to steering.
4. Plan phase 3 at its trigger: every #734 file pass dispatched. The implementer limit stays at two unless the user lifts it.

## Cleanup work order

Each stream issue holds its batches, rules, proof and inventory. [Selection](planning.md#selection) ranks cleanup work by stream inventory. File ownership and file-set checks follow [team](team.md#ready-queue-and-pipelining); what a cleanup PR needs to merge is in [integration](root-workflow.md#integration).

Slots: one [implementer slot](team.md#slots) always runs a #734/#735 file pass when one is ready, because the stage exits when the file passes do. With every slot on file passes the lines left fell by 947 a running hour in merges 84 to 89 and by 789 in merges 90 to 96; with file passes at 43% of slot time they rose in merges 76 to 83. Another slot takes, in this order: a defect that fails other PRs' runs, a member of the shared-service family below, and otherwise a file pass of its own chain. Each slot works its own chain of passes, on worksets that do not call the other chains' ([sizing](planning.md#sizing)); the [ready queue](#ready-queue) names the chains. #738 is closed at its end state.

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The batch of merges 144 to 155 was **#1145**, merged as #1146 (merge 147): `simulate SCENARIO... --pass-count` counts any named scenario's candidate without the anchor, and `tools/table-headers.py` refuses a service table a change leaves less sorted or a pass finishes unsorted. The batch of merges 156 to 167 is picked from [the counts of merges 132 to 144](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7547085311) and of merges 144 to 155, which root takes next; its candidates so far are the cadence's reading of a runnerless macOS job without an annotation as `red` (2 cadences), the P2016 count's wall-clock redraw state (3 attributions) and a resumed implementer's status comment (2 PRs). New inventory visibility is not C++ deletion.
2. **The shared-service family:** shared services, accessors and string IDs that several files need. Merged: news and script events (#982), windows and sound (#1001), errors (#1005), console and chat (#1008), the string IDs (#995, #1006, #1033), the framerate service (#1020) and `BaseStation::xy` (#1028). Left: `Vehicle::Tick`'s dispatch (#1011, after the `ship_control.rs` pass) and the shared crate (#998, with strgen's port in phase 4). The family is closed at these two: root opens a new member only with the counts [selection](planning.md#selection) asks for. Until a member merges, a pass keeps the carriers it would replace and names the work order ([design faults](porting.md#design-faults)).
3. **#734/#735 file passes.** One PR per workset in the #734 manifest finishes every file it touches, applying the [code standards](porting.md#code-standards) to every line. Sizing, splits and single-file passes follow [sizing](planning.md#sizing); proof follows [cleanup proof](porting.md#cleanup-proof). Each pass reports its files' residue from `tools/code-standards-inventory.py`.

   Order, by fan-in (measured at `5af17025a3`). Delivered: the 03 remainder and its residue pass, 23's remainder (#884), 13 Map/terrain with 23's type-bearing files, except 23's `native_test_support.rs` and `native_test_support/movement.rs` (#973), and 09.
   - (c) 08, 07, 06, 10, 04, 05: all finished. Workset 05 closed with #1113 (merge 131, #1060).
   - (d) The rest by fan-in ([sizing](planning.md#sizing)), the files outside a workset that reference it. Counted at merge 155 (`.local/stocktake-155/11-fanin-output.txt`): 16 at 111, 21 at 90, 15 at 67, 18 at 53, 14 at 35 and 19 at 6, with F last of all at 295 referencing files, since closure takes it. Worksets 12 and 17 finished in this interval. A finished caller is edited whenever its callee's workset passes, so it ranks no workset over another; the callers the order spares are the unfinished ones (steering 39). The order ranks what a free slot takes first, and a workset lower in it starts when the worksets above it wait on a merge. Under the standing two slots the chains continue in this order: 16 with 15 (the NewGRF chain, [#1064](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7173604267)), 21, 18, 14 and 19. In root's session of 2026-12-09, with four slots, 15 ran as a chain of its own beside 16 once #1120 had closed, since no part of 15 waits on 16's later parts by a data dependency ([#1064's split](https://github.com/fetch-laboratories/openttd-rust/issues/1064)).

   The unfinished files over 1,500 lines, each with a single-file pass, are `newgrf_vehicle.rs` (2,214, #1062's part 4), `newgrf_loading.rs` (1,849, #1064's part 5a, in progress) and `services.rs` (with F); `test_tables.rs` is in no workset. A single-file pass goes ahead of its workset's pass where that pass waits on another chain and the file does not ([sizing](planning.md#sizing)). #734 reports progress in lines finished as well as files.
4. **#736 test evidence.** No transfer remains. The aircraft range probe stays native under #656: #950 projected 10 to 13 changed lines for each net C++ line, above every delivered transfer, and the user approved closing it ([reason](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6860491029)). The classification table in #736's body names each remaining file's owner or boundary, as of 2026-11-14; that closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)).

   What stays native: `tools/migration/aircraft-range.cpp` with `finite_range_probe` (#656 retires it), the Catch2 files that delete whole (#931 closed, since its recipes outweighed the C++ it deleted), `src/tests/train.cpp` (its PBS and reservation cases retire with #725, its speed case with #656), and the ScriptList sections of `tools/migration/script-list-comparison.cpp`, which retire with that file when the script API reader takes the `ScriptList` adapter classes. The console fixtures and Catch2 files that reach live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers. The 33 files and 3,909 lines of retained boundary evidence leave with their boundaries.
5. **#734 closure**, after the last workset pass: private wrapper fields, generator support, and removal of the raw adapters and aliases. At merge 155, 57 unfinished Rust files (15,599 lines) are in no workset, most of them test modules that passes moved out of their files; `.local/stocktake-155/4-worksets.txt` lists them. `engine_loading/tests/mappings.rs` joins workset 17 (#1120). Each joins one before closure, the type files with F ([#734](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6767381933)). The end state and later stocktakes and steering measure with `tools/code-standards-inventory.py`. The closure residue sweep takes the recorded residue lists ([steering 34's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6789587702), [steering 35's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6834079997), [steering 36's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6847188216), [steering 37's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7119259564), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409) and [steering 41's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774)) unless a later pass touches the file; its macro sites are #892's, and the three YAPF search-loop copies are #971's and stay. #892 rides remaining file passes, then that sweep and closure; no unrecorded production assertion macro site remains at closure, measured as #892 specifies.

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
- #1124 (the review model while Codex was at its usage limit) and #1147 (what reviews if it runs out again) are closed: the user restored the allowance, then ruled that it will not run out. `tools/review-allowance.py` stays as a tool; no rule runs it.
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

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit; for root's session of 2026-12-09 the user lifted it to four. The open PRs come first, then the chains in the [work order](#cleanup-work-order)'s order. A pass planned on an open PR's head is dispatched when that PR merges. Residue that passes left in files they did not finish is on #734, one comment for each pass since [merges 66 to 75](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6976329602), [steering 40's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409) and [steering 41's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774); two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

In flight at merge 155 (`6ac1401d4e`):

- **Clocks chain:** **#1154** (#1101's part 5, `session.rs`). Part 6 (`settings_table.rs`) and #1109's part 4 (`genworld.rs`, workset 14's last file, which takes the front of `GenerateWorld` from part 5) are planned at #1154's head.
- **NewGRF chain (16):** **#1062's part 3b** (`newgrf_roadstop.rs`), in progress. Part 4 (`newgrf_vehicle.rs`, 2,214 lines) and #1108's two animated-tile files (workset 18) are planned at its head.
- **NewGRF loading chain (15):** **#1158** (#1064's part 5a, `newgrf_loading.rs`). Part 5b (Action 0's dispatch in a new `newgrf_act0.rs`) is planned at its head ([root's answer](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7564011928)); parts 6 (`newgrf_text.rs` and its two modules) and 7 (`newgrf_act2.rs`, `newgrf_act3.rs`, `newgrf_act3/loading.rs`) follow.
- **Scripts chain (19), #1152:** part 1 merged as #1156 (merge 155). Part 2 (`script_list.rs`, `script_list_control.rs`) waits on nothing and is planned next; part 3 (`script_rail.rs`, `script_road.rs`, `script_tunnelbridge.rs`, `script_vehicle.rs`) deletes part 1's temporary adapters.
- **The stocktake's profile of merge 155** holds a slot until it finishes.

The tools batch for merges 156 to 167 is picked at this stocktake ([work order](#cleanup-work-order)); a second tools PR in the interval needs a defect that fails other PRs' runs or pushes ([selection](planning.md#selection)).

Root plans the next entry when a dispatch leaves a chain without one ([team](team.md#ready-queue-and-pipelining)).

The train passes take their sites of #999 (order destination reads at the original's observation point). #998 is the work order for one host-buildable crate below `openttd-kernels`, which removes the copies of three kernels ports that `openttd-strgen` keeps under [root's ruling](https://github.com/fetch-laboratories/openttd-rust/pull/995#issuecomment-6975789181); no second build-time consumer has appeared and it removes no fork C++, so it stays behind the passes, selected no later than strgen's port in phase 4. #997 (the native assertion service reports neither the Rust site nor its predicate) is on #892's checklist and rides the closure residue sweep.

Full phase-3 planning remains untriggered: F, the later parts of 15, 16, 18, 19 and 21, #1109's part 4 and the 57 files in no workset have no dispatched entry yet.

## Resume checkpoint

Not paused. Root's session resumed on 2026-12-09 at 09:34Z from the pause at merge 144; the next wind-down writes the open PRs' rows here, and until then each open PR's status comment holds its state and next action, and root's status comment on #3 holds the queue.

Root's rulings of this session are on their issues and PRs: the tools batch's answers on #1145, part 3b's placement on #1120, the duplicate-slot ruling on #1148, part 5's split on #1064, the third plan review on #1152 and the cadence judgments on #1134.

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

- `python3 tools/housekeeping.py --apply` ran at the session's start and with the platform cadence after merge 149; `/` has 3.2T free.
- Each open PR's checkout stays while its PR is open. The merged PRs' checkouts and the pushed review and plan checkouts go with housekeeping.
- A name below protects a worktree only when it is the whole folder name ([housekeeping](root-workflow.md#housekeeping)). The `t3-` names of eight hex digits in this list are whole folder names from an earlier host version.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge155` (the profile the [speed](#speed) table reads) and `.local/worktrees/root-profile-merge145` (the previous tip for attribution, and the two P2016 counts of one binary on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256)) until the next profile is recorded. `.local/worktrees/root-profile-merge131` and `.local/worktrees/root-profile-merge119` are free to go. Preserve all current speed, deep and evidence anchors; the speed anchors live in the main checkout's `.local/speed-pass`, and `20261123-hardware-f80cbaf` there is the pass the current anchors come from. `.local/stocktake-155/` holds the merge-155 stocktake's counts and the scripts that took them until the merge-167 stocktake. Keep `.local/steering-41/` (steering 41's audits, cited by #1072, #1073, #1090, #1103, #1104), `.local/steering-40/` (cited by #1090), `.local/steering-39/` (cited by #1072, #1073) and `.local/steering-38/` (the findings-table definitions they use) until those cases close.
- Keep `t3-f6bd08df`: three unpushed docs commits from 2026-11-10. Keep `t3-f4cf7a0b` (one unique unpushed commit, `125ea2440a`).
- The rest is carried forward as preservation guidance from earlier checkpoints; steering 38 found each dirty tree it names still dirty and did not check the others.
  - Keep the planning checkout `t3-20fec9ce` with its private plan, and origin `preserve/housekeeping-foundation-6ab9c20e5d`. Preserve every checkout with uncommitted or unpushed work.
  - Keep `.local/worktrees/root-profile-125`, `.local/worktrees/root-profile-119` and `.local/worktrees/root-profile-113` with accepted reports, raw Callgrind and frozen runtimes. Keep `t3-a490295e` (profile 131, clean `305ac20c28`) with its HDD `.local` outputs. Profile 119 measures clean `4d3a1d1d41`, not integration 120.
  - Keep main `.local/integration-records/`, `.local/speed-pass/` anchors, frozen runtimes and the retained simulation evidence.
  - Leave dirty or staged trees untouched: `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc` and `t3-e130d5a3`.
  - Keep protected `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Do not push stale root-docs guidance over current main. Keep the pinned original unchanged.
