# Deep checks

## Policy

- Deep checks run only on the user's request, plus all members once at cleanup exit and once at reader-phase (phase 3) exit ([ADR 0017](adr/0017-deep-checks-on-request.md)).
- Root runs the requested members, all by default, on the integrated tip in the background, and reads the report before the next integration after it completes.
- Do not restart an interrupted run without a request. Continuing an unfinished run at its own tip with `deep --continue` is the same run and needs no new request; starting a new run still does.
- A failure alone does not block integration. Bisect integrations since the last clean deep check: a newly introduced divergence is a code regression under the [rollback rule](root-workflow.md#automatic-rollback-and-wind-down); an older one becomes a #156 fidelity item or a new issue.

## Running

```sh
python3 tools/migration.py deep [SELECTOR...]
```

- Members: `simulate --soak`, `simulate --sanitize` (ASan and UBSan games and sanitized Cargo tests), threaded games with C++ TSan, and `simulate --multiplayer` (dedicated server and SDL client).
- Run from a clean checkout of the tip that nothing changes during the run. The report is `.local/deep/<time>-<commit>/report.json`, with logs beside it.
- Selectors mark the report partial: a partial report is a smoke check, not a deep check.
- A deep run and a speed pass's `collect` share `deep.lock`. A deep run that finds it held exits 0 as skipped, which is not a pass.

### A run longer than one job

```sh
python3 tools/migration.py deep --jobs 4
python3 tools/migration.py deep --continue --jobs 4   # again while the exit status is 3
```

- Each call ends itself within `--call-seconds`, default and maximum 6600, and refuses a larger value or one of 300 or less, the margin a whole-set child keeps before the call ends, which would leave it no time. Root starts each call as one background job with `timeout: 7200000`, and starts the next call when a call exits 3. The line a call prints on exit 3 is the next call's command, with the run's own `--jobs`, `--member` names, selectors and `--call-seconds`.
- Exit statuses: 0 report written and passed; 1 report written with failures; 2 refused; 3 unfinished, to be continued.
- `deep --continue` continues the newest run under `.local/deep/` that has a `run.json`. It refuses a run that has its report, another tip or a dirty checkout, and other `--jobs`, selectors or members; each refusal names the field and both values and runs nothing. It waits for `deep.lock` within its budget and exits 3, never 0, when it does not get it.
- The soak and sanitized members continue by scenario in `.local/simulation/<run's time>-<member>`; a scenario cut off runs again first. Their child refuses, with `Continue refused:`, a build or link input that differs from the one the run recorded. The threaded, TSan and multiplayer members rerun whole when cut off. A member cut in two calls it started, with no new scenario result in either, ends as incomplete evidence, so the report is not complete.
- The one report is written by the last call into the first call's directory; `calls` lists each call, and a call killed from outside has no end time. The sanitized Cargo tests run once in each call that enters the sanitized member.
- Housekeeping keeps an unfinished run, the directories its `run.json` names, and the worktree that holds it.

## Sanitized games

| Command | Limits |
| --- | --- |
| `python3 tools/migration.py simulate --threaded` | Unchanged road Opus and Padhattan 2000 inputs. |
| `python3 tools/migration.py build --tsan` or `python3 tools/migration.py simulate --tsan --threaded` | Rust is not instrumented, so reference-only findings can reflect accesses moved to Rust. |
| `python3 tools/migration.py simulate --multiplayer` | Exercises spectator networking and server unpause, not client construction commands, release-version or arbitrary NewGRF interoperability. |
| `python3 tools/migration.py build --sanitize` or `python3 tools/migration.py simulate --sanitize NAME` (or `--all` for every scenario) | Linux only. The precompiled standard library is uninstrumented. |

- The threaded inputs do not establish arbitrary SDL determinism, interactive RNG equality or Rust race freedom.
- Sanitizer reports common to both roles are recorded as original behaviour; candidate-only reports fail the scenario; reference-only reports are recorded. A UBSan suppression in `tools/simulation/ubsan-suppressions.txt` names reference undefined behaviour in the same scenario and its original site.
- A **reference stop** is a scenario whose sanitized reference the original's own memory error stops before the comparison, listed with its original site and proof in `REFERENCE_STOPS` in `tools/simulation/sanitizers.py`. It is not compared with the original. Its first pass must stop a reference game with that proof and a failing status while every candidate game ends cleanly, or it fails; a first pass that passes fails it as stale. It then runs again with the candidate in both roles, its adapters linked from the candidate tree and its branch counters kept, and passes only with no problem and no sanitizer report in any of its games. The summary counts reference stops apart from the equal scenarios, and the report's `sanitizers.reference_stops` lists them by site. Neither stop is reported upstream.
- Sanitized games of the deterministic launcher run with a 1 GiB stack, or the hard limit where that is lower. A sanitized run's probes link the ordinary candidate tree, so a continued sanitized run over scenarios that link probes needs `build` beside `build --sanitize`: the run records that tree's link inputs only when it exists.
