# Steering log

Archive of recent steering reviews moved out of [docs/roadmap.md](../roadmap.md). Add new steering entries at the top and keep the two latest; older reviews, inventories and rulings stay in Git history.

---

## Steering 50 (merge 520, `392eaef923`, 2026-12-31)

Agent: /root/steering | Model: gemini-4-neon | Reasoning effort: xhigh

Reviewed merges 470 to 520 (51 merges in 24 running hours in root session `41b43fc3`: 25 game ports, 13 standalone `*-s` scenario PRs, 13 tools/fathom/fix PRs) with root paused after wind-down and 2 green ready PRs (`#1724`, `#1725`). Eight fresh read-only Opus 5.6 (`high` effort) audits are in `.local/steering-50/audits/`: `A` (sessions, slot time, pace, `#1442`, worktrees), `B` (rule edits, S48/S49 verdicts, `#1441` Round 3, rule corpus), `C` (CI spend, `#1661`, scenario PRs, failed runs, reviews, `#1705`/`#1710`, closed cases), `D` (test quality & real-gameplay signal — all 84 new/changed `gui-*` scripts executed on original), `E` (code debt, `#1724`/`#1725`, ready-queue plans), `S` (speed attribution & `#275`), and two line-by-line fidelity passes `F1` (networking, OS/crashlog, music, OpenGL) and `F2` (Phase 5 windows & tile drawing) covering 14 PRs / 96,963 changed lines (`38,658` added `.rs`), plus a fresh merge-520 Callgrind baseline (`.local/steering-50/speed-520/`).

### Findings, by cost

- **CI waits & paid Windows spend rose +21% (`#1661` sent back, Round 2 launched).** Paid Blacksmith spend rose `$0.347 → $0.420/merge` (`$21.424` across 196 jobs / 51 merges; queue Windows `$0.133 → $0.170`, plus 6 cadence runs `$1.76`). `Check Rust feature powerset` crossed its `>240 s` watch bar (**`289 s` median**, `9/10 > 240 s`, `Rust checks` last in `24/52` queue runs; 41 checks run even on non-Rust PRs), while **free Windows in `native`** is now the #1 wait (`44/49` runs, **`414` min added**, median `18.3 min` vs `14.7`). Source-list edits to `src/CMakeLists.txt` triggered full Windows build-rule checks (`ci-windows.yml:328`) on 11 PRs (**`+5.1` paid min / `~$0.08` per queue run**, **`+9.7` min / `126` min critical-path wait on `native`**), and 10 pure-Python `*-s` PRs paid **`$1.392`** + `65` min `native` wait + `700` free job-min. Fathom `#1661` Round 2 targets all four and can fold `#1719`'s `elrail` images (`8464a1cb52`).
- **Concurrent-port collisions, root merge-order parking & `gui_api.rs` conflicts (`#1442` sent back, Round 3 launched).** Real ports hit **`11 of 25 (44.0%)`** taking 2+ base merges (`11/21` pre-`#1715`, `0/4` post-`#1715`), crossing the `>=40%` bar (the old watch command counted 5 non-port tools PRs). Finished ports parked **`515` min (`9.9%` of port slot time)** waiting for root's merge-order lines (`#1671` alone parked `261` min across 6 order-change messages). Of 18 extra base merges, **8 had no conflict at all**, **6** came from `*-s` PRs, **5** conflicted only with PRs `ci.py state` already named, **8** were ordered by root, and only **2** were unnamed drafts (disproving S49's draft-widening hypothesis). All **4** post-`#1715` port merges (`#1717`, `#1718`, `#1724`, `#1725`) still conflicted in `gui_api.rs`.
- **Build-slot contention doubled to `8.6%` (`935` wait-min across `155` waits; new fathom `#1727` launched).** `migration.py simulate` unconditionally takes a full build slot (`tools/migration.py:931,1087`) even on no-op builds (`*-s` PRs spent **`15.8%`** waiting for a build slot), accounting for **`86` waits / `569.0` min (`60.9%` of all slot wait)**. One stocktake pile-up (m481 Callgrind profile beside 7–8 open ports, `02:50–05:01Z`) drove **`458` min (`49%`)** (`199` vs `21` wait-min/h), after which root held open ports at `~4` for 12 straight hours (`58.4%` pre-pause unused capacity; ready queue thinned to 3 `-s` plans with `9+` unblocked entries unplanned → refill raised `2 → 4` in `docs/team.md`).
- **Review-round exhaustion & overrides climbed (`22/26 = 85%` ports hit 3 rounds; new fathom `#1729` launched).** Up from `67%` in S49: only `5/81` Stage-1 reviews were clean (`1.25 Majors/1k`: `0.86` porting vs `0.39` behaviour), **`28/77 (36%)`** post-R1 reviews still returned findings, and **`14/26` ports (`54%`, 19 entries on 16 PRs)** needed `enqueue --override` (`10` base merges, `6` late fixes). Mechanical gaps: `code-standards-inventory.py` ignores `openttd-gui`, orphaned `src/rust/*_ffi.h` comments recurred (`4×` S49 + `2×` S50), `rounds()` miscounts root's reports as ADR 0059 breaches, and `#1724`/`#1725` block plain `enqueue` on post-recheck `Debug`/import commits.
- **Housekeeping & artifact lifecycle failures (`PR_LIST_LIMIT` broken, `44` stuck worktrees, `5` lost stocktake Callgrind baselines; new fathom `#1728` launched).** `PR_LIST_LIMIT = 1000` (`tools/housekeeping.py:73`) broke at `1,075` PRs (dry-run timeouts); `44 of 81` worktrees (`28.5 GiB`) can never be released (`9` detached `19.0 GiB`, `20` `no PR; unmerged`, `12` dirty, `2` nested, `1` locked); `5` consecutive stocktakes (m442, m481, m493, m505, m516) lost raw `callgrind.out` baselines (`docs/root-workflow.md` updated to copy them out); root ran all 12 housekeeping rounds itself instead of the routine agent.
- **Unread coordinator failure `52937948854` solved & harness/tools items placed on `#1719`.** Local port collision (`EADDRINUSE` on `127.0.0.1:58174` in `coordinator-protocol`, reproduced locally, `accept()` ignoring connect-failure log for 60 s); `enqueue` joined-tree check runs `cargo check` without `ruff` (cost `#1698` + `#1695` = `$0.400`); `ci.py failures` hides failures passed on rerun; `crash_log.py:275` `--self` strips `libpng` on one side only; `memory-check.txt` omits all 76 new `gui-*` scripts; `3` unincluded dead headers (`screenshot.h`, `tile_loop_cursor.h`, `pathfinder_type.h`); `7` new mock-based state tests (`#1671`, `#1689`).
- **Corrections landed directly:** closed `#1523` (`owed 1523` verified; fixed `docs/design/world-state.md:59`, `#1448`, `#1502`); corrected Navigate's false report on `tools/migration/windows-abi/{house,house_definition,override_sound}.inc` (all 12 `.inc` files are compiled via `tools/generate-abi.py:1641`), `#3` status-comment staleness, and `−0.16%` sign; added `#1518 PR 3` (~1,436 lines) to `#1726`; posted plan corrections on `#1522` (PR 2b `state_frame_end`), `#1515` (PR 3 drop `DrawArrowButtons`), and `#1521` (PR 2b DirectMusic note); cleaned all 16 stale removed scenario citations on `#1038`–`#1042` and marked stray `#3` comments superseded; pruned rule corpus `−748` words (`45,235 → 44,487` W).

### Pace and slot time

Organic porting hit a new high (`+1,181` orig/h, `2.12` merges/h, `0` rollbacks); CI wait dropped `14.5% → 10.2%`, while build-slot wait (`8.6%`) and merge-order parking (`8.4%`) grew.

| Stretch | Merges | Running h | Merges/h | Orig retired (per m / h) | Net fork C++ (per m / h) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 327 to 401 (S48) | 75 | 49 | 1.53 | +781 / +1,196 (~+813 org.) | −791 / −1,211 |
| 408 to 444 (S49 root porting) | 37 | 21 | 1.76 | +545 / +960 | −566 / −998 |
| **470 to 520 (S50)** | **51** | **24** | **2.12** | **+666 / +1,415 (+1,181 org.)** | **−722 / −1,533** |

| Share of slot time | S49 merged (30) | **S50 merged (38)** | **S50 ports (25)** | **S50 `*-s` PRs (13)** |
| --- | ---: | ---: | ---: | ---: |
| Editing | 19.6% | **21.8%** | 16.6% | 45.4% |
| Builds and tests (`BUILD+STEP+PFPART`) | 28.8–32.1% | **28.3%** | 29.2% | 24.2% |
| Simulations (`SIM`) | 4.3–5.5% | **3.4%** | 3.4% | 3.3% |
| Preflight, active | 7.5% | **10.0%** | 10.3% | 8.5% |
| Waiting for a build slot | 1.4–5.9% | **8.6%** | 7.1% | **15.8%** |
| Review, CI and queue waits | 23.8% | **18.5%** | 22.0% | 2.8% |
| Idle or parked | 5.7% | **8.4%** | **10.3%** | 0.0% |

### Verdicts

- **Closed `#1441`:** Round 3 (`#1668`, `f21713c860`) held across all 14 post-m471 closes (`0` close-time losses; `12/14` had `Owed:`, 2 had nothing owed; `0` overrides skipping Stays refusals; `#1663`'s 3 faces predated `#1668` on its branch; all 20 `#1447` console faces placed on `#736`, two `#3` rows placed on `#1719`, `#736`'s `#1400`/`#1393` rows fixed). Reopen if a non-Claude close or PR containing `f21713c860` loses work.
- **Sent `#1661` and `#1442` back** (and launched both plus `#1727`, `#1728`, `#1729`).
- **Kept `#1705` (`0` failures in 13/60 merges) and `#1710` (`0` in 4/60) open.**
- **Closed cases rechecked:** `#1572` (`probe_cpu_seconds` med `239 s`, `>800 s` `2.2%`, Rust-fail `115 s`), `#1573` (`0` queue removals, `0` `CI platform` runs across 113 merges; `#1703` caught pre-queue; `#1695` fixed AMX dump test), `#1574` (`0` >3-round ADR 0059 breaches, `0` shrink-only records reviews; 3-round exhaustion reopened in `#1729`), `#1575` (`0` foreground waits in 9,212 Bash calls, `0` polling workarounds, `0` `watch_pull_request`), `#1440` (`0` Rust-test queue removals, `0` signal deaths in 528 logs), and `#1168` (`0` host-stopped jobs; Stop-hook refusals `41%` — watch) all held.
- **Standing corrections & rule edits:** roadmap commit discipline finally held (**7** direct commits in 51 merges vs 50/43 S49 and 91/75 S48; 0 per-merge logs); overdue cadences held (platform at m470/480/491/501/511, stocktakes at m481/493/505/516); all S49 plan fixes, partners deletion, ADR 0002, ADR 0008, ADR 0049 (`>4` active 2.3% on joint wakes, 1 minor over-limit start), and ADR 0059 held; no standing decision silently dropped. Slips fixed: `#736` `#1400` row, `steer/SKILL.md:59` P6 prune, `#1523` open, closed owners in `roadmap.md` tracker list, `elrail` missed on `#1669`.
- **CI:** **`$0.420/merge`** (`$21.424` / 51 merges; `13.6%` lost to failed/cancelled runs). `52/58` queue runs passed (`8.6%` real fail, `1` root dequeue `#1671`, `0` setup failures; passing median `14.0 min`, p90 `16.4 min`); `50/50` push Quick runs green.

### Fidelity and test quality

- **PR reviews (`gpt-6.2-sol`, 158 reports + 4 root):** `1.25 Majors/1k` across 26 ports (`0.39` behaviour, `0.86` porting); 23 `gpt-6.3-astra` plan reviews raised `3.2` Majors/plan.
- **Two read-only Opus 5.6 fidelity passes (14 PRs, `96,963` changed lines / `82,895` excl. bundled OpenGL headers / `38,658` added `.rs`; note same model family as implementers):**
  - `F1` networking, crashlog, music, OpenGL (`#1669`, `#1672`, `#1682`, `#1687`, `#1689`, `#1691`, `#1704`; `54,992` chg / `40,924` excl. OpenGL / `18,610` `.rs`; all 65 GL constants & 10 shaders verified): **0 Major, 0 counted reachable divergences**, **4 Minor** (`0.073/1k`, `0.098/1k` excl. OpenGL: 2 orphaned `*_ffi.h` comments, 1 missing `// SAFETY:`, 1 over-wide `#[expect(unsafe_code)]`; plus 1 uncounted DirectMusic DOS-song millisecond race noted on `#1521` PR 2b).
  - `F2` Phase 5 windows & tile drawing (`#1670`, `#1671`, `#1681`, `#1696`, `#1716`, `#1717`, `#1718`; `41,971` chg / `20,048` `.rs`; all 21 widget tables, sprite tables & 930 sprite constants verified): **0 Major, 0 reachable divergences**, **3 Minor** (`0.071/1k`: 3 `force = false` closes on non-sticky windows, 1 missing comment `station_gui.rs:1011`, 1 duplicate `pip` helper `intro_gui.rs:488`).
  - **Combined:** **0 Major (`0.000/1k`)**, **0 counted reachable divergences (`0.000/1k`)**, **7 Minor (`0.072/1k` chg, `0.084/1k` excl. OpenGL headers, `0.181/1k` `.rs`, vs S49 `0.162/1k`)**.
- **Test quality (Audit D):** played all 84 new/changed `gui-*` scripts on original (`2,679` visible input steps: `0` missed clicks hidden by `unseen(...)` or moving scenes); `289` default scenarios (`1,889.9 s / 2,300 s = 82.2%`, `~2,100 s` projected across remaining ~22 PRs); `0` widened `MASKS`; ADR 0015 & ADR 0002 hold.

### Code health and speed

- Original C++ retired `70.50%` (`200,481 / 284,355`); fork C++ census `116,713` (upper bound `117,352`); exports `1,893`, callback slots `402`; Clippy debt `1,167 / 3,152`, Ruff debt `106 / 2,101`; `0` new `#[allow(unsafe_code)]` across 107 new `.rs` files; all 6 boundary checks pass; `252` missing comment lines (`+26/−7` since S49, `0` real omissions).
- **Merge-520 Callgrind (`392eaef923`, `7/7` equal, `.local/steering-50/speed-520/20261231T190415Z-2310981/`):** TGP `−5.31%` (`1.102x`), Opus `−9.98%` (`1.017x`), Grok `−9.58%` (`1.016x`), P1996 `−7.95%` (`1.080x`), P2000 `−8.06%` (`1.048x`), P2016 `−9.70%` (`1.034x`) vs merge-235 anchors, plus `draw-padhattan-ridge-1996-giant` `0.965x`. All six dropped below both m516 (`−0.15%..−1.41%`) and m505 (`−0.01%..−0.62%`), proving the m505→m516 rise was 16-CGU compiler layout noise. Raw `callgrind.out` profiles retained.

### Not covered

Fidelity passes `F1`/`F2` ran on Opus 5.6 (same model family as implementers) and did not audit 12 other window/drawing PRs in m470–m520 (`#1663`, `#1674`, `#1678`, `#1679`, `#1683`, `#1693`, `#1694`, `#1701`, `#1703`, `#1708`, `#1720`, plus `#1724`/`#1725` open) line-by-line; Windows/OpenGL paths were read against code, not executed on Windows/GPU; no wall-clock speed pass, soak, sanitizer or Valgrind memcheck run was executed (all Callgrind counts sit `5.3%–10.0%` below anchors); no non-Claude hand close occurred in m470–m520; `/start-development` was not restarted per the user's active pause while the five launched fathoms (`#1661`, `#1442`, `#1727`, `#1728`, `#1729`) run.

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
