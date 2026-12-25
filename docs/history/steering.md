# Steering log

Archive of recent steering reviews moved out of [docs/roadmap.md](../roadmap.md). Add new steering entries at the top and keep the two latest; older reviews, inventories and rulings stay in Git history.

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

Four opened, three started: #1438 (local builds and tests, 41% of a port's slot), #1440 (test races that empty the merge queue), #1441 (work that loses its owner when an issue closes). #1442 (ports that collide) waits for #1438. The first report of this review started none, calling recurring faults known fixes.

### Fidelity and review yield

- **No reachable divergence** in #1365, #1375 and #1379 (old saves) or in #1368, #1372 and #1386 (scripts), about 18,400 changed lines; one unreachable difference in evaluation order. This is weak evidence, by the model that reviewed them.
- **Opus as PR reviewer raised 0.48 Majors per 1,000 changed lines (24 ports), Sol 1.55 to 1.68.** The PRs were larger and of another mix, so it proves no missed defect.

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
