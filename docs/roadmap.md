# OpenTTD-Rust near-term roadmap

Root selects here; `AGENTS.md` and the docs in its routing table define process. Follow
this roadmap over conflicting issues; it is the current state of umbrella issue
#3. Update it in place ([records](workflow.md#records)); `/steer` prunes it. Evidence stays in PRs.

## Where the fork stands

Measured by root's stocktake at merge 167 (`a3e40f1564`, #1171) on 2026-12-10, at the start of a session; navigation took the census of merge 164 ([Phases](#phases)), and the stocktake before this was at merge 155 (`6ac1401d4e`). Merges 156 to 167 took 11 running hours under two implementers, then up to four for that session only. The platform cadences after merges 159 and 164 passed on every job, macOS included; the next is due after merge 169. No rollback has happened since merge 32.

- **#734 has 31,834 lines left in 114 unfinished Rust files** ([selection](planning.md#selection)), and every one now has a work order in the [ready queue](#ready-queue). The refill at this stocktake placed the 93 files no workset held (56 of them unfinished, 15,430 lines), so [`docs/worksets.md`](worksets.md) holds every Rust file: 295 of 409 finished. In merges 156 to 167 the lines left fell from 41,580 by 886 a running hour; at that pace the remainder takes about 36 running hours.
- **Fork C++ is at 265,520 lines** (266,236 at merge 155): 716 fewer, 65 a running hour. Original C++ retired is 63,874 lines, 22.46% (simulation 42,146 of 61,148, 68.92%). The boundary has 2,178 callback slots (96 fewer) and 1,516 textual exports (30 more, each with a growth record; 20 of them are #1162's 15 and #1166's five `openttd_rust_animate_*` hand-written exports, which the counter now sees where a macro hid them). #735 is at 45 functions over seven parameters (from 52), #892 has 40 run-time assertion macro sites in 18 files (from 47 in 22), and the rebound-callee baseline fell from 115 to 74 and orphan-export from 12 to 11.
- **No stream calls for a change of course.** Fork C++ fell, #734's lines left fell in every interval, and no stream inventory rose above its end state. #736's counted tools C++ is 79 lines higher than at merge 155, from fixtures that ports of merges 156 to 166 extended; its end state is a classification, which holds.
- **Full phase-3 planning is not triggered:** no entry of the ready queue's last work order, #1175 (workset F), is dispatched. Near-full reproduction is not met. `python3 docs/skills/steer/issues.py` ends `72 open: 0 unplaced, 1 excluded, 0 roadmap exclusions without an issue`; the excluded issues were not each read, so their return conditions were not re-checked beyond the two the roadmap names.
- **The fathom numbers have no reading yet:** `tools/background-wait-guard.py --audit` counts 0 turn ends that left a job unheld since #1169 merged, and no preflight run is recorded since #1171 merged. Steering reads both over the next ten passes.

Reproduce the census with `python3 tools/port-metrics.py --whole-fork` (metric version 3).

| Measured quantity | Merge 155 | Merge 167 | Change per running hour (m156–167, 11 h) |
| --- | ---: | ---: | ---: |
| Original C++ remaining | 220,729 | 220,481 | −23 |
| Fork source glue, including generated records | 26,894 | 26,503 | −36 |
| Compiled source and generated records C++ | 247,623 | 246,984 | −58 |
| Tracked tools C++ evidence | 14,522 | 14,601 | +7 |
| ABI-generated non-record C++ evidence | 4,091 | 3,935 | −14 |
| Measured fork C++ series | 266,236 | 265,520 | −65 |
| Original C++ retired, of 284,355 | 63,626 (22.38%) | 63,874 (22.46%) | +23 |
| Simulation C++ retired, of 61,148 | 42,134 (68.90%) | 42,146 (68.92%) | +1 |
| Historical regex exports / callback slots | 1,486 / 2,274 | 1,516 / 2,178 | +2.7 / −8.7 |
| Shared-accessor / rebound-callee / orphan-export baseline rows | 16 / 115 / 12 | 16 / 74 / 11 | |
| Exports held only by uncalled members (baseline only shrinks) | 19 | 19 | |
| Uncalled C++ free functions in #1077's baseline | 0 | 0 | |
| Embedded C++ outside the census: oracle recipes | 341 | 344 | |
| Rust / tooling code lines | 236,763 / 87,696 | 239,391 / 89,427 | +239 / +157 |

The census by source area and the phase that removes each is in [Phases](#phases).

Coverage remains bounded by the existing saves, NewGRFs, scenarios and retained native fixtures; entry witnesses are not branch coverage. New gaps go on #156's lists, which are its sub-issues #1038, #1039, #1040 with its continuation #1126, #1041, #1042 and #1043. No retained profile loads a NewGRF or runs a script, so the sprite-group evaluator's cost and #1160's ScriptList iteration cost are unmeasured ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7578700139)). #503 deep checks remain user-requested.

### Cleanup stream inventories

The comment, integer, wrapper, constant, literal and assertion rows are analyzer estimates from `tools/code-standards-inventory.py`, given as "tree; in finished files". Their "in finished files" parts rise as files finish and are mostly rows a reviewer would dismiss, such as export parameters and raw adapters. Root adds the next column at its stocktake ([selection](planning.md#selection)); steering 42 added merge 164's. The #734 file rows of merge 167 are given before the refill placed the 93 files and, after "→", once it had.

| Stream | Inventory | Merge 155 | Merge 164 | Merge 167 |
| --- | --- | ---: | ---: | ---: |
| #734 | Workset files with a finished pass | 248 of 316 | 256 of 316 | 258 of 316 → 295 of 409 |
| #734 | Workset lines in finished files | 223,713 | 238,283 | 239,232 → 252,532 |
| #734 | Lines left in unfinished workset files | 25,981 | 17,170 | 16,404 → 31,834 |
| #734 | Lines in unfinished Rust files no workset holds | 15,599 | 15,461 | 15,430 → 0 |
| #734 | Explanatory comment lines missing inside matched ported bodies | 585; 274 | 477; 301 | 463; 301 |
| #734 | Bare-integer parameters and fields whose concept has a named type | 689; 484 | 676; 490 | 662; 502 |
| #734 | Transparent wrapper types / named constants | 435 / 4,289; 202 / 2,292 | 446 / 4,301; 220 / 2,417 | 446 / 4,272; 221 / 2,413 |
| #734 | Literal sites standing for a named value | 0; 0 | 0; 0 | 0; 0 |
| #734 | #892's production assertion macro sites at run time (`debug_assert*!` / `assert*!` / `unreachable!`), with compile-time `assert!` beside them | 47 in 22 files (0 / 19 / 28); 36 in 16 (0 / 14 / 22). Compile-time 22; 22 | 40 in 18 files (0 / 16 / 24); 36 in 16 (0 / 14 / 22). Compile-time 23; 23 | 40 in 18 files (0 / 16 / 24); 36 in 16 (0 / 14 / 22). Compile-time 23; 23 |
| #735 | Functions over seven parameters | 52 (47, 5, 0); 43 in finished files (42, 1, 0) | 45 (42, 3, 0); 41 in finished files (40, 1, 0) | 45 (42, 3, 0); 41 in finished files (40, 1, 0) |
| #735 | `too_many_arguments` ratchet rows / `allow` sites | 28 / 4 | 28 / 4 | 28 / 4 |
| #736 | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,522 / 4,732 | 14,601 / 4,739 | 14,601 / 4,738 |
| #738 | Rule corpus lines, without `docs/workflow-lessons/` | 4,407 | 4,409 | 4,409 |
| None | Ruff rows | 282 | 282 | 282 |

`python3 tools/code-standards-inventory.py --worksets` reads `docs/worksets.md`: 409 entries, none without a file and no Rust file outside them. The 93 files placed at merge 167 are 37 finished (13,300 lines) and 56 unfinished (15,430 lines): each test module went with the file it tests, the type files and the shared services many files call went to F, and the small modules to their domain's workset. Files finished in merges 121 to 164 carry less analyzer debt per line than those finished before (missing comments 0.51 against 1.47 per 1,000 lines, bare integers 1.37 against 2.18; steering 42's audit D).

Counting commands:

- **#734:** the lines left are the `wc -l` of every Rust file under `rust/openttd-kernels/src` that `migration/finished-files.txt` does not list, in a workset or not; `python3 tools/code-standards-inventory.py --worksets [--head REV]` gives both parts. Their fall per running hour gives the stream's remainder. Run `python3 tools/code-standards-inventory.py [--head REV]` for the tree and with the finished paths for that subset; its `Assertion macros` line gives #892's sites, run-time and compile-time apart.
- **#735:** use the tracked long-signature inventory counter, `migration/clippy-debt.json` (`too_many_arguments` keys) and `git grep 'allow(clippy::too_many_arguments' -- rust/`.
- **#736, the census baseline rows and the Clippy and Ruff rows:** from `python3 tools/port-metrics.py --whole-fork` (exports and callback slots are its "Boundary" line), `python3 tools/orphan-exports.py --report-uncalled`, `wc -l` of the three baseline files, and the debt files (keys are `sites` entries, diagnostics the sum of their list lengths). Expanded exports: `growth_inventory` in `tools/port-metrics.py`.
- **#738:** `cat AGENTS.md $(git ls-files 'docs/*.md' 'docs/**/*.md' | grep -v -E '^docs/(roadmap.md|components/|workflow-lessons/)') | wc -l`. `docs/workflow-lessons/` holds a report and guide for other repositories, no rule of this fork.

### Speed

The stocktake's profile of merge 167 (`a3e40f1564`, `20261210T085741Z-4064311`) is the latest: one run beside four planners, a routine agent's counts and one implementer. The driver exited 1 on its anchor identity guard for every scenario, as it has since an unattended upgrade of the system's `libssh-4` on 2026-11-24 changed the digest of one linked library (#275), so these projections are computed from the report's instruction counts and the anchors by the [formula](speed.md#instruction-projections). The output is retained in locked `.local/worktrees/root-profile-merge167`, with merge 155's in `.local/worktrees/root-profile-merge155` as the previous tip for attribution.

| Scenario | Original Ir | Candidate Ir (merge 167) | Change since merge 155 | Against its anchor | Candidate / original (merge 155) | Candidate / original (merge 167) | Projection (merge 167) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,265,591,419 | 2,749,511,271 | −0.32% | −1.37% | 1.2169 | 1.2136 | 1.172488x |
| Opus | 21,773,203,531 | 25,663,200,402 | −0.01% | −1.78% | 1.1788 | 1.1787 | 1.317818x |
| Grok | 20,969,141,816 | 24,609,679,483 | −0.02% | −1.80% | 1.1739 | 1.1736 | 1.335597x |
| P1996 | 3,607,882,766 | 4,363,283,935 | −0.50% | −1.39% | 1.2156 | 1.2094 | 1.319243x |
| P2000 | 6,061,039,175 | 7,231,004,802 | −0.11% | −1.40% | 1.1940 | 1.1930 | 1.401373x |
| P2016 | 11,333,340,069 | 13,444,422,065 | −0.18% | −1.16% | 1.1988 | 1.1863 | 1.343582x |
| Drawing (diagnostic) | 2,149,003,756 | 2,153,746,017 | 0.00% | −0.02% | 1.0022 | 1.0022 | 1.004577x |

Every scenario runs fewer instructions than its anchor, so every projection is its anchor's ratio, as at merges 145 and 155. None is in its band: generation is at 1.172x against 1.235x and the highest play record, P2000, at 1.401x against 1.52x. No projection rose, so [speed policy](speed.md#policy) asks for no attribution and no speed pass. Merges 156 to 167 changed the candidate's collect window (the state loop is counted from its Rust entry), so "since merge 155" compares two windows that differ by the C++ entry's own instructions.

A play save's count is not a pure function of the binary: what is open on screen follows wall-clock time, and C++ redraw marking, vehicle sprite and window lookups and the allocator move with it. In this profile the original's own counts moved for the first time in four profiles, on the same executable: within 0.05% on six scenarios and **+0.875% on P2016** ([#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7581421847)); an earlier second count of P2016 on one binary moved 0.031%. So one profile's candidate-to-original ratio on a play save carries up to about 0.9% from the original alone, P2016's 1.1863 is understated by that much, and the comparison that holds is candidate against candidate and against the anchor. A pass attributes a rise in redraw marking to this noise and says so; whether the harness pins the clock is a tools-batch candidate counted by the attributions it costs. #1145 gives passes a count that needs no anchor.

The profile driver's exit 1 ends with a re-anchor: a quiet `speed collect` of about eight minutes ([speed passes](speed.md#speed-passes)). The host is quiet only before a session's first dispatch, so root runs it then, after the stocktake's profile and before it fills a slot, when a profile is due at a session's start; this session dispatched first and did not.

**#1177** is the repair this profile measured: on P2016 the candidate's `trigger_airport_animation` costs 164.1M instructions against the original's 32.7M, 131M more, 0.98% of its loop, with `tile_belongs_to_airport` 51.1M of it (the port of #1166 evaluates `GetStationType`'s assertion on every airport tile). It is the largest net cost the profile names and is queued behind the ready file passes.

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
- **The implementer limit is set by the user's usage, not by pace** ([slots](team.md#slots)). [ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two held to merge 122; the user lifted it for the session of 2026-12-08 (up to seven, then five agents) and to four from 18:00Z on 2026-12-09. More implementers merge more: on 2026-12-09 the lines left fell by 877 an hour under two and 1,222 under four. A full local preflight took a median 295 s under two, 399 s under four and 733 s under five to seven.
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
5. **Rate: the cleanup's pace recovered**, from 181 lines a running hour to 667 since the last navigation and about 900 to 1,100 now, from the three measured changes above. The pace also rises with the implementer limit, which follows the user's usage and is not a question for a review.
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
- **#1091 came back.** The rule is `docs/team.md:46-49`, written on 2026-11-11 (`f8f223e099`); #1091's fix (#1092) has `ci.py reviewer` send root a review series past its limits, which an agent that is not running never calls. The test: replay 2026-12-10 against a check at every wake (root had wakes at 02:40Z, 02:46Z and 04:47Z) and against one that needs no wake.
- **Whether passes shed test modules.** `train/tests.rs`, `ship_control/tests.rs` and `engine/tests.rs` (2,299 lines) were created by the passes that finished their parent files (#1036, #1059, #1144) and are not on the finished list, where a pass "finishes every file it touches" (`docs/root-workflow.md:16`). The test: whether each meets the [code standards](porting.md#code-standards) as it stands, and which ruling let the pass leave it unlisted.

Root's first actions:
1. Follow the [resume checkpoint](#resume-checkpoint) and the [latest steering actions](#latest-steering-actions), and continue the cleanup in its work order.
2. Count #734's remainder as [selection](planning.md#selection) now does: at each stocktake give the lines left in every unfinished Rust file as one figure with its fall per running hour, and project the stage's remainder from that. At the next ready-queue refill, place the 56 files outside every workset in [`docs/worksets.md`](worksets.md), each test module with the file it tests and the type files with F, or record on #734 why a file needs no pass.
3. At the next roadmap commit, take `docs/workflow-lessons/` out of #738's counting command and drop the sentence that leaves it to steering.
4. Plan phase 3 at its trigger: every #734 file pass dispatched. The implementer limit stays at two unless the user lifts it for a session; ask for no more on grounds of pace.

## Cleanup work order

Each stream issue holds its batches, rules, proof and inventory. [Selection](planning.md#selection) ranks cleanup work by stream inventory. File ownership and file-set checks follow [team](team.md#ready-queue-and-pipelining); what a cleanup PR needs to merge is in [integration](root-workflow.md#integration).

Slots: one [implementer slot](team.md#slots) always runs a #734/#735 file pass when one is ready, because the stage exits when the file passes do. With every slot on file passes the lines left fell by 947 a running hour in merges 84 to 89 and by 789 in merges 90 to 96; with file passes at 43% of slot time they rose in merges 76 to 83. Another slot takes, in this order: a defect that fails other PRs' runs, a member of the shared-service family below, and otherwise a file pass of its own chain. Each slot works its own chain of passes, on worksets that do not call the other chains' ([sizing](planning.md#sizing)); the [ready queue](#ready-queue) names the chains. #738 is closed at its end state.

1. **Tools batch.** One per stocktake interval, dispatched within it and ranked by its items' measured cost ([selection](planning.md#selection)). The batch of merges 156 to 167 was #1161, merged as #1165 (merge 162). The batch of merges 168 to 179 is **#1178**, picked from [steering 42's counts](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7578930510): `enqueue` lists review fixes without `Found-by:` (30 commits on 13 PRs), the table-header check reads tables in any header (3 files), the inventory reports `unsafe_code` allows over items that need none (3 rows in 5 passes), `enqueue` runs the base-update test (1 of 13 unreviewed), a hook refuses stopping jobs by name pattern (2 sessions), and the merged cleanup records retire. New inventory visibility is not C++ deletion.
2. **The shared-service family:** shared services, accessors and string IDs that several files need. Merged: news and script events (#982), windows and sound (#1001), errors (#1005), console and chat (#1008), the string IDs (#995, #1006, #1033), the framerate service (#1020), `BaseStation::xy` (#1028) and `Vehicle::Tick`'s dispatch (#1011). Left: the shared crate (#998, with strgen's port in phase 4). Root opens a new member only with the counts [selection](planning.md#selection) asks for. Until a member merges, a pass keeps the carriers it would replace and names the work order ([design faults](porting.md#design-faults)).
3. **#734/#735 file passes.** One PR per workset in the #734 manifest finishes the files its work order names, with their test modules, applying the [code standards](porting.md#code-standards) to every line. Sizing, splits and single-file passes follow [sizing](planning.md#sizing); proof follows [cleanup proof](porting.md#cleanup-proof). Each pass reports its files' residue from `tools/code-standards-inventory.py`.

   Left at merge 167, all in the [ready queue](#ready-queue), with F last of all, since closure takes it:
   - **15, NewGRF loading** (#1064): part 6, `newgrf_text.rs` with `newgrf_text/actions.rs` and `newgrf_text/translation.rs`; part 7, `newgrf_act2.rs`, `newgrf_act3.rs` and `newgrf_act3/loading.rs` with `newgrf_act2/evidence_tests.rs`.
   - **19, Scripts** (#1152): part 3, `script_rail.rs`, `script_road.rs`, `script_tunnelbridge.rs` and `script_vehicle.rs`, which deletes part 1's temporary adapters.
   - **`test_tables.rs`** (#1172), the single-file pass, and **the test modules of finished files** (#1173): nine unfinished and `fleet/transactions/tests.rs`, which is listed and misses the standards ([steering 42's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7578697918)).
   - **28 small modules** that joined finished worksets (#1174).
   - **F, shared definitions** (#1175): 65 files, 14,275 lines, with `services.rs` (1,780) as its single-file pass.

   A single-file pass goes ahead of its workset's pass where that pass waits on another chain and the file does not ([sizing](planning.md#sizing)). #734 reports progress in lines finished as well as files.
4. **#736 test evidence.** No transfer remains. The aircraft range probe stays native under #656: #950 projected 10 to 13 changed lines for each net C++ line, above every delivered transfer, and the user approved closing it ([reason](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6860491029)). The classification table in #736's body names each remaining file's owner or boundary, as of 2026-11-14; that closes the stream's inventory without a PR ([ruling](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6834080910)).

   What stays native: `tools/migration/aircraft-range.cpp` with `finite_range_probe` (#656 retires it), the Catch2 files that delete whole (#931 closed, since its recipes outweighed the C++ it deleted), `src/tests/train.cpp` (its PBS and reservation cases retire with #725, its speed case with #656), and the ScriptList sections of `tools/migration/script-list-comparison.cpp`, which retire with that file when the script API reader takes the `ScriptList` adapter classes. The console fixtures and Catch2 files that reach live pools (65 files, 14,273 counted lines) retire inside the ports that retire their pools or readers. The 33 files and 3,909 lines of retained boundary evidence leave with their boundaries.
5. **#734 closure**, after the last workset pass: private wrapper fields, generator support, and removal of the raw adapters and aliases. The end state and later stocktakes and steering measure with `tools/code-standards-inventory.py`. The closure residue sweep takes the recorded residue lists ([steering 34's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6789587702), [steering 35's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6834079997), [steering 36's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6847188216), [steering 37's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7119259564), [steering 40's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409), [steering 41's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774) and [steering 42's](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7578697918), the last with the shared sprite-group table bound five times and the resolver methods eight objects repeat) unless a later pass touches the file; its macro sites are #892's, and the three YAPF search-loop copies are #971's and stay. #892 rides remaining file passes, then that sweep and closure; no unrecorded production assertion macro site remains at closure, measured as #892 specifies.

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

Undispatched work orders ([team](team.md#ready-queue-and-pipelining)). Each has its own issue, whose body holds its plan once a planner has written it. Root's status comment on #3 holds the queue's state between commits to this section.

[ADR 0049](adr/0049-two-implementers-waiting-keeps-slot.md)'s two slots are the standing limit, which the user lifts for a session by their usage. The open PRs come first, then the chains in the [work order](#cleanup-work-order)'s order. A pass planned on an open PR's head is dispatched when that PR merges. Residue that passes left in files they did not finish is on #734, one comment for each pass since [merges 66 to 75](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6976329602), [steering 40's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7187322409), [steering 41's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7213328774) and [steering 42's list](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-7578697918); two small porting points from #1000 wait on `residue/1000-porting-points` ([record](https://github.com/fetch-laboratories/openttd-rust/issues/734#issuecomment-6992168925)).

Refilled at merge 167 (`a3e40f1564`). Every Rust file is in a workset ([`docs/worksets.md`](worksets.md)), so the queue below holds all 31,834 lines left. An entry whose plan is settled goes to whichever slot frees first, in the order below.

In flight:

- **#1172** (`test_tables.rs`, 2,093 lines, the single-file pass): PR #1176.
- **#1064 part 6** (`newgrf_text.rs`, `newgrf_text/actions.rs`, `newgrf_text/translation.rs`, 1,389 lines): dispatched; its [plan](https://github.com/fetch-laboratories/openttd-rust/issues/1064#issuecomment-7580834263) has no open question.

Planned, with root's rulings on their issues, waiting for a slot in this order:

1. **#1152 part 3** (`script_rail.rs`, `script_road.rs`, `script_tunnelbridge.rs`, `script_vehicle.rs`, 2,000 lines): one PR of about 5,500 changed lines. It renames `script_tunnelbridge.rs` to `script_bridge.rs` and adds four modules; root updates workset 19's line when it merges.
2. **#1173** (the nine unfinished test modules of finished files, 7,643 lines, and `fleet/transactions/tests.rs`): one PR. The export calls that are a test's entry under test stay.
3. **#1174** (28 small modules of worksets 03, 05, 06, 07, 11, 16, 19 to 23; 2,315 lines): one PR, with a count on `play-padhattan-ridge-2016-manual`.

Not yet planned:

- **#1064 part 7** (`newgrf_act2.rs`, `newgrf_act3.rs`, `newgrf_act3/loading.rs`, with `newgrf_act2/evidence_tests.rs`; 2,119 lines): waits on part 6, the last callee of these files in the workset; its planner starts when part 6's PR is in review.
- **#1178**, the tools batch of merges 168 to 179: waits on nothing; its planner starts when #1173 is dispatched, and it is dispatched within the interval.
- **#1177**, the airport animation speed repair in three finished files: behind the file passes above.
- **#1175, F** (65 files, 14,275 lines): last of all, since closure takes it. Its first planner settles the split and starts once #1064 part 7 and #1174 are dispatched; `services.rs` is its single-file pass. Its body lists the carriers passes kept for it.

Root plans the next entry when a dispatch leaves the queue without a planned one ([team](team.md#ready-queue-and-pipelining)).

The train passes take their sites of #999 (order destination reads at the original's observation point). #998 is the work order for one host-buildable crate below `openttd-kernels`, which removes the copies of three kernels ports that `openttd-strgen` keeps under [root's ruling](https://github.com/fetch-laboratories/openttd-rust/pull/995#issuecomment-6975789181); no second build-time consumer has appeared and it removes no fork C++, so it stays behind the passes, selected no later than strgen's port in phase 4. #997 (the native assertion service reports neither the Rust site nor its predicate) is on #892's checklist and rides the closure residue sweep.

Full phase-3 planning remains untriggered. It triggers when the last part of #1175 is dispatched.

## Resume checkpoint

Running, at the merge-167 stocktake on 2026-12-10; root's session started at 08:53Z.

| Item | Head | State and next action | Running jobs or CI |
| --- | --- | --- | --- |
| #1172 (`test_tables.rs`), PR #1176 | on the PR | Implementer /root/impl-1172 at work; ready for review. | Its own |
| #1064 part 6 (`newgrf_text.rs` and its two modules) | none yet | Implementer /root/impl-1064-6 dispatched at 09:26Z. It takes #1176's merge by base update before its review. | Its own |
| #1152 part 3, #1173, #1174 | none | Planned and ruled; each takes the next free slot, in that order. | None |

Root has no running job of its own. The merge-167 stocktake is done: its counts are in `.local/stocktake-167/` and its profile in `.local/worktrees/root-profile-merge167`. The fathom fixes #1169 (a `Stop` hook refuses a turn end that leaves a job unheld) and #1171 (preflight refuses a build older than a base merge whose ABI differs) are in force; steering reads their numbers.

Root's rulings of this session are on their issues: #1172 (`unreachable9` stays; the two nine-parameter services are closure residue), #1152 (part 3 is one PR), #1174 (`ClientInfo::public_key` lands with one caller; `company_infrastructure` stays for #1175) and #1173 (export calls under test stay).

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

- `python3 tools/housekeeping.py --apply` ran at this session's start (one stale record removed); `/` has 3.2T free.
- Each open PR's checkout stays while its PR is open. The merged PRs' checkouts and the pushed review and plan checkouts go with housekeeping.
- A name below protects a worktree only when it is the whole folder name ([housekeeping](root-workflow.md#housekeeping)). The `t3-` names of eight hex digits in this list are whole folder names from an earlier host version.
- Keep the locked profile checkouts `.local/worktrees/root-profile-merge167` (the profile the [speed](#speed) table reads, with #1177's Callgrind output) and `.local/worktrees/root-profile-merge155` (the previous tip for attribution) until the next profile is recorded. `.local/worktrees/root-profile-merge145` holds the two P2016 counts of one binary on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7548827256); keep it while #275's clock question is open. `.local/worktrees/root-profile-merge131` and `.local/worktrees/root-profile-merge119` are free to go. Preserve all current speed, deep and evidence anchors; the speed anchors live in the main checkout's `.local/speed-pass`, and `20261123-hardware-f80cbaf` there is the pass the current anchors come from. `.local/stocktake-167/` holds this stocktake's counts and the scripts that took them until the merge-179 stocktake; `.local/stocktake-155/` and `.local/winddown-166/` are free to go. Keep `.local/steering-42/` (steering 42's audits and transcript digest, cited by #1168, #1170 and #1134) until those cases close, and with it `.local/steering-41/audits/` and `.local/steering-40/work/` (the findings definitions and slot-time labeller steering 42 reused). `.local/steering-39/` and `.local/steering-38/` are free to go: the cases that cited them are closed.
- Keep `t3-f6bd08df`: three unpushed docs commits from 2026-11-10. Keep `t3-f4cf7a0b` (one unique unpushed commit, `125ea2440a`).
- The rest is carried forward as preservation guidance from earlier checkpoints; steering 38 found each dirty tree it names still dirty and did not check the others.
  - Keep the planning checkout `t3-20fec9ce` with its private plan, and origin `preserve/housekeeping-foundation-6ab9c20e5d`. Preserve every checkout with uncommitted or unpushed work.
  - Keep `.local/worktrees/root-profile-125`, `.local/worktrees/root-profile-119` and `.local/worktrees/root-profile-113` with accepted reports, raw Callgrind and frozen runtimes. Keep `t3-a490295e` (profile 131, clean `305ac20c28`) with its HDD `.local` outputs. Profile 119 measures clean `4d3a1d1d41`, not integration 120.
  - Keep main `.local/integration-records/`, `.local/speed-pass/` anchors, frozen runtimes and the retained simulation evidence.
  - Leave dirty or staged trees untouched: `t3-03c1e2da`, `t3-1ddaadfd`, `t3-5575ebe4`, `t3-83082b90`, `t3-c68d914a`, `t3-e0361d8c`, `t3-3b491ddb`, locked #565 WIP `t3-431c84b4`, locked native evidence `t3-d78d5f8b`, `t3-32cf4edc` and `t3-e130d5a3`.
  - Keep protected `.local/worktrees/root-docs-72` and locked `.local/worktrees/profile-after*`. Do not push stale root-docs guidance over current main. Keep the pinned original unchanged.
