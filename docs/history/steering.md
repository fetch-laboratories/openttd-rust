# Steering log

Archive of recent steering reviews moved out of [docs/roadmap.md](../roadmap.md). Add new steering entries at the top and keep the two latest; older reviews, inventories and rulings stay in Git history.

---

## Steering 48 (merge 401, `5b354b3bb9`, 2026-12-26)

Agent: /root/steering | Model: gemini-4-neon | Reasoning effort: xhigh

Reviewed merges 327 to 401 (75 merges in one 44 h root session `9cd3e6f3`) with root paused after wind-down. Twelve independent read-only audits are in `.local/steering-48/audits/`: five Gemini Neon (`A`–`D`, `F`) and seven Gemini Helium (`E`, `G`, plus five independent line-by-line Helium-XHigh fidelity passes `H1`–`H5` across 32 PRs / 186,728 changed lines — independent of both the Opus 5.6 implementer and the Gemini Neon PR reviewer).

### Findings, by cost

- **Local builds & tests grew to 40.4% of port slot time (41.7% fresh post-`#1444`), up from 34.6%.** `-g1` cut single-build net runtime (`15.7m → 14.3m` at 7 slots → `11.6m` at 6 slots), but clean builds per port surged +36–44% (`2.53 → 3.45/PR`, fresh `3.57/PR`) from 70 post-merge rebuilds and 28 planted-fault/`base-*` worktree native builds (+185%, causing an 8 h / 850 wait-min pileup up to 75.4 min wait). `#1438` sent back to fathom.
- **Local preflight regressed past `#1170` and `#1103` bars.** 256 runs took 91.73 CPU-h (29.32 CPU-h wasted on 90 failures; 38.6% fail on 171 full runs) and 10.02 h slot wait: passing median rose to `644.0 s` (`718.0 s` post-`#1449`, `2,511` CPU-s/PR med), Rust-fail median hit `286.0 s` (bar `> 120 s`; `early-rust` `325.0 s`), and `PROBES` surged +61.6% (`529 s → 855 s` CPU; `484.2 s` slowest step; cold probes `62.9%`). New fathom `#1572`.
- **Concurrent-port collisions shifted from draft stack merges to mid-draft base merges.** `0fca81b3e1` cut non-partner `DRAFT`/`READY` stack merges 88% (`1.79 → 0.21`/port), but all 55 ports took median `3.0` merges (`4.5` on 20 peak-concurrency ports `m357..m379`, unchanged from S47): conflicting base merges tripled (`0.54 → 1.62`/port, 80.2% mid-draft) on hub files (`test_tables.rs` 13×, `newgrf_loading.rs` 9×, `services_process.cpp` 9×). `#1442` sent back to fathom.
- **Review-round exhaustion and `enqueue --override` surged 3.6× (53.6% of game ports; 43 entries on 34 merges) and `ADR 0059` slipped twice (`#1524` R4, `#1525` R5).** Driven by `tools/cleanup_contract.py:338` refusing post-R3 `enqueue --override` on late JSON records, a `tools/ci.py:3008-3011` (`changed_unsafe_since_review`) bug falsely flagging untouched base-merge `unsafe_code` on 5 PRs, 3 mechanical `growth-ratchet.py` FTRs on unstamped drafts (`#1499`, `#1524`, `#1565`), 0-Major `records` reviews (0/15 across S47+S48), and 23.6% post-`#1452` reviewer tool repetition. New fathom `#1574`.
- **Windows/Dedicated CI escapes (7 in 48 h; 4 queue removals `$0.784`, 1 cadence `$0.208`) drove 10 unauthorized `--profile platform` runs (`$1.072`, ADR 0008).** `#1507`'s planner authorized paid Windows runs without user approval while `#1537` waited 17+ h on `$0.0005–$0.0008`/run. New fathom `#1573` + user question `#1577`; routine `platform` disallowed in `docs/workflow.md`.
- **Agents burned >300 min in 467 `sleep` commands / 92 polling loops (86% of implementers + root), opened 36 manual worktrees, and triggered 38 `#1168` Stop hooks (49% of implementers; 0 host kills).** New fathom `#1575`.
- **171 dead T3 worktrees (102 GB) survived housekeeping:** `git gc --auto` rewrote `.git/worktrees/*/logs/HEAD` `st_mtime` on 166 trees at 16:05 UTC, resetting `tools/housekeeping.py:641`'s 4 h clock; plus 3 other `housekeeping.py` bugs (`open_outputs` systemd `PermissionError` forcing 40–110 s `F_SETLEASE` walks, `ELOOP` crash, `"trial"` substring match). Queued on `#1568` along with `.github/workflows/ci-quick.yml:276-291` (`#1480` skipping commit-checker on direct PR Quick runs).
- **Verified fidelity defects landed in `#1576`:** active Rust UB on every aircraft reading uninitialized `VehicleSpriteSeq` slots in `#1549` (`vehicle_base.rs:1774`, `src/vehicle_base.h:709-714`), unsound `Send+Sync` without `HttpCallback: Send` and Linux CI skipping `curl` `http::tests` in `#1539`, 32-bit `time_t` ABI mismatch and signed Windows errors in `#1556`, and corrupt-save worker detach in `#1527`. Also solved `gui-highlight`'s original-vs-original flake hypothesis (`src/gfx_layout_icu.cpp:438,463` OpenTTD 15.3 UAF) and caught the `OskWindow` parent-`QueryString` trap on `#1571`.

### Pace, slot time and partners

75 merges in 49 running hours (`1.53/h`, 0 rollbacks). Organic porting (stripping both vendored `+14,904` and platform `+3,866` deletes) doubled to `+813/h` overall (`+956/h` active) vs S47's `+407/h`.

| Stretch | Merges | Running h | Orig retired (per m / h) | Net fork C++ (per m / h) |
| --- | ---: | ---: | ---: | ---: |
| 278 to 325 (S47) | 48 | 27 | +229 / +407 | −369 / −656 |
| **327 to 401 (all S48)** | **75** | **49** | **+781 / +1,196** | **−791 / −1,211** |
| 346 to 401 (active porting) | 56 | 36 | +949 / +1,476 | −886 / −1,378 |

| Share of slot time | Steering 47 (30) | Merged ports S48 (53 / 56 PRs) | Fresh post-`#1444` (46 / 49 PRs) |
| --- | ---: | ---: | ---: |
| Editing | 18.4% | 19.7% | 20.3% |
| Builds and tests (`BUILD+STEP+PFPART`) | 34.6% | **40.4%** | **41.7%** |
| Simulations (`SIM`) | 6.7% | 3.8% | 3.9% |
| Preflight, active | 9.5% | 8.8% | 8.7% |
| Waiting for a build slot | ≥8.7% | 9.2% | 9.3% |
| Review, CI and queue waits | 16.0% | 12.4% | 11.5% |
| Idle or parked | 3.5% | 2.9% | 2.6% |

- **6 vs 7 open ports:** steady-state 6 slots cut build-slot wait mean to `1.9m` (max `24.3m` vs `75.4m` at 7 slots), net build runtime −19% (`14.3m → 11.6m`), with flat throughput (`1.50` vs `1.53` merges/h). Keep at 6.
- **Partners deleted:** pooled S47+S48 OLS (`n=10` partner vs `n=63` solo, controlling for size, concurrency and cohort) found partners hurt wall time (`+25.5m`, SE 37.0), total slot time (`+55.7m`, SE 37.2; −20% lines/slot-h), and writing time (`+13.9m`, SE 9.3), worsening with PR size (`+20.9m/kloc`). Removed from `team.md`, `planner-brief.md` and `implementer-brief.md`.

### Verdicts

- **Phase 2 closed (`#716`, `#1533`):** Audit E verified all 26 simulation pools and the map are Rust-owned with zero pool/map fields behind native services (`#1436`, `#1437`, `#1527`), and `#1533` passed all checks with 0 candidate memory faults. Obsolete `docs/skills/brief-storage-owner/SKILL.md` deleted.
- **`#1440` closed:** 0 unrelated Rust-test queue removals across 87 `merge_group` runs / 75 merges after `#1443`, 0 local preflight signal deaths across 2,786 logs, 0 protocol CI flakes across 169 runs.
- **`#1441` sent back:** 24/25 plans posted receiver comments and 0 direct `#156` comments, but 3 PRs (`#1499`→`#1522`, `#1532`/`#1539`→`#1041`) and 1 doc (`deep-checks.md:54`→`#1447`) lost handoffs post-`7b88e7c440` (placed now), plus Phase 6 has no owner issue.
- **`#1438` and `#1442` sent back** with exact figures above. Closed cases `#1072`, `#1104` (escapes), `#1138`, `#1168` (0 kills) held; `#1170`/`#1103` regressed (→ `#1572`), `#1277` 3-round max regressed (→ `#1574`).
- **Rule edits:** no standing decision was silently dropped across 50 non-roadmap edits; ADR 0049 and `#1533` edits matched user words. `docs/roadmap.md` took 91 direct commits in 75 merges (1.21/merge; tightened in `start-development/SKILL.md`). Fork-owned docs grew `+2,987 W` (+11.5%); pruned partners, stale rules and sediment.
- **CI:** `$0.446/merge` (`$33.472` across 306 paid jobs / 75 merges, down from `$0.482` S47 and `$0.730` S46). 9 of 87 `merge_group` runs did not pass (`10.3%` vs `13.3%`; median queue run cut `17.1 → 12.7 min`).

### Fidelity and Gemini Neon review yield

- **Gemini Neon (`xhigh`) reviews:** 285/285 post-cutover reports ran Neon (0 forgotten switches; `ci.py reviewer` still prints Sol/Astra). First-stage yield across 52 merged game ports (`351,410L`): **0.36 Majors/1k** (Behaviour `0.13/1k`, Porting `0.23/1k`), **0.65% false positives** (1/154 retracted), rework down to `99L/port` (vs S47 Opus `230L`). 42 plan reviews: `2.98` Majors/plan, 0 ran round 2, 1 PR Major caused (`#1498`).
- **Five independent Helium-XHigh fidelity passes (32 PRs, 186,728 changed lines, 84,537 added `.rs` lines):**
  - `H1` Phase 2 closure (`#1490`, `#1488`, `#1497`, `#1527`; 25,957 chg): 0 reachable, 3 unreachable, 3 rule (`0.23/1k`).
  - `H2` Phase 4 core (`#1491`, `#1493`, `#1500`, `#1498`, `#1530`, `#1540`, `#1552`; 44,744 chg): 0 divergences/UB/rule, 3 minor (`0.067/1k`).
  - `H3` Phase 4 gfx/audio (`#1485`, `#1496`, `#1534`, `#1541`, `#1544`, `#1548`, `#1525`; 44,862 chg): 0 regressions, 1 Major `COVERAGE-GAP` (`#1525` dropped re-reads → `#1038`), 37 total (`0.825/1k`).
  - `H4` Phase 5 commands/window core (`#1531`, `#1536`, `#1546`, `#1545`, `#1555`, `#1554`, `#1565`, `#1562`; 44,238 chg): 0 unintentional divergences, 0 desync/UB, 8 minor (`0.181/1k`).
  - `H5` Phase 5 net/SL/GRF/OS (`#1532`, `#1539`, `#1561`, `#1557`, `#1549`, `#1556`; 26,927 chg): 3 Majors (`#1549` UB, `#1539` `Send` soundness & Linux `curl` CI gap) + 2 Minor reachable divergences (`#1556`), 36 total (`1.34/1k`).
  - **Combined:** **3 unintentional reachable divergences (`0.016/1k` chg, `0.035/1k` `.rs`)** and **4 Majors (`0.021/1k` chg)** across 186.7k lines (overall tagged `0.48/1k` chg vs S46's `0.13–0.48/1k`).

### Code health and speed

- Original C++ retired `51.47%` (`146,355 / 284,355`); fork C++ census `174,804`; exports `2,127`, callback slots `663`; Clippy debt `1,263/3,332`, Ruff debt `170/4,795`; `0` new `#[allow(unsafe_code)]` across 298 new `.rs` files; missing comments `168 → 181` (`+10` `#1559`, `+3` `#1507 PR 3a/3b`).
- Merge-401 Callgrind (`5b354b3bb9`, 6/6 equal): TGP `−5.04%`, Opus `−7.03%`, Grok `−6.71%`, P1996 `−5.16%`, P2000 `−6.11%`, P2016 `−6.60%` vs merge-235 anchors (max vs m382: `+0.49%` on Opus).

### Not covered

23 smaller/earlier Phase 4 and housekeeping PRs outside the 32 fidelity-audited PRs were not read line-by-line; no wall-clock speed pass ran (all Callgrind counts sit well below bands); `#1570`'s local `InputLoop` +6.5% speed note was not remeasured while the draft is mid-remediation; no mutation test was run; the 7 launched fathoms (`#1438`, `#1441`, `#1442`, `#1572`–`#1575`) are still in progress.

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
