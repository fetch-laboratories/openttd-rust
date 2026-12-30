# Steering log

Archive of recent steering reviews moved out of [docs/roadmap.md](../roadmap.md). Add new steering entries at the top and keep the two latest; older reviews, inventories and rulings stay in Git history.

---

## Steering 49 (merge 469, `c27484351a` / `a0b043307c`, 2026-12-30)

Agent: /root/steering | Model: gemini-4-neon | Reasoning effort: xhigh

Reviewed merges 402 to 469 (68 merges: 43 porting/fathom merges 402–444 in root session `6f185b24` + 25 test-suite reset and Wave 1/2 overhaul merges 445–469) with root stopped and 0 open PRs. Seven fresh read-only Opus 5.6 (`high` effort) audits are in `.local/steering-49/audits/`: `A` (sessions, slot time, pace, `#1438`), `B` (rule edits, ADRs, standing corrections, `#1441`), `C` (CI, spend, reviews, `#1604`, `#1442`/`#1572`–`#1575`), `D` (post-overhaul test quality & real-gameplay signal), `E` (code debt, ready-queue plan freshness, housekeeping), and two line-by-line fidelity passes `F1` (`openttd-gui` window ports) and `F2` (drawing, Windows OS, network sockets) covering 12 PRs / 61,649 changed lines.

### Findings, by cost

- **CI waits tripled and became the #1 non-build cost (new fathom `#1661`).** Waiting on Quick and `native` jumped from `4.4%` (`~11 min/port`) to **`14.2%` (`~36 min/port`)** of fresh port slot time (Review/CI/Queue share doubled `12.4% → 23.8%`). Quick PR median rose `5.3 → 16.3 min`, `native` rose `11.4 → 21.8 min` (partly deliberate from `#1584` free Windows, median `14.7 min`, p90 `24.9 min`), and `Rust checks` was the critical path in **60 of 64 (93.8%)** merge-queue Full runs (`15.9 min` med, `max 24.9 min`, 1 timeout `52047680711`), with **`Check Rust feature powerset` taking `9m 19s` (~67% of the job)** — even on docs-only push `52814860419` (`20m 01s`).
- **Overdue cadences & hidden red push runs.** Platform cadence last passed at merge 435 (`52141763918`, 34 merges ago; missed 445, 455, 465) and stocktake at merge 442 (27 merges ago; missed 454, 466), while `ci.py cadence` still printed `"passed"` because it reads only the newest completed push run (also missing red push `52135433875` and timeout `52047680711`). Added overdue/all-push reporting to `#1604` and startup overdue-cadence check to `docs/skills/start-development/SKILL.md`.
- **Post-overhaul plan rot across ready Phase 5 issues.** Production identifiers held up across the 7 recent ready plans, but evidence sections rotted during `#1624`–`#1660`: 6 issues still register scenarios in `migration/harness-inventory.json`, 5 plans name deleted local scenarios, `#1515 PR 1` lost RTL graph coverage (`gui-graphs-right-to-left`), `#1513 PR 1b` / `#1447 PR 6b` lost the editor object picker (`gui-object-picker-editor`), `#1447 PRs 5 & 6b` planned 4 transparent/invisible variants that belong in `draw-tiles-transparent`/`draw-tiles-invisible`, `#1521 PR 2a` still ordered `music-external` (covered by `#1648`) and needs to sync `sound-console.cpp`'s `MidiFile` calls, and `#1199`/`#668` date from merge 181 (require planner re-reads before dispatch). Steering 49 correction comments posted on every affected issue.
- **Default test suite is sound after Wave 2; surrounding gaps placed.** `207` default scenarios (`1,696.2 s / 2,300 s`), `0` widened `MASKS`, `0` stale `memory-check.txt`/`memcheck.txt` names, all `world-*` promises genuinely exercised on the original, ADR 0015 compliant (41 SHA-256 pinned packages), and `0` new mock-based Rust tests or ratchets in Wave 2. Surrounding issues placed: `world-director-game/main.nut:194` throws `no place` in 120-month `--soak` runs (`#1604`); 16 removed scenario names remain cited in `#1038`/`#1039`/`#1041`/`#1042` plus 39 Phase 1–4 edge-case families from `#1637` (`#1042`); 19 unread `rail.*` counters (`witness.rs:231-254`, `#1604`); Silo 5's shard 3 (`114–117 s`) ends `4.8–6.4 min` before `Rust checks` (no recalibration needed now).
- **Stacked PRs dropped by GitHub merge queue 2/2 (`invalid_merge_commit` in 16 s on `#1613`, `#1620`).** Multiple merge bases ruled out; `#1604` updated for `ci.py enqueue` to wait for the PR ahead to land.
- **Host slow-command prompt caused the 2026-12-27 housekeeping-question incident (`6f185b24` 04:52Z).** Root deferred to the host's deletion-confirmation reminder over `docs/root-workflow.md:60` and copied it into 32/61 briefs. Explicitly authorized in `docs/root-workflow.md#housekeeping`.
- **Conflicting evidence prose & ephemeral sub-cent threshold fixed.** Moved `#1577`'s `<$0.005/run` threshold into [ADR 0008](../adr/0008-paid-ci-cost-needs-approval.md) before replacing `Latest steering actions`; removed conflicting mock-test lines in `docs/porting.md` and `docs/window-ports.md`. User settled ADR 0002's save scope at OpenTTD 14.x and 15.x, queuing pre-14.x Rust loader deletion for post-rewrite cleanup (`#1662`).
- **2026-12-28 OOM crash (`399fe6ab`) cost 7.9 h** from an unbounded 22 GB NewGRF debug log read into RAM; `#1630`'s 512 MiB per-file cap (`tools/simulation/game_launcher.py:34`) remains intact after `#1638`.

### Pace and slot time

Organic porting pace held steady (`960 orig lines/h` in root's stretch 408–444 vs S48's `956/h`), while local builds and tests dropped below 40% (`40.4% → 28.8–32.1%` merged, `41.7% → 32.2–36.1%` fresh; total local compute + slot wait fell `62.2% → 46.5%` merged, `63.6% → 50.0%` fresh).

| Stretch | Merges | Running h | Merges/h | Orig retired (per m / h) | Net fork C++ (per m / h) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 278 to 325 (S47) | 48 | 27 | 1.78 | +229 / +407 | −369 / −656 |
| 327 to 401 (S48) | 75 | 49 | 1.53 | +781 / +1,196 | −791 / −1,211 |
| **402 to 444 (S49 porting)** | **43** | **25** | **1.72** | **+469 / +806** | **−487 / −838** |
| 408 to 444 (root active porting) | 37 | 21 | 1.76 | +545 / +960 | −566 / −998 |
| 445 to 469 (S49 test overhaul) | 25 | 52 | 0.48 | +0.3 / +0.1 | −17 / −8 |

| Share of slot time | S48 merged | **S49 merged (30)** | S48 fresh | **S49 fresh (22)** | Wave 2 (9) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Editing | 19.7% | **19.6%** | 20.3% | **21.4%** | 21.4% |
| Builds and tests (`BUILD+STEP+PFPART`) | 40.4% | **28.8–32.1%** | 41.7% | **32.2–36.1%** | 22.9% |
| Simulations (`SIM`) | 3.8% | **4.3–5.5%** | 3.9% | **4.3–5.1%** | 8.0% |
| Preflight, active | 8.8% | **7.5%** | 8.7% | **7.2%** | 14.1% |
| Waiting for a build slot | 9.2% | **1.4–5.9%** | 9.3% | **1.6–6.3%** | 0.0% |
| Review, CI and queue waits | 12.4% | **23.8%** | 11.5% | **22.7%** | 32.1% |
| Idle or parked | 2.9% | **5.7%** | 2.6% | **2.8%** | 1.5% |

*(Ranges reflect 85% of build logs removed by housekeeping; total local compute + slot wait is unaffected and dropped 13.6 pts on fresh ports. Added slot-wait JSONL logging to `#1604`.)*

### Verdicts

- **Closed `#1438`:** speed counts dropped `19 → 1` pre-cutoff (`0` post-cutoff); BUILD share fell below 40% (`28.8–32.1%` merged, `32.2–36.1%` fresh); all 11 side `base-*` worktrees (`9.5–12.5%` waiting share) were required base-scenario evidence builds, not speed counts.
- **Closed `#1572`:** after `#1585`, `probe_cpu_seconds` median fell `1,077.5 → 221.0 s` (`n=122`, −79.5%) and `>800 s` share fell `62.5% → 2.5%` (`3/122`). Fail rate `36.0% → 24.5%`; slot wait `4.20 h → 0.41 h`.
- **Closed `#1573`:** `0` Windows/Dedicated/MSVC-annotation queue removals and `0` `CI platform` runs across 62 merges after `#1584`; free `windows-2022` caught 3 Windows defects pre-queue (`#1602`, `#1611`, `#1623`) at `$0` paid.
- **Closed `#1574`:** `0` real reviews past round 3 across 64 merges after `#1582` (`#1589`'s `Past the limits: 1` is a `review_start.py` merged-PR diff bug, filed on `#1604`); `0` shrink-only records reviews; `#1605` & `#1639` closed remaining holes. Port override rate fell `53.6% → 43.3%` (`13/30`, of which `9/13` are base merges).
- **Closed `#1575`:** over `9,898` Bash calls after `#1580`, foreground waits fell `19.7 → 0.20/1k` (2 runs within 9 min of merge), workaround forms `1.62/1k` (`13` real polling; `read -t`/`tail --pid` added to `#1604`), 4-implementer limit full through waits `<= 8.0 min` (was `123 min`, bar `20`). Stop-hook refusals fell `49% → 26%` (`0` host kills).
- **Kept `#1442` open (between bars):** `9/35` (`25.7%`; `9/30 = 30.0%` porting) took 2+ base merges (down from `33/61 = 54.1%`; peak-load median `4.5 → 2.0`). Re-check after next ~30 concurrent ports.
- **Sent `#1441` back:** Watch (b) held (`0` real overrides), but Watch (a) crossed `>=1` PR-body loss (`#1595` `openttd_rust_gui_bind` named closed `#1400` under `Stays in C++` + live cleanup record; `#1652` trivial `rails.py` comment; `#1447` PR 4b `GetOtherBridgeEnd`; `#736` `#1400` row). Root cause: nothing checks records/`#736`/`Stays in C++` when a holder closes.
- **Closed cases rechecked:** `#1440`, `#1072`, `#1104`, `#1138`, `#1168`, `#1070` all held (4 protocol harness races returned and were fixed in `#1623`/`#1627`/`#1636`; last 16 queue runs all passed).
- **Standing corrections & rule edits:** Phase 2 closure, partners removal, `#1576`, `#1568`, `#1586`, `#1577`, and early-`native` rules all held. Roadmap commit discipline slipped a third time (`50` commits in `43` merges; `17` only recorded merges/dispatches → removed live PR table from roadmap and tightened `start-development/SKILL.md`). Rule corpus grew `+56` lines / `+3,125` words (`+7.5%`); pruned sediment in `team.md`, `speed.md`, `planning.md`, `porting.md`, `window-ports.md`.
- **CI:** **`$0.347/merge`** (`$23.584` across 251 paid jobs / 68 merges: `$0.361` porting, `$0.322` test overhaul — down from `$0.446` S48, `$0.482` S47, `$0.730` S46). `69/75` queue runs passed (`8.0%` fail vs `10.3%` S48; 5/6 failures were pre-existing harness races, all fixed; median `15.3 min` vs `12.7 min`).

### Fidelity and review yield

- **PR reviews (`gpt-6.2-sol` default, 186 reports + 11 pre-window Neon):** on 27 Sol-reviewed ports (`144,992L`), Sol raised **1.41 Majors/1k** (Behaviour `0.47/1k`, Porting `0.94/1k`) vs Neon's `0.36/1k` in S48; `20/30` (`67%`) ports used 3 rounds. 23 `gpt-6.3-astra` plan reviews raised `3.26` Majors/plan.
- **Two read-only Opus 5.6 fidelity passes (12 PRs, 61,649 changed lines, 33,180 added `.rs` lines; note same model family as implementers, independent of Sol PR reviewer):**
  - `F1` `openttd-gui` window ports (`#1610`, `#1611`, `#1614`, `#1615`, `#1617`, `#1620`; 34,344 chg, 19,769 `.rs`): **0 reachable divergences, 0 Majors**, 6 Minors (`0.17/1k` chg: 1 unreachable OOB guard, 5 stale/misplaced comments).
  - `F2` drawing, Windows OS, network sockets (`#1598`, `#1603` + `#1655`, `#1621`, `#1622`, `#1623`; 27,305 chg, 13,411 `.rs`; 100% of house/bridge tables & sprite constants script-verified): **0 reachable divergences, 0 Majors**, 4 Minors (`0.15/1k` chg: 1 test-fixture hash check gap, 2 stale `//!` docs, 1 missing `SAFETY` comment). Confirmed `#1655` fixed a test-fixture UAF, not a game bug.
  - **Combined:** **0 reachable divergences (`0.000/1k`)**, **0 Majors (`0.000/1k`)**, **10 Minors (`0.162/1k` chg vs S48 `0.48/1k`)**.

### Code health and speed

- Original C++ retired `58.56%` (`166,524 / 284,355`); fork C++ census `153,511` (upper bound `154,150`); exports `2,115`, callback slots `540`; rebound callees `2 → 0`; `0` new `#[allow(unsafe_code)]` across 118 new `.rs` files; Clippy debt `1,168 / 3,156`; Ruff debt cut `170 / 4,795 → 106 / 2,101`; missing comments `181 → 233` (`+52` across porting, `0` in test overhaul); `openttd-gui` crate boundary verified one-way; Phase 4 exit confirmed.
- Merge-469 Callgrind (`a0b043307c`, `6/6` equal, `.local/steering-49/speed-469/`): TGP `−4.49%` (`1.112x`), Opus `−9.15%` (`1.026x`), Grok `−8.82%` (`1.025x`), P1996 `−6.57%` (`1.096x`), P2000 `−7.07%` (`1.060x`), P2016 `−8.91%` (`1.036x`) vs merge-235 anchors (all 6 improved candidate/original ratio vs merge 442).

### Not covered

Fidelity passes `F1`/`F2` ran on Opus 5.6 (same model family as implementers) and did not audit earlier 402–444 ports (`#1567`, `#1571`, `#1590`–`#1593`, `#1600`–`#1602`, `#1607`, `#1609`, `#1612`, `#1616`) line-by-line; Windows-only paths (`windows-sys`) were read against code, not executed locally; no wall-clock speed pass or mutation run was executed (all Callgrind counts sit 4.5%–9.2% below anchors); Wave 1 PRs (`#1638`–`#1642`) and the overnight remediation session (`#1633`–`#1636`) were not slot-time labelled; fathom threads for `#1661` and `#1441` were opened/sent back on `#1067` and not launched during handoff; `/start-development` was held per user handoff constraint.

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
