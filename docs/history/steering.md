# Steering log

Archive of steering reviews, closed cleanup-stage inventories, historical metric series and session rulings moved out of [docs/roadmap.md](../roadmap.md). Add new steering entries at the top; keep `docs/roadmap.md` forward-looking.

---

## Steering 47 (merge 326, `cdbdacf95e`, 2026-12-24)

Agent: /root/steering | Model: claude-opus-5-6 | Reasoning effort: high

Reviewed merges 278 to 326 with root stopped. Eight Opus 5.6 audits are in `.local/steering-47/audits/` (`A` to `E`, `J`, `L`, `N`). Seven fidelity passes over 25 ports were started and five stopped: they were the model that had already reviewed those ports, and the rule asks for one or two.

### Findings, by cost

- **Phase 2 was about to be closed over a gap.** Rust owns the storage of all 26 simulation pools and the map, but it reads the rail and road type tables through about 77 one-field services and the airport state machines through 16. #1227 closed without either, and no open issue held them. Now #1436 and #1437.
- **#1420 would have dropped the only observer of the animation step of NewGRF houses and rail stations,** with a body that says otherwise. Blocking comment on the PR. Of 66 retired cases sampled, 55 are still observed, three partly, eight lost; the losses are now on #1041 and #1042.
- **The checkpoint would have misled the next root.** Three runs shown as pending had passed, `enqueue` refuses two of the three finished PRs, 14 pairs of heads conflict where the roadmap named one, and housekeeping would have reclaimed the finished builds of open PRs after two idle hours.
- **`native` before the local build** was approved for ports likely to fail it and written down for all of them. Narrowed; the wider form is the user's to decide (about $0.06 a port).

### Pace and slot time

47 merges in root's session of 22.4 hours, no rollback.

| Merges | Running hours | Original lines retired, per merge / hour | Fork C++, per merge / hour |
| --- | ---: | ---: | ---: |
| 201 to 237 | 72 | 221 / 114 | −188 / −97 |
| 238 to 277 | 54 | 117 / 87 | −152 / −113 |
| 278 to 325 | 27 | 229 / 407 | −369 / −656 |

70% of this window's lines were save/load and script code, which is nearly used up, so the rate is no forecast for phase 4.

| Share of slot time | Steering 46 (12-22) | Merged ports now |
| --- | ---: | ---: |
| Editing | 19.1% | 18.4% |
| Builds, tests, simulations | 34.4% | 41.3% |
| Preflight, active | 21.4% | 9.5% |
| Waiting for a build slot | 2.4% (preflights only) | at least 8.7% |
| Review, CI and queue waits | 14.3% | 16.0% |
| Idle or parked | 5.6% | 3.5% |

- **More ports at once raising merges per hour is not shown.** From the second to the last stretch implementers rose 17% and merges per hour 115%, on a host already at 0 to 2% idle; tools fixes landed in between.
- **Several implementers on one order: not decided.** Seven PRs had partners. Their median size was 5,960 changed lines against 4,980 for the 17 without. By size, median minutes to merge were 171 against 181 (3,000 to 4,000 lines), 227 against 280 (4,000 to 6,500) and 317 against 257 (above). A fit on size and load gives 20 minutes more with partners, give or take 41. This review first read equal medians as no gain and deleted the section; it is back.

### Verdicts

- **#1170 closed.** Its line failed (passing median 486 s over 64 runs, line 380 s), but preflight fell from 21.4% to 9.5% of slot time and the wall time measured the host's load. **#1277 closed:** at most one records review on a port, none past three rounds.
- **Base-update reviews stay as they are:** 1 of 12 found a Major, and it was real.
- **Rule edits since Steering 46:** the two commits that cut 144 lines lost no standing decision. The limit of four implementers is the user's. Nine rules marked provisional had become settled unjudged; of those that could be measured, only the 380 s preflight line had failed.
- **CI:** $0.482 a merge against $0.730. 8 of 60 queue runs failed, four on races in tests or harness (#1430 and #1428 fix two).
- **Tools:** about 7,400 lines. #1377 (stacked queueing, 1,023 lines) and #1384 (726) show no saving yet.
- **Closed:** #669 (phase 3 has exited), #896 (delivered).

### Fathom cases

Five opened, four started: #1438 (local builds and tests, 41% of a port's slot), #1439 (whether Opus reviews miss defects, tested on defects already known), #1440 (test races that empty the merge queue), #1441 (work that loses its owner when an issue closes). #1442 (ports that collide) waits for #1438. The first report of this review started none, calling recurring faults known fixes.

### Fidelity and review yield

- **No reachable divergence** in #1365, #1375 and #1379 (old saves) or in #1368, #1372 and #1386 (scripts), about 18,400 changed lines; one unreachable difference in evaluation order. This is weak evidence, by the model that reviewed them.
- **Opus as PR reviewer raised 0.48 Majors per 1,000 changed lines (24 ports), Sol 1.55 to 1.68.** The PRs were larger and of another mix, so it proves no missed defect (#1439).

### Code health and speed

- Clippy diagnostics 5,076 to 4,334, rebound callees 37 to 4, callback slots 1,425 to 901. There are 555 new exports, 364 of them script API shims that go in phase 6.
- Speed against merge 311: −0.06% to +0.94%. The largest rise is generation, spread over industry map reads.

### Not covered

19 of the 25 ports reviewed on Opus got no fidelity audit here. The open drafts were skimmed, not read. No mutation run was made. Slot waits of 95 builds have no logs. Phase 4's drawing and settings plans were checked for size and order, not for design.

---

## Steering 46 (merge 277, `860be5a5cd` / `a6b35a945c`, 2026-12-22)

Agent: /root/steering | Model: claude-opus-5-6 | Reasoning effort: high

The full review of merges 238 to 277 that Steering 45 was not. The user: "i just ran a steer and the agent didn't fucking do the steer." Root was stopped. Nine independent Opus 5.6 audits (`A` to `I`) are in `.local/steering-46/audits/`.

**Why Steering 45 was thin:** the skill told it to answer the focus "noting which of steps 2–3 still run", which let a focus replace the review, and it took that day's navigation as a stand-in. The [skill](../skills/steer/SKILL.md) now says a focus sets the order only, and that the report names whatever was not done. Its audits ran on Sol by the role table; steering audits now run on Opus.

### Findings, by cost

- **Local compute is the largest cost:** builds, tests, simulations and preflight took 68% of slot time on 12-21 and 58% on 12-22, about 3,500 slot-minutes. 60 of 136 preflights failed. Fixes: #1350, #1349.
- **#1290 caused #1333, unrecorded until now.** Its `[profile.test] opt-level = 1` doubled the unit-test compile (Windows queue job 21.4 s, then 45.8 s on the next merge), pushed the first evidence test past CTest's 120 s and removed #1326, #1328 and #1330 from the queue. Linux stands at 46 to 74 s under the same limit.
- **The review cap promised to the user leaked:** #1328 took nine reports (the other 19 ports two to six), because base-update reviews are exempt. The 10 base-update reviews and the 5 records reviews after them found no Major. This review set the stop at seven reports; the user corrected it the same day to two rounds, three at most ([ADR 0059](../adr/0059-at-most-three-review-rounds.md)). #1340 items 6 and 7 enforce it.
- **#1337 could not have queued as its note said:** its last base merge needs a behaviour review.
- **Four ready entries were listed as waiting,** the phase-4 trigger was said to be about to fire (six items wait on nothing), and the `AfterLoadGame` remainder had no owner (#1351).
- **C++ fixtures:** tracked `tools/` C++ rose 346 lines, one new header per moved record.

| Share of slot time | Steering 44 | 12-21 | 12-22 |
| --- | ---: | ---: | ---: |
| Editing | 23.2% | 19.3% | 19.1% |
| Builds, tests, simulations | 24.6% | 46.9% | 34.4% |
| Preflight, active / waiting | 27.7% / 4.5% | 19.6% / 1.1% | 21.4% / 2.4% |
| Review, CI and queue waits | 15.9% | 9.5% | 14.3% |
| Idle or parked | 0.4% | 0.2% | 5.6% |

The labeller was rebuilt and counts local work before waits, so its waits read lower than Steering 44's. The mean slot per merged port fell from 250 minutes on 12-21 to 185 on 12-22.

### Verdicts

- **Rule edits.** Steering 45's "none loosened a user decision" was wrong. The user approved all 24 deletions of user-owned decision records on 2026-12-19, but four lost content the user was not told about. Restored: decide nothing about later phases ([planning](../planning.md#goal-and-phases)), what to ask the user ([AGENTS.md](../../AGENTS.md#who-decides)), and the free-runner trial undone on 2026-11-11 ([CI](../ci.md#runners-and-variables)), which root repeated on 12-22 without mentioning it. Not restored: one clause of 0012, that root does not check other agents' jobs.
- **The build-speed exception** is now limited to #1350, #1349 and #1348, leaves a port one slot under the limit of two, compares figures at one load and ends when the three close.
- **Fathom cases:** #1170 failed (485 s, line 380) and #1277 failed on its maximum (three on #1328 and #1311); both stay open with new lines. #1222, #1168, #1072, #1104, #1103, #1138, #1070 and #1073 held.
- **Reviewers of merges 238 to 255:** on #1282, #1283 and #1288 to #1291 the reviewing model had also written part of the change. The role table already forbids it; the port sessions had none in 167 spawns. No new rule.
- **CI:** $0.730 a merge against $0.843; the 22 port-session merges cost $0.841. No change raised spend by design. 4 of 44 queue runs failed, none on a defect in its PR. The median queue run rose from 11 to 19 minutes with the simulation shards on free runners.
- **Closed:** #498 (delivered by #1316), #598 and #599 (folded into #656 PR 5), #860 (complete).

### Fidelity and code health

- **The 16 ports Steering 45 left unread:** no divergence reachable in play, from a save the game writes or from a known NewGRF. Eight minor findings. By each audit's own count: 0.13 per 1,000 added lines (#1323, #1326, #1332, #1336, #1339), 0.24 per 1,000 changed (#1312, #1315 to #1317, #1325) and 0.48 per 1,000 added (#1313, #1314, #1318, #1319, #1327, #1335). The bases differ, so do not read a trend into them.
- **Two aborts on corrupt input** (an order count in a crafted save, a shift in a malformed NewGRF) are on #1040, a coverage gap on #1042, stale comments on #1340.
- **The eight Gemini refactors** (#1298 to #1301, #1305, #1308, #1310, #1311) changed no behaviour and lost no test.
- **Debt** fell or held. The boundary shrank: 1,425 callback slots from 1,847, 11,765 boundary lines from 12,341. Of the Rust added in the port sessions 54% is ported bodies and 40% tests.

### Speed

Counted at merge 277 ([roadmap](../roadmap.md#speed)): play saves 1.5% to 2.3% under the merge-235 anchors, TGP 0.27% over. The quiet speed pass the roadmap carried as owed is not: the changed libraries run nothing in the counted loops. A map descriptor rebuilt per query costs 2.9% on Opus and Grok (#565).

### Not covered

Slot time of the Gemini merges; most of the user's messages inside the phase 2, 4 and 5 tool threads of 12-20 and 12-21; who approved exempting item-scoped `#[expect(unsafe_code)]` from cleanup records; the drafts line by line; test and fixture code of the 16 ports; drawing speed; a repeat of the 1,030 CPU-second probe measurement.

---

## Steering 45 (merge 277, `860be5a5cd` / `2ec2fa0c3a`, 2026-12-22)

Agent: /root/steering | Model: claude-opus-5-6 | Reasoning effort: high

Reviewed merges 238 to 277 with root stopped. The user's focus: "i am open to breaking the '1 tool slot at a time' rule for the build speed improvements. they are sorely needed." Navigation at merge 277 had already checked the goal, phases, metrics and rate the same day, so this review did not repeat them.

### Build speed

- **The rule.** [Planning](../planning.md#selection) allowed one tools PR per stocktake interval, to stop a repeat of merges 238 to 255 (28 running hours, 3,289 tooling lines, no gain in pace). #1340 held that place, so #1348 and #1349 could not start. Build-speed PRs now run outside it, each with CPU-seconds measured before and after.
- **The host runs out of CPU.** On 2026-12-22 from 16:40Z to 17:30Z, with four implementers, `sar` shows 0 to 0.2% idle and load 17 to 32 on 8 threads.
- **Preflight's probe step costs 1,030 CPU-seconds:** 168 s on an idle host, a median 864 s under load in seven retained logs (six from #1337's worktree, one from #1341's). 108 of the 136 full preflights of the two port sessions got past the Rust checks and could reach it. Linking is about 40 of the 1,030, so a compile cache can reach nearly all of it. Split from #1340 as **#1350**, with the unit-test profile from #1348.
- **Local game builds are C++:** about 95% of the recorded step time in the four open port worktrees' last builds, against about 4% for the Rust archives. **#1349** is the larger saving and #1348's single archive a small one.
- **Ruled out by measurement:** more workers for the probe step (no idle CPU to use), a faster linker (1 CPU-second a link) and precompiled headers (20% a file, and they would cost the compiler cache). Splitting the crate was ruled out on #1348.

### Verdicts

- **#1170: sent back, cause found.** Passing median 485 s over 116 runs since #1280 (line 380 s), 727 s on 2026-12-22. Rust-check failures 77 s median and `--keep-going` 0 of 187 hold. Fix: #1350. Its new line is in CPU-seconds.
- **#1277: open.** 10 records reviews in 30 PRs (3.3 in 10, line 5), but three on #1328 (line 2). #1340 item 1 addresses that.
- **#1283 (#1278):** landed; #1077 closed, the `ship_yapf.rs` capacity checks relaxed, the `fiat-crypto` notice restored.
- **Merges 238 to 255:** they bought no net pace ([navigation log](navigation.md)); the batch rule that followed held, with two tools PRs in the next 22 merges.
- **Rule edits since Steering 44:** none loosened a user decision (**wrong**, and only part of the docs had been checked; see Steering 46). The deep check's move to phase 2's exit and medium implementation effort are the user's.

### Fidelity audit

Two independent `gpt-6.2-sol` (high) passes read the production diff of four phase-2 pool ports by Opus 5.6 line by line: #1328 and #1329 (engines, order backups), #1338 and #1331 (cargo, payments and road stops; objects). **No reachable divergence in 9,771 changed lines, and three minor findings (0.31 per 1,000, against 0.72 to 0.92 at Steering 44).** So the change of model and effort let no known defect through; four ports are too few to credit it with the lower rate.

- An allocation per named engine in the `ENGN` save and the destruction order of `OrderBackup`'s name and orders: both on #1340.
- The tile-loop fixtures miss a repeated visit of one object tile: on #1038.

Not covered: the other 16 ports since merge 237, and test, tool and probe code.

---

## Steering 44 (merge 237, `613e35c5f6` / `7caf364b98`, 2026-12-19)

Reviewed merges 201 to 237 (37 merges, 72 running hours) and root's sessions `6f44fe4c` (Dec 16–17) and `9e3f03c4` (Dec 18; 27 implementer PRs, `6,831.0` slot-minutes), with eight independent Gemini Helium (xhigh) audits (`A`, `B`, `C1`–`C5`, `D`) in `.local/steering-44/audits/`; full findings are in the Steering 44 commit message on `rust-migration`.

- **Merge 234–237 notes:** Merge 234 (`#1272`) fixed one Rust test, merge 235 (`#1273`) updated lint/CI/brief tooling, merge 236 (`#1274`, closing `#1266`) updated speed/report tooling and re-anchored the speed set, and merge 237 (`#1276`) registered Antigravity skills, with zero `src/` or `rust/` game-code change after merge 233 (`81e7d3f95f`).
- **Steering 43 rules held:** `0` shared-checkout detaches across 204/204 worktree spawns, `0` third-round plan reviews, `0.0%` `DEP-WAIT` (predecessor-merge rule moved into [docs/team.md](../team.md#ready-queue-and-pipelining)), `0/3` `mode: "auto"` in `9e3f03c4`, `#1223`/M1b exceeded speed targets by >4× at `−1,483.5M` Grok / `−1,459.5M` Opus Ir.
- **Slot time, preflight and paid CI (m201–m237, 27 implementer PRs / 6,831.0 slot-minutes):** Preflight #1 at `32.2%` overall (`33.3%` on 17 ports = `1,863.0 m`: `28.0%` active + `5.3%` slot-wait; 217 full runs since `#1225` took `39.1` job-hours, passing median `574.0 s`, Rust-fail median `434.5 s`), ahead of Builds `24.6%` (`24.1%` / `25.3%` incl. `BASE:BUILD` on ports), Editing `23.2%` (`24.4%` on ports), Queue `7.2%`, Review waits `4.8%`, CI waits `3.9%`, Speed counts `2.6%`, Base updates `1.5%`, Idle `0.4%` (`0` unregistered gaps `>= 60 s`) and `DEP-WAIT` `0.0%` (`0.1 m`, down from `3.0%`). `FIX` across all stages was `35.1%` overall (`22.8%` cleanup, `37.9%` on 17 ports; `FIX@S2` `14.0%`, `FIX@S3` `4.3%`). Blacksmith paid CI averaged **`$0.843/merge`** across m201–m237 (`$31.208 / 37`; `$0.849/merge` Dec 16–19; `$0.719` in Steering 43; `+$0.076/m` from bootstrap/workflow PRs and `+$0.053/m` from larger queue builds; `$0.000` paid macOS; `37/37` `CI_QUEUE_SAVES_CACHES` hits; [#896](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7864178683)).
- **Platform cadence history:** four consecutive cadences (`49832072327`–`50269441407`) stayed `unbuilt` after catch-up (`#1134`); the merge-231 cadence (`50375221189`) caught `#1267`'s macOS arm64 test bug (`#1271`, fixed in `#1272`, sibling queued in `#1278`). macOS CI was subsequently retired under [ADR 0044](../adr/0044-supported-targets-no-releases.md) in `#1281`.

### Fathom case verdicts (`#1067`)

- **Closed on its numbers:** **#1222** (first 10 re-checked PRs `42.6` unread lines vs `<= 46`; across all 25, closure-check fixes alone fell 70% to `29.6/PR` and `27.6/PR` on ports; escaped defects fell `32.1% -> 8.0%` with `0` game-state divergences; overall FIX `35.1%` vs `<= 38%`, ports `37.9%`). Closed watches `#1168`, `#1072`, `#1104` and `#1138` all held (`0` host-stopped jobs, `0` native freeze/probe escapes, `0` `ar` exit 9); `#1103` regressed (folded into `#1170`); `#1090`/`#1073` returned on ownership ports (opened as `#1277`).
- **Sent back and restarted:** **#1170** (preflight #1 at `33.3%` of port slots / `39.1` job-hours; passing median `574.0 s` vs `< 380 s` driven by `598–603 s` probes beside heavy Python gates and `#1255`'s `58 s` Clippy ratchet; `#1103` regressed to `434.5 s` via `29.7%` `--keep-going`, parallel `Force-warn` on shared `CARGO_TARGET_DIR`, and build slot taken before `RUST_CHECKS`; keep `#1171` `6/6` and `#1225`'s `0` `test-deep.py` fails).
- **Opened and started:** **#1277** (`19` records reviews across 17 Phase-3/2 ports = `11.2/10`, max `3` on `#1264`, `20` total incl. `#1232`; `FIX@S2+S3` = `18.3%` / `1,025.2 m` of port slots; `9/16` closure checks omitted `cleanup-acceptance`, `14/19` came from post-review `unsafe_code` edits with `2` real UB catches, `3/19` from retiring-owner wording churn on `#1264`, `1/19` from `#1270`'s stale-SHA rerun).
- **Sent back then superseded:** **#1134** (`4` consecutive unbuilt cadences across 14 since `#1165`; `13/29` catch-up crons drifted into `10:00–21:00 UTC` and off-peak runner acquisition fell to `56.5%`). Closed after macOS CI retired in `#1281` ([ADR 0044](../adr/0044-supported-targets-no-releases.md)).

### Direct corrections, issues and fidelity audit

- Opened **#1278** (seed items for merge-239 tools batch: `#1271` macOS arm64 test sibling in `ship_yapf.rs:1550`/`nodelist.rs:340`/`ship_yapf.rs:1558`, `#1257`'s dropped `fiat-crypto-0.3.0` notice footer, `#1077`'s diagnosed `tools/orphan-exports.py:229` fix, `#1230`/`#1264` escaped tool/probe defects, `#1245` `legacy_saves.py` checks, `#1258` `check-rust-workspace.py` skip gaps, `code-standards-inventory.py` test-module filter, minor fidelity hygiene).
- Recorded Phase 3's five untracked `tools/simulation/*-fixture.hpp` headers (192 code / 329 raw lines) and `windows-abi/sprite.inc` on [#736](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-7864178415), coverage gaps on [#1041](https://github.com/fetch-laboratories/openttd-rust/issues/1041#issuecomment-7864179388) and [#1042](https://github.com/fetch-laboratories/openttd-rust/issues/1042#issuecomment-7864179644), speed attribution on [#275](https://github.com/fetch-laboratories/openttd-rust/issues/275#issuecomment-7864179159), Blacksmith spend on [#896](https://github.com/fetch-laboratories/openttd-rust/issues/896#issuecomment-7864178683), and rule counts on [#939](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-7864178900).
- Fixed `docs/components/newgrf.md` (retired) (`check` skips Action 0x0C on `reload`) and moved the predecessor-merge dispatch rule into [docs/team.md](../team.md#ready-queue-and-pipelining).
- **Fidelity measured (5 ports, 29,367 changed lines, 100% prod diff read line by line):** **`0` reachable divergences (`0.00/1k`)** across Phase 3's first three ports (`#1244` 4,034 lines, `0.99–1.24/1k` minor; `#1246` 5,260 lines, `0.95/1k` merge / `0.76/1k` surviving; `#1245` 6,452 lines, `0.77–1.24/1k`), Phase 3's first Script API port (`#1247` 4,923 lines, `0.61–0.81/1k`), and Phase 2's first port (`#1267` 8,698 lines, `0.57–0.69/1k`, caught `#1271` sibling) — combined `0.72–0.92/1k` minor, holding Steering 43's `0.74–0.98/1k` baseline. Also verified `0` game-state divergences across the 6 user-authorized consultant PRs (`#1255`–`#1258`, `#1273`, `#1274`) and `0` genuine `#734`/`#735` debt regressions.

### Historical census & speed series (merges 200 to 237)

| Measured quantity | Merge 200 | Merge 227 | Merge 237 | Change since m200 |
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

Speed anchor history (re-anchored at merge 235 `674fbd1dbc` by `#1274`/`#1266`; profile `20261219T031417Z-3900818`, 203 observations, max 1-min load 1.08, 0 unheld processes, all 7 reference counts cached with `reference_measurements = 2`):

| Scenario | Candidate Ir (m210) | Candidate Ir (m227) | Candidate Ir (m235) | Wall ratio (m210) | Wall ratio (m235) | Pass mean |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| TGP | 2,639,876,300 | 2,658,087,426 | 2,636,486,014 | 1.1591x | 1.1335x | 1.1501x |
| Opus | 24,398,131,357 | 24,536,990,972 | 24,596,402,227 | 1.1978x | 1.2034x | 1.2096x |
| Grok | 23,347,080,220 | 23,500,213,288 | 23,562,970,531 | 1.2049x | 1.2091x | 1.2224x |
| P1996 | 4,211,126,485 | 4,230,324,089 | 4,223,936,386 | 1.2588x | 1.2585x | 1.2587x |
| P2000 | 6,937,992,025 | 6,988,890,642 | 6,963,032,665 | 1.2947x | 1.3022x | 1.2984x |
| P2016 | 12,836,488,737 | 12,929,544,026 | 12,909,209,661 | 1.2590x | 1.2534x | 1.2562x |
| Drawing (diagnostic) | 2,153,826,759 | 2,154,031,575 | 2,153,468,583 | 1.0046x | 1.0058x | 1.0052x |

### Closed cleanup-stage inventories (`#893` exited at merge 210)

`#893` closed on its [all-member deep check at merge 210](https://github.com/fetch-laboratories/openttd-rust/issues/893#issuecomment-7835102575) (no difference between games, no candidate fault). Steering 44 audited every delta from merge 215 to merge 237 and confirmed **zero genuine Rust-internal debt regressions**: all +62 missing comment lines were analyzer false positives, all +18 bare-integer sites were allowed `extern "C"` exports (13), `repr(C)` fields (3), test helpers (4, queued in `#1278`) or a `usize` array index (1), and all +3 functions over seven parameters were allowed positional `extern "C"` shims.

| Stream | Inventory | Merge 215 | Merge 227 | Merge 237 |
| --- | --- | ---: | ---: | ---: |
| `#734` | Rust files / lines of the game crates | 442 / 301,553 | 492 / 320,831 | 502 / 326,505 |
| `#734` | Explanatory comment lines missing inside matched ported bodies | 342 | 420 | 404 |
| `#734` | Bare-integer parameters and fields whose concept has a named type | 512 | 527 | 530 |
| `#734` | Transparent wrapper types / named constants | 471 / 3,754 | 491 / 3,973 | 495 / 4,012 |
| `#734` | Literal sites standing for a named value | 0 | 0 | 0 |
| `#734` | `#892` production runtime / compile-time `assert!` sites | 0 / 24 | 0 / 25 | 0 / 25 |
| `#735` | Functions over seven parameters (exports, helpers, commands) | 42 (42, 0, 0) | 45 (45, 0, 0) | 45 (45, 0, 0) |
| `#735` | `too_many_arguments` ratchet rows / `allow` sites | 27 / 4 | 0 / 4 | 0 / 4 |
| `#736` | Fork C++ evidence under `tools/` / `src/tests`, code lines | 14,714 / 4,731 | 15,015 / 4,671 | 15,432 / 4,513 |
| `#738` | Rule corpus lines, without `docs/workflow-lessons/` | 4,426 | 4,502 | 4,500 |

- **`too_many_arguments` and `semicolon_outside_block` note:** `#1255` rewrote `migration/clippy-debt.json` from a fresh measurement, clearing 27 stale rows whose functions had already gained argument structs before merge 215 (`World::clear_area`, `World::level`). The lint remains active at threshold 7 (verified on 2026-12-18). `#1273` (merge 235) dropped `semicolon_outside_block` because it contradicted `clippy::pedantic`'s `semicolon_if_nothing_returned` on multi-line unit `unsafe` blocks, leaving 2,103 rows / 7,005 diagnostics over six lints.
- **Completed tools batches:** merges 204–215 (`#1231`/`#1234`, merge 208), merges 216–227 (`#1261`/`#1262`, merge 229) and merges 228–239 (`#1266`/`#1274`, merge 236).
- **Closed issues:** `#168`, `#199` and `#500` closed (`#565`, `#717` and `#734` owned what remained).

### Archived session rulings & retired housekeeping paths

- **Root's rulings of 2026-12-18** are on `#1251`/`#1259` (suppression records under `expect`), `#1250`/`#1252` (seventh TTO engine field), `#1201`/`#1194` (third-PR order), `#1192` (PRs 4–6), `#638`, `#906` with `#656`/`#736`, `#1227`, `#1266`, `#1264` (third records review), `#1134` (red cadence) and `#716` (phase-2 plan).
- **Root's rulings of 2026-12-10/11** are on `#1172–#1178`, `#1190`, `#1196`, `#1213`, `#1216`, `#893`, `#669`, `#1192`, `#730`, `#1194`, `#573`, `#668` and `#1199–#1201`.
- **Paths released for housekeeping (moved off `docs/roadmap.md` so `housekeeping.py` no longer protects them):** `.local/worktrees/root-893-deep`, `.local/893/` (31 GB), `.local/worktrees/root-profile-merge210`, `.local/speed-pass/20261216-merge210-a9e33ee`, `.local/worktrees/root-stocktake-215`, `.local/stocktake-215/`, `.local/counts-1228/`, `.local/worktrees/root-profile-merge167`, `root-profile-merge155`, `root-profile-merge131`, `root-profile-merge119`, `root-speed-anchors-179`, `.local/stocktake-179/`, `.local/stocktake-167/`, `.local/stocktake-155/`, `.local/winddown-166/`, `.local/steering-39/`, `.local/steering-38/`.
