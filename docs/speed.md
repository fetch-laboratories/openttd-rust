# Speed

## Policy

- Ceilings are measured on the merged tip at each stocktake, the only count of speed: no PR counts speed and no plan asks for a count, a hot path included ([#1438](https://github.com/fetch-laboratories/openttd-rust/issues/1438)). A path that no anchored scenario shows goes on #275 for the stocktake to attribute. PRs never edit `SPEED_ANCHORS` or `SPEED_INTEGRATED`.
- Decisions use the mean of a scenario's last three speed-pass ratios on current [hardware](rust-migration.md#hardware), carried forward by projection (fewer until three exist).

| Scenario | Ceiling | Band starts |
| --- | --- | --- |
| Play saves | 1.6x | 1.52x |
| Generation | 1.3x | 1.235x |

| Event | Action |
| --- | --- |
| Stocktake | Profile tip in background; record six play/generation projections (drawing anchored for projection only) in roadmap "Where the fork stands". |
| Projection rises >3% | Attribute per function against the last stocktake's Callgrind outputs, and count single merges between the two with `--pass-count` where that does not name the PR; fix forward in next maintenance PR. Ready ownership PRs proceed. |
| Record enters band | Run a speed pass. |
| Remains in band | Re-run only if projection rises >=3% over anchor or repair batch credits >=1.5% loop count. |
| Pass ratio in band | Profile, attribute net costs, fix largest 2–3 in maintenance PRs, re-measure. |

## Instruction projections

`R0 * (1 + 2 * max(0, I / I0 - 1))` (`R0`/`I0`: anchor ratio/count; `I`: tip count). Recompute prior tips from retained counts after re-anchoring.

```sh
python3 tools/migration.py simulate --instructions --jobs 2  # with stale anchors, add --stale-anchor
```

Counts of two commits without an anchor, to find where a rise came from: `simulate SCENARIO... --pass-count`. Build only: `migration.py build --instructions`. Identity check only: `python3 tools/simulate.py speed prepare DIR`.

- Instruction counts compare across the 2026-11-23 [hardware](rust-migration.md#hardware) change; `R0` does not.
- Anchors embed host, libs, CMake, Cargo config, and root `[profile]` identity (excluding `[profile.test]`, members, deps, and lints). On a mismatch `simulate --instructions` stops before its games and names what changed; `--stale-anchor` records both roles' counts, without a projection for the stale scenarios. `speed prepare` allows a mismatch for re-anchoring.
- Reference counts cache only after two runs of one identity agree within 0.25% (`reference_measurements`); disagreement leaves no speed evidence until a later run agrees.
- Identity diffs print by role in `instruction_speed.identity_change` and `speed prepare`.

## Wall timing

```sh
python3 tools/migration.py simulate play-opus-55-167-002-manual --benchmark 3 --jobs 2
```

Totals include startup, loading, serial link-graph, and save I/O (not frame latency); outside a speed pass, medians are not speed results. Profile wall time separately via `perf record` on `plain_commands` and `tools/simulation/game_launcher.py`.

## Speed passes

- From a clean head checkout: run `simulate --instructions --stale-anchor`, `python3 tools/simulate.py speed prepare DIR --profile REPORT`, then `python3 tools/simulate.py speed collect DIR` on a quiet host (rejected collections need a fresh dir). Paste `SPEED_HEAD`/`SPEED_PASS` into `tools/simulation/instructions.py`; first pass on new hardware clears prior ratios.
- `collect` holds the [shared lock](deep-checks.md#running) only while timed games run.
- Do not reject solely for an uncalibrated CPU spike; exclude genuinely contaminated samples and note why.
- Attribute boundary cost beyond inline original work (net cost over callback count). Batch candidates <0.5% on #275 until >=1% combined.
- Rank ownership/storage ports removing hot crossings above scattered repairs.
- Compare inclusive costs under `StateGameLoop()`, `_GenerateWorld()`, or Rust replacements against the retained reference `callgrind.out` baselines (currently `.local/steering-49/speed-469/` and `.local/steering-50/speed-520/`; `.local/speed-reference-profiles/` is stale). Stocktakes copy `callgrind.out` to `.local/stocktake-N/callgrind/` for multi-stocktake history, and housekeeping also moves a removed stocktake worktree's newest `callgrind.out` per scenario to `.local/tip-profiles/` as a fallback; keep no C++ frame solely for attribution.
