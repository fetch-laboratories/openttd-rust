# Deep checks

## Policy

- Deep checks run only on user request. At phase 2's exit the [memory check](#memory-check) runs in place of all members (the user's decision, 2026-12-25): the soak and TSan members found no fault of the candidate, and the sanitized games mostly repeat a comparison that every PR gets.
- Root runs requested members (all by default) on the integrated tip in the background and reads the report before the next integration after completion.
- Do not restart an interrupted run without a request. Continuing an unfinished run at its own tip with `deep --continue` is the same run and needs no new request.
- A failure alone does not block integration: bisect since the last clean deep check. New divergences follow the [rollback rule](root-workflow.md#automatic-rollback-and-wind-down); older ones go on the sub-issue of #156 that fits or in new issues.

## Running

```sh
python3 tools/migration.py deep [SELECTOR...]
```

- Members: `simulate --soak`, `simulate --sanitize` (ASan/UBSan games and sanitized Cargo tests), threaded games with C++ TSan, and `simulate --multiplayer` (dedicated server and SDL client).
- Run from a clean, unchanged checkout. Reports and logs go to `.local/deep/<time>-<commit>/report.json`. Selectors produce a partial smoke check, not a deep check.
- Shares `deep.lock` with speed-pass `collect`. Finding it held exits 0 as skipped (not a pass).

### A run longer than one job

```sh
python3 tools/migration.py deep --jobs 4
python3 tools/migration.py deep --continue --jobs 4   # while exit status is 3
```

- Each call bounds itself with `--call-seconds` (301..6600, default 6600); launch with `timeout: 7200000` and rerun the printed continue command on exit 3.
- Exit statuses: 0 passed, 1 failed, 2 refused, 3 unfinished (continue).
- `deep --continue` resumes the newest `.local/deep/*/run.json` matching tip, clean checkout, `--jobs`, selectors, and members; otherwise it refuses without running. If `deep.lock` is busy, it exits 3 (never 0).
- Soak and sanitized members resume per scenario in `.local/simulation/<time>-<member>` (refusing changed build/link inputs); threaded, TSan, and multiplayer rerun whole. Two consecutive interrupted calls with zero new results end as incomplete evidence.
- Sanitized Cargo tests run once per call entering the sanitized member. Housekeeping keeps unfinished runs, referenced dirs, and their worktree.

## Memory check

It looks for memory faults of the candidate that no PR check sees. [Planted faults](https://github.com/fetch-laboratories/openttd-rust/issues/1533#issuecomment-8084277682) chose its parts: a part stays only if it alone catches one.

```sh
python3 tools/migration.py sanitized-tests --jobs 4
python3 tools/migration.py build --jobs 4   # the probes of some scenarios link this tree
python3 tools/migration.py simulate --sanitize --candidate-alone --jobs 8 --timeout 7200 \
    --run-dir .local/simulation/memory-check \
    $(grep -v '^#' tools/simulation/memory-check.txt)
python3 tools/migration.py simulate --memcheck --jobs 4 --timeout 7200 \
    $(grep -v '^#' tools/simulation/memcheck.txt)
python3 tools/migration.py simulate --threaded
python3 tools/migration.py simulate --multiplayer
```

- The games run at half of `--jobs`. A call that is cut off continues when it is repeated unchanged at the same commit: `--run-dir` keeps each scenario's result.
- **Sanitized games** are the part that the rule keeps. They alone caught a vehicle read after its deletion and a read one past an order list.
- **Sanitized Cargo tests** are an exception to the rule (root, 2026-12-26): the games catch what they catch, but they take about two minutes and need no game build, so they find it hours earlier.
- **Memcheck games** (`simulate --memcheck`, `tools/simulation/memcheck.txt`) run the ordinary build under Valgrind, the candidate alone, in about half an hour. They alone see a read of memory never written, and accesses inside libraries that ASan does not instrument; every report fails its scenario, leaks aside. The ten games were chosen for the lines that build records in place or read raw storage (`MaybeUninit`, `set_len`, pool and map storage, `from_raw_parts`, copies into buffers): eight of them run 468 of the 613 such lines that any scenario measured at 972733a7ec runs, and `fonts` and `text-layout` are newer. What they miss: every game that a scenario's module starts itself, which Valgrind does not wrap (`run_own_game` and `open_own_game` in `tools/simulation/game.py`); the network and its encryption (a peer gives up on a game this slow), and parts of the script API, airport and station definitions of NewGRFs, and the optimized 32-bit blitter.
- **The set** (`tools/simulation/memory-check.txt`) is the cheapest found that runs the measured Rust lines changed since merge 210, with scenarios that delete records while something else acts on them: crashes, floods, bankruptcy, sales, expiring orders, closures. A line that runs is not enough: the freed vehicle's line runs in 258 scenarios, and the ten cheapest never delete one.
- The scenes `draw-tiles-*` and `draw-generated-*` run tile drawing that is still C++. They join the set when [#1447](https://github.com/fetch-laboratories/openttd-rust/issues/1447) PRs 2b to 7 have merged.
- The sanitized build's caching pool frees its records (`openttd_sanitized` in `pool.rs`): ASan cannot see a read of a record that the pool keeps for reuse.

**It does not see:**

- a read of memory never written on a path that the ten memcheck games do not take;
- a broken aliasing rule where each access is valid, such as a write through a shared reference: only review finds it ([Miri](https://github.com/fetch-laboratories/openttd-rust/issues/939#issuecomment-8084361161) might);
- a write past a field but inside its object, unless the game's result changes;
- a fault in the precompiled standard library's own accesses, or on a path that no scenario of the set takes.

## Sanitized games

| Command | Limits |
| --- | --- |
| `migration.py simulate --threaded` | Road Opus and Padhattan 2000 only; no SDL determinism, interactive RNG, or Rust race-freedom claim. |
| `migration.py build --tsan` / `simulate --tsan --threaded` | Rust is uninstrumented; reference-only findings may reflect accesses moved to Rust. |
| `migration.py simulate --multiplayer` | Spectator networking and server unpause only (no client build commands, release-version, or arbitrary NewGRF interop). |
| `migration.py build --sanitize` / `simulate --sanitize [NAME...]` | Linux only; no name runs every scenario; precompiled stdlib is uninstrumented. |

- `simulate --sanitize --candidate-alone [NAME...]` looks only for the candidate's own memory faults: it runs the candidate in every role and compares nothing. A scenario whose candidate leaves a report, fails or writes no exit save then runs both games as usual, and a report that the original does not make fails it. It reads the reports of preparation games too, which the ordinary sanitized run does not, so a report that both games make only while preparing fails and needs a look at the original's log. Scenarios share no prepared input in this mode.
- `python3 tools/migration.py sanitized-tests [FILTER...]` runs the Cargo tests under ASan and Rust's unsafe precondition checks without building a game. Each test has a process of its own, so neither the thread count nor the order can change a result.
- Common sanitizer reports are recorded as original behavior; candidate-only reports fail; reference-only reports are recorded. UBSan suppressions (`tools/simulation/ubsan-suppressions.txt`) name the scenario and original site.
- Known original memory stops (`REFERENCE_STOPS` in `tools/simulation/sanitizers.py`) skip original comparison: they must fail reference with the recorded proof while passing candidate in both roles cleanly, and are listed in `sanitizers.reference_stops` (never reported upstream).
- Deterministic sanitized launcher games use a 1 GiB stack (or hard limit if lower). Continued sanitized runs with probes also need an ordinary `build` beside `build --sanitize`.
