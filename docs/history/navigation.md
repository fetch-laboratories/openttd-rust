# Navigation log

Archive of the latest macro navigation audit and historical rate table moved out of [docs/roadmap.md](../roadmap.md). Add new navigation entries at the top; older entries and archived phase plans stay in Git history.

---

## Navigation at merge 520 (`1d31173ce0`, 2026-12-31)

Agent: /root/navigation | Model: gemini-4-neon | Reasoning effort: xhigh

Counts are code lines from `python3 tools/port-metrics.py --whole-fork` (metric version 5: comments, blanks and preprocessor lines excluded, minimal diff, `--no-renames` against the pin `14ec60f24854`). Source scope is all `src/` C/C++/ObjC++ sources plus generated ABI record/table headers across all targets (Linux x64 and Windows x64 are active under [ADR 0044](../adr/0044-supported-targets-no-releases.md); macOS/BeOS deleted in `#1547`, Emscripten dropped in `#1346`), plus tracked C++ outside `src/` (`tools/`) and generated non-record ABI checks as evidence, and candidate-compiled `*_SOURCE` Python strings in `candidate_cpp_upper_bound`. Changes compare merge 277 (`860be5a5cd`), recounted today with the same tool: every C++ line figure (`retired`, `remaining`, `glue`, `compiled`, `evidence`, `fork_cpp`, `embedded`, `upper_bound`, `rust_code`, `rust_text`, `tooling`, `callback_slots`) matches to the exact line (`diff = 0`), so zero lines of the C++ delta are an inventory correction. One non-line counter shifted: `abec9ed4bf` (`Fix #1471`, `tools/code_lines.py`) widened `RUST_EXPORT` matching, recounting merge 277 exports at `1,807` against `1,747` recorded on 2026-12-22 (`+60` inventory correction; true export delta since merge 277 is `+86`).

### Position

| Area | Original | Retired (change) | Remaining | Fork glue (change) | Compiled C++ (change) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Simulation logic | 47,424 | 46,304 (+7,444) | 1,120 | 1,138 (−2,135) | 2,258 (−9,579) |
| Simulation storage | 13,724 | 8,575 (+3,507) | 5,149 | 868 (−502) | 6,017 (−4,009) |
| Save/load | 13,388 | 13,295 (+7,423) | 93 | 66 (−1,200) | 159 (−8,623) |
| Script API | 14,908 | 8,031 (+3,568) | 6,877 | 1,488 (+149) | 8,365 (−3,419) |
| Network | 12,713 | 10,659 (+7,362) | 2,054 | 392 (−623) | 2,446 (−7,985) |
| NewGRF | 10,785 | 10,107 (+1,013) | 678 | 285 (−65) | 963 (−1,078) |
| Support | 21,617 | 17,134 (+15,292) | 4,483 | 981 (+362) | 5,464 (−14,930) |
| Graphics and viewport | 10,985 | 10,394 (+10,349) | 591 | 336 (+305) | 927 (−10,044) |
| Data tables | 17,295 | 15,702 (+10,670) | 1,593 | 47 (−9) | 1,640 (−10,679) |
| GUI | 52,179 | 28,600 (+27,837) | 23,579 | 1,269 (+453) | 24,848 (−27,384) |
| Platform | 11,941 | 7,742 (+7,734) | 4,199 | 202 (+200) | 4,401 (−7,534) |
| Vendored | 55,148 | 22,825 (+20,508) | 32,323 | 0 (0) | 32,323 (−20,508) |
| Upstream tests and fork test glue | 2,248 | 1,113 (+1,004) | 1,135 | 1,162 (−2,378) | 2,297 (−3,382) |
| Boundary layer | 0 | 0 | 0 | 10,147 (−1,618) | 10,147 (−1,618) |
| **Source total** | **284,355** | **200,481 (70.50%, +123,711)** | **83,874** | **18,381 (−7,061)** | **102,255 (−130,772)** |
| Tracked `tools/` C++ / ABI non-record C++ | | | | | 12,814 (−2,964) / 1,644 (−1,284) |
| **Fork C++ census** | | | | | **116,713 (−135,020)** |
| Embedded candidate C++ (`COMMAND_SOURCE`) | | | | | 639 (−220) |
| **Candidate C++ upper bound** | | | | | **117,352 (−135,240)** |

- **Omitted tooling/generated C++ (counted separately, all retire in phase 6):** `56` code lines in 4 tracked `.in` templates (`src/rev.cpp.in` 12, `src/script/api/{script_includes,script_window,squirrel_export.sq}.hpp.in` 44) and `14,376` code lines across 228 build-generated non-ABI C++ files under `build-rust/generated/` (`script/api/*` 8,814 across 225 files, `table/strings.h` 4,726, `table/settings.h` 824, `rev.cpp` 12).
- **Reference-only oracle support (outside census):** `1,880 (+1,270)` code lines across 26 `.patch` recipes in `tools/oracle-recipes/` and `6` original-body extraction sites.
- **Boundary & Rust:** exports `1,893 (+86 vs recounted 1,807)`, callback slots `402 (−1,023, −71.8%)`. Rust `.rs` `448,506 (+185,615)` (`openttd-kernels` `405,413`, `openttd-gui` `37,490`, `openttd-strgen` `2,044`, `openttd-core` `1,801`, `openttd-gui-input` `1,458`, `openttd-crypto` `300`), oracle `.txt` `36,877 (+10,825)`, tooling `147,029 (+36,312)`. Simulation retired `54,879 / 61,148 (89.75%)`.

### Rate per running hour

Method unchanged: clock hours with a commit on any ref (`git log --all --format=%at`), boundary hours counted in both periods; all endpoints recounted on metric v5. Every slice since merge 75 ran on the [hardware](../rust-migration.md#hardware) of `2026-11-23`; only the whole-history row spans that hardware upgrade.

| Period | Running hours | Original retired (per h) | Fork C++ change (per h) | Merges (per h) |
| --- | ---: | ---: | ---: | ---: |
| Merges 278–326 (S47: phase 2 finish + phase 4 start) | 33 | +11,002 (+333) | −17,712 (−537) | 49 (1.48) |
| Merges 327–368 (to phase 2 exit) | 28 | +34,999 (+1,250) | −38,928 (−1,390) | 42 (1.50) |
| Merges 369–401 (phase 4 + phase 5 start, to S48) | 22 | +23,584 (+1,072) | −20,289 (−922) | 33 (1.50) |
| *Merges 327–401 combined (S48; incl. `nlohmann` + macOS/BeOS)* | *49* | *+58,583 (+1,196; ~+813 org.)* | *−59,217 (−1,209)* | *75 (1.53)* |
| Merges 402–430 (to phase 4 exit) | 19 | +9,913 (+522) | −10,393 (−547) | 29 (1.53) |
| Merges 431–444 (phase 5 early porting, pre-overhaul) | 8 | +10,249 (+1,281) | −10,560 (−1,320) | 14 (1.75) |
| *Merges 402–444 combined (S49 porting, pure organic)* | *26* | *+20,162 (+776)* | *−20,953 (−806)* | *43 (1.65)* |
| Merges 445–469 (S49 Wave 1/2 test-suite overhaul) | 52 | +7 (0) | −340 (−7) | 25 (0.48) |
| Merges 470–520 (post-S49 phase 5; incl. `opengl` +5,604) | 24 | +33,957 (+1,415; +1,181 org.) | −36,798 (−1,533; −1,300 org.) | 51 (2.12) |
| **Since last navigation (merges 278–520)** | **180** | **+123,711 (+687)** | **−135,020 (−750)** | **243 (1.35)** |
| **Whole history (fork start–m520; spans `2026-11-23` hw)** | **~932** | **+200,481 (+215)** | **−167,642 (−180)** | |

- **Organic porting pace jumped 6×–7×** from merge 277's pool ports (`+173` orig/h) to `+1,181` orig/h (`−1,300` fork C++/h, `2.12` merges/h) in merges 470–520, after S47–S49 removed local preflight/build bottlenecks, partners, and platform queue escapes.
- **29% of hours since merge 277 (`52 / 180 h`) went to the test-suite overhaul (`m444–m469`, 25 merges, `−340` fork C++).** Judged on its own terms (like cleanup), it repaired verification (`207` real-activity default scenarios, `0` widened masks, `0` mock-test ratchets) and porting immediately hit its highest organic rate afterwards.
- **Merges 470–520 mix (`51` merges):** `25` game-port PRs, `13` standalone `*-s` scenario PRs (`#1676`, `#1680`, `#1688`, `#1692`, `#1700`, `#1698`, `#1702`, `#1706`, `#1711`, `#1714`, `#1712`, `#1722`, `#1723`), and `13` tools/fathom/fix PRs (`4` tools-batch intervals including `#1715`, `6` fathom/race PRs, `3` fixes).

### What phase 5 and phase 6 will retire

Cross-tabulating `port-metrics.py --whole-fork --functions` at merge 520 against every open Phase 5 owner issue (`#1501`, `#1502`, `#1448`, `#1510`–`#1512`, `#1514`–`#1519`, `#1521`–`#1523`) and Phase 6 (`#1578`):

- **Phase 5 remaining (~25–35 running hours at post-S49 organic pace):**
  - Open window owners (`#1510`–`#1512`, `#1514`–`#1519`): `25,866` original lines across ~24 PRs (~22 unstarted once `#1724` and `#1725` enqueue).
  - Open driver owners (`#1521` PR 2b `1,371`, `#1522` PRs 2a/2b/3/4 `2,772`): `4,143` original lines across 5 PRs.
  - `#1523` is done (`96` remaining lines already placed on `#1510`, `#1519`, `#1521`, `#1522`, `#1448`, `#1578`) and only needs closing.
  - End-of-phase cleanup (`#1501` PR 3 `1,229`, `#1502` `4,507`, `#1448` PRs 2–4): 7 PRs retiring the remaining non-script headers, pool shells and command templates; shared headers still included by `src/script/` or `#736` consoles pass to Phase 6 (`~4,000–8,700` lines per `#1505`).
- **Phase 6 remaining (~55,000–65,000 C++ lines, plus `14,432` build-generated non-ABI C++, in two tracks):**
  1. **Squirrel-independent `#736` test/console retirement (`28,923` code lines = `24.6%` of the `117,352` upper bound):** `12,814` tracked `tools/` C++ (`64` files / `11,517` lines in `tools/simulation/*-console*` & fixtures + `24` files / `1,297` lines in `tools/migration/`, 3 `.inc` files unreferenced), `639` `COMMAND_SOURCE` (`tools/simulation/stations.py`), `2,297` `src/tests/` (`1,135` orig + `1,162` glue across 30 files, including `test_window_desc.cpp` which currently blocks deleting `openttd_rust_gui_bind` and C++ `main`), `11,529` `src/3rdparty/catch2`, and `1,644` generated non-record ABI checks. Almost all of it (all except `script-list-comparison.cpp`, `admin-conversion-comparison.cpp`, `test_script_admin.cpp` and the ABI probes) tests already-ported Phases 1–5 code and does not wait on Squirrel.
  2. **Squirrel & final retirement (`~25,000–35,000` C++ lines, gated by [ADR 0006](../adr/0006-bundled-libraries-and-squirrel.md)):** `src/3rdparty/squirrel` (`8,774`), `src/script/` + `src/ai/` + `src/game/` (`6,001` orig + `1,488` glue), `src/widgets/*.h` (`393`), `src/3rdparty/fmt` (`12,020`, with `core/format.hpp`), script-kept shared headers, `unix_main.cpp`/`win32_main.cpp` exception frames, and the remaining `src/rust/` boundary (`10,147` today).

### Verdict (cited at `f5c694c15b`, before edits)

1. **Goal: holds.** `AGENTS.md:3-4`, `docs/adr/0001-full-rust-rewrite.md`, `docs/planning.md:5-18` and `docs/skills/start-development/SKILL.md:12` agree with the fixed destination. Fulfilled user ADR `docs/adr/0057-networking-moves-to-phase-5.md:7-9` (`#1520`, `#730`, `#1199`, `#668` all merged/closed) is queued for user confirmation to delete in `#1726`; stale citations in mutable `docs/planning.md:13` and `docs/roadmap.md:43,51` are removed.
2. **Plan: three macro gaps, corrected.**
   - **Phase 6 scope and ADR 0006 gating:** `docs/roadmap.md:66` understated Phase 6 as `~8,774` Squirrel + `~7,500` script lines (~16k instead of ~55–65k), `docs/roadmap.md:58` still listed phantom `"and two small ones"` beside `fmt` (`12,020`) and `catch2` (`11,529`) = `23,549`, and `docs/roadmap.md:68` still placed `COMMAND_SOURCE` in Phase 5 though no Phase 5 owner removes it. With Phase 5's last wave ~15–20 running hours away, no `question` issue existed to settle [ADR 0006](../adr/0006-bundled-libraries-and-squirrel.md) (or re-examine the user's 2026-12-27 direction on `#1578#issuecomment-8128555297`) before `docs/planning.md:14` fires. Opened `#1726` now and updated `docs/roadmap.md` and `docs/planning.md`.
   - **`#736` circular handoff (`28,923` C++ lines):** `docs/roadmap.md:92` declared `#736` done once each file named a boundary, while Phase 5 ports actively handed newly orphaned C++ functions/exports (`82` rows in `tools/kept-fixture-exports.txt`, `20` naming `#736`, `2` naming umbrella `#3`) to `#736` with no execution phase retiring the consoles or Catch2. Placed `#736`'s full inventory on `#1578` (`#1578#issuecomment-8262160505`) as Phase 6's Squirrel-independent track and rewrote `docs/planning.md:12,14` and `docs/roadmap.md:66,92`.
   - **`#1523` finished but still open:** all 3 PRs (`#1547`, `#1556`, `#1598`, `#1669`) have merged and all 96 leftover lines are placed on `#1510`, `#1519`, `#1521`, `#1522`, `#1448`, `#1578`, yet `docs/roadmap.md:65` still listed it as under way. Flagged for root to close on resume after `residue_holders.py owed 1523`.
3. **Rules: two rules retained C++ or triggered planning too late (corrected); one CI-scope gap handed to steering.**
   - Removed the `#736` "done by naming a boundary" rule (`docs/roadmap.md:92`) and added pre-wave user-ADR questioning + unblocked-track fallback to `docs/planning.md:14,18`.
   - `docs/window-ports.md:15` allows standalone `-s` scenario PRs (`18` in Phase 5, `13` in merges 470–520), but `.github/workflows/ci-request.yml:133-168,268-282` runs full `platform` (paid Windows x64 + Linux GCC/Clang/Dedicated + 32-bit Rust) and `Rust checks` (`289 s` powerset) on pure-Python `-s` PRs (`#1722`, `#1723`) that touch zero C++ or Rust. Handed to Steering 50 (lowering paid CI needs no ADR 0008 approval).
4. **Metrics: hold.** Metric v5 recounted `m237`, `m277`, `m401`, `m469` and `m516` with `diff = 0` on every C++ line figure; `abec9ed4bf` (`+60` exports at m277) is separated above. Prior nav's Rust-growth watch improved sharply (`3.7x` in m237–m277 down to `1.50x` overall / `1.87x` organic in m277–m520; callback slots `−71.8%`). New watches: tooling grew `+36,312` (`110,717 -> 147,029`; `289` default scenarios at `1,889.9 s / 2,300 s = 82.2%` of budget), and tracked `tools/` C++ shrank only `−2,964` (`15,778 -> 12,814`).
5. **Rate: holds and accelerated 6×–7× during porting.** Organic porting rose from `+173` orig/h (m256–m277) to `+1,181` orig/h (m470–m520); the 52-hour test overhaul (`m444–m469`) paid off on its own verification terms without dragging post-overhaul pace. Speed headroom holds (`5.2%–9.2%` below merge-235 anchors at m516).
6. **Autonomy: strong during execution; two user-owned items ahead.** Root completed Phases 2, 3 and 4 with zero rollbacks and respected every `may change: user` ADR (`ADR 0002` save scope, `ADR 0008` sub-cent rule, `ADR 0044` browser drop, `ADR 0049` implementer limit, `ADR 0059` review cap). User question `#1726` opens the Phase 6 ADR 0006 / ADR 0057 / `#1662` choices early so Phase 6 will not stall. *(Steering 50 correction: `#3`'s live status comment `6841013328` was updated at the pause; `8130671806` was a superseded merge-444 snapshot.)*
7. **Steering and fathoms: S45–S49 drove major wins, but two open `#1067` cases crossed/sit near their bars in m470–m520.**
   - S45–S49 closed `#1440`, `#1438`, `#1572`, `#1573`, `#1574` and `#1575` (plus `#1170`/`#1277` before reopening as `#1572`/`#1574`), cut CI spend `$0.843 -> $0.347/merge`, dropped local compute `63.6% -> 50.0%`, and verified `0.012` reachable divergences per 1k changed lines across 44 audited PRs (`248k` lines).
   - Open `#1067` cases ranked by cost:

   | Case | Fails at | Measured (m470–m520) | Verdict |
   | --- | --- | --- | --- |
   | `#1661` CI waits / powerset | Median `> 240 s` over last 10 PR Quick runs, or `Rust checks` last in most queue runs | **289 s median** (`219..351 s`; **9 of 10 > 240 s**) even after `#1664` & `#1686`; `Rust checks` `483–758 s` | **Failure bar crossed;** hand to Steering 50 to send back |
   | `#1442` concurrent collisions | `>= 40%` ports with `2+` base merges (`<= 25%` holds) | **11 of 30 (36.7%)** overall; **11 of 25 (44.0%)** before `#1715` (m511), **0 of 5** after `#1715` | **Crossed bar pre-`#1715`;** judge post-`#1715` once `n >= 10` |
   | `#1441` close-time handoffs | `>= 1` PR-body loss or close-time drop | Round 3 (`#1668`) landed m471; `#1523` still open after PR 3; `kept-fixture-exports.txt` has 2 rows on `#3` | **Recurring (3 rounds);** audit all post-m471 closes in Steering 50 |
   | `#1705` / `#1710` network harness races | New loopback/network-scenario race | `#1709` landed m507 (`n=13`); `#1721` landed m516 (`n=4`); coordinator timeout `52937948854` unread | **Too new to judge;** track in Steering 50 (recurring post-`#1440`) |

### Handed to Steering 50

1. **`#1661` back to fathom + scenario-only CI path class.** `Check Rust feature powerset` median is `289 s` over the last 10 PR Quick runs (`9/10 > 240 s` failure bar) despite `#1664` and `#1686`. In parallel, `.github/workflows/ci-request.yml:133-168,268-282` runs full paid `platform` and `Rust checks` on pure-Python `*-s` scenario PRs (`13` in m470–m520, e.g. `#1722`, `#1723`). Settling test: check CI job durations/spend on `-s` PRs and add a scenario-only path class skipping `platform` and `Rust checks` (lowers paid CI, no ADR 0008 approval needed).
2. **`#1442` post-`#1715` settling test.** `11/25 (44.0%)` ports took 2+ base merges before `#1715` (m511) and `0/5` after. Once `n >= 10` concurrent ports have merged post-`#1715` (and `#1719`'s `gui_api.rs` fix lands), re-run the watch command; if `> 25%`, send `#1442` back to fathom.
3. **`#1441` Round 3 audit + cleanup.** Check every issue closed after `f21713c860` (m471), verify `#1523` close with `owed 1523`, and reassign the two `#3` rows in `tools/kept-fixture-exports.txt` (`openttd_rust_list_token`, `openttd_rust_train_reservation_free`). *(Steering 50 correction: keep `tools/migration/windows-abi/{house,house_definition,override_sound}.inc` — all 12 `.inc` files are compiled via `tools/generate-abi.py:1641`.)*
4. **`#1705` and `#1710`.** Judge both on their watch numbers over the next ~20–30 merges and inspect unread coordinator failure `52937948854`.
5. **Scenario budget watch.** Default scenarios jumped `207 -> 289` (`1,696.2 s -> 1,889.9 s / 2,300 s`, `82.2%`) in 51 merges; track headroom as the remaining ~22 window PRs add `gui-*` scripts (averaging `1.85 s` each).
6. **Speed cause note.** Root's m516 stocktake deferred finding the cause of the small `−0.16%..+0.95%` Ir drift since m505 to m528; confirm at Steering 50 if it has not been checked.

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
