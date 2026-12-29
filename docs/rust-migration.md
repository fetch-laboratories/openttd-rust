# OpenTTD-Rust migration tools

Local builds, checks, and harness. CI: [ci.md](ci.md).

## Repository and reference

- Fork/`origin`: `https://github.com/fetch-laboratories/openttd-rust`; `upstream`: `https://github.com/OpenTTD/OpenTTD.git`; branch: `rust-migration`.
- Original: OpenTTD 15.3 (`14ec60f248547d4d062a1160f0fc26d742319888`, `migration/baseline.json`). Reference: `.local/reference/openttd`, `.local/build-reference` (main checkout). Candidate: `build-rust/openttd-rust`.
- Crates: `openttd-core`, `openttd-crypto` (network auth/encryption), `openttd-gui` (the windows, above `openttd-kernels`; its staticlib is the one Rust archive of the game and holds both), `openttd-gui-input` (preloaded by the [`gui-*` scenarios](#windows-gui-)), `openttd-kernels` (the rest of the game, which names no window), `openttd-strgen` (the language compiler `strgen`).
- Read original: `python3 tools/migration.py original show FILE[:A-B] | grep PATTERN [PATH ...] | path`. Direct CMake needs `git fetch --no-tags --depth=1 origin 14ec60f248547d4d062a1160f0fc26d742319888`.

## Prerequisites and host

`COMPILING.md`, `rust-toolchain.toml`, Node.js (`test-ci-*.py`), `gh`, `valgrind`, `ccache`, `unifdef`, `gdb`. Keep `.local/deps` absent on this Ubuntu 24.04 host (overrides system paths).

### Hardware

- Since 2026-11-23: i7-4790K (4c/8t, 4.4 GHz), 32 GB DDR3-2133, 4 TB SSD; null/dummy software video.
- Pre-2026-11-23 wall times/ratios/pace are not comparable; instruction counts are.

## Build and verification

Via `python3 tools/migration.py <cmd>` unless noted:

| Command | Use |
| --- | --- |
| `rust-checks` | Cargo fmt/check/clippy/test (keeps Clippy ratchet cached). |
| `build` / `verify` | Both games / + Cargo checks & CTest (`.local/verification/`). |
| `tools` | Native Rust generators. |
| `simulate` / `coverage` / `deep` | [Sim](#simulation-comparison), [coverage](#original-simulation-coverage), [deep](deep-checks.md). |
| `exec -- CMD` / `env` | Run command or export driver env. |
| `slots` | List who holds and who waits for the two build slots, in the order they are served: reviewed runs, then full preflights, then the longest wait. |
| `fmt` | Format Rust/Python (`--check`, `--fix`); stages nothing. |
| `tools/run-comparisons.py` | Run all `tools/*-comparison.py`. |
| `tools/git_hooks.py install` | Install Git hooks. |

- An ordinary local build compiles the candidate's C and C++ with line tables alone (`-g1`): stacks and sanitizer reports keep file and line, GCC emits the same code, and each compile takes about 20% less CPU. Speed counts (`--instructions`), `tools`, CI and the reference keep CMake's `-g` (#1438).
- `cargo test` runs each Rust test in a process of its own: `.cargo/config.toml` makes [`tools/test_processes.py`](../tools/test_processes.py) the runner (#1440). Run a test binary by hand with `--exact NAME`; run whole, its tests share one process and can race. The runner marks each such process with `OPENTTD_TEST_PROCESS_ISOLATED=1`, where `isolate_test!` (`services_assert.rs`) binds a test's assertion policy in place; without the mark it starts a child for the test.
- Run candidate with `./build-rust/openttd-rust -X`. `openttd-strgen` compiles the language files, `table/strings.h` and `table::strings`.
- Targets ([ADR 0044](adr/0044-supported-targets-no-releases.md)): Linux x86-64, [Windows MSVC](#windows-msvc); no cross-compilation.

### Quick cleanup checks

[Quick](ci.md#jobs-and-profiles) runs Cargo checks and these gates via `python3 tools/preflight.py` (`--help`: `--fast`, `--step`, `--list`, `--stale-build`, early stop on a failure of the Rust checks or, before a slot is asked for, of the gates of a few seconds, two build slots). Preserve original casts/control flow (no checked conversions for faithful truncations).

| Tool (`tools/...`) | Fails on (`--base-ref origin/rust-migration` where taken) |
| --- | --- |
| `lint-ratchet.py clippy` | Force-warned Clippy debt over `migration/clippy-debt.json`. |
| `lint-ratchet.py ruff` | C901, PLR0911/12/13/15 (`migration/ruff-debt.json`). |
| `lint-policy.py` | Weaker lint config, new `allow`/`expect`, `noqa`. |
| `growth-ratchet.py` | Tools/test C++, exports, or callback growth. |
| `code-standards-inventory.py --gate` | New raw calls, `execute: bool`, `GameState<Vec<...>>`, >7-arg cmds in `rust/*/src/`. |
| `platform-clippy.py` | CI's Clippy for 64-bit Windows and 32-bit Linux, in preflight only when Rust changed. |
| `check-rust-workspace.py` | Hygiene (`M-*`); `--feature-powerset` for features. |
| `update-third-party-notices.py --check` | Stale `rust/THIRD_PARTY_NOTICES.txt` (`--write`). |

Length/nesting/complexity are unmeasured. Use `--write` on failing ratchets or `lint-policy.py` to record carries/rows.

#### Cleanup records

- Path: `migration/cleanup-records/<branch with / as ->.json` (enforced by `cleanup_contract.py`/`lint-policy.py`); merged files are inert and retired via `lint-policy.py --retire-records`.
- Exempt from JSON records (module-level suppressions remain forbidden):
  - Item-scoped `allow`/`expect` on `cast_possible_truncation`, `cast_possible_wrap`, or `cast_sign_loss` when `reason` names the preserved original.
  - Item-scoped `#[expect(unsafe_code, reason = "...")]` with a non-empty `reason` below module level. In a `macro_rules!` body the item is the macro.
- Other suppressions, carries, and growth exceptions keep JSON records (`expect` is keyed as `allow`). Acceptances for non-exempt records (suppressions, growth exceptions; carries need none) use a `cleanup-acceptance` fence with a 40-char `head` SHA, posted by any attributed agent but the PR's author; wording-field edits keep validity, as does growth that only shrank (fewer files or lower counts). Unaccepted records print `pending review`, pass PR/requested runs, and block merge queue / `ci.py enqueue`.
- No record admits a new `#[allow(unsafe_code)]`. Write the exempt `#[expect(unsafe_code, reason = "...")]`; an old `allow` converts to it without a record.

### Generated ABI probes and fixture defaults

- Declare ABI in `layouts!` (`rust_field => cpp_field`, `width field: RustType`), `shared_records!` (C++ records/unions), or `service_table!` (sorted C++ service tables generating `abi-table-<group>.h` with `OPENTTD_SERVICE_DEFAULT` callbacks, `abi-visit-<Name>.hpp`, and paired `(offsetof, sizeof)` entries) in the owning Rust module; no second C++ field list or numeric type ID.
- Fixtures specify used callbacks; other defaults abort.

## Original simulation coverage

`python3 tools/migration.py coverage --jobs 4` (`--timeout`, default 600s) writes default-scenario original coverage to `.local/coverage`. Re-measure when inputs change; not equivalence or integration evidence.

## Compiler cache

Cache outputs only when keys cover all inputs; never cache tests. Worktrees share `.local/reference/openttd`, `.local/build-reference`, `.local/compiler-cache/`; use a fresh build dir after configure-env changes. Preflight's probe step (`tools/compile-check.py`) runs its compiles, never its links, through a cache of its own (role `check`) that every worktree shares, and prints the hits and misses: it names CPATH's folders with `-I`, each read from the compile's own folder, and compiles an adapter against the reference from the worktree when its command names every path absolutely, since an absolute CPATH cost another worktree's entry its direct hit and a compile run from outside the worktree missed it outright (#1572); its direct key also covers each header and source the compile could include whose name another one shares, so a new shadowing header compiles again, a namesake no search reaches only preprocesses, and any other new file changes nothing (#1452, #1572). When a change removes an `#include` from a header under `src/`, the step also compiles the sources behind the Dedicated CI job's options with those options (#1357). C++ tables for Rust live in narrow `src/rust/*_table.h` headers ([porting](porting.md#boundary)).

Real `.local/` dirs live on the SSD: write no `/mnt/storage` paths and do not rebuild `root-profile-*`.

## Simulation comparison

`python3 tools/migration.py simulate` runs `tools/simulate.py` (`--list`, `--instructions`, `--threaded`, `--multiplayer`, `--pass-count`).

- Put scenarios/hooks in `tools/simulation/` (`registry.py`). Mark scenarios whose `prepare()` completes all comparisons with `prepare_only: True`; paused `draw` scenarios run `plain` only, `gui` and 1-tick scenarios run `snapshots` only, and multi-tick scenarios run both modes (`scenario_runner.scenario_modes`). Share identical setup warmups via `Job.cached_reference`, and let CI reuse the prebuilt `gui-input/libopenttd_gui_input.so` from `runtime.export()`.
- A known divergence fails until fixed: give it an [issue](porting.md), never a new `MASKS` entry.
- `python3 tools/harness_inventory.py` guards `MASKS`, comparisons, unread scenario keys and the [scenario budget](porting.md#evidence); run it with `--write` after changing comparisons or `MASKS`; also `python3 tools/run-comparisons.py --record` for comparison cases.
- A game that logs its commands (`-d desync=1` or higher: every `snapshots` run and each world, except `gameless` scenarios such as `gui-bootstrap` that exit before starting a game) has its `commands-out.log` compared whole: each command, and each warning of a cache that differs from its recomputation, which the game repairs before a save could show it.
- Inputs/saves: [community content](../migration/community-ai/README.md), [evidence](porting.md#evidence), [saves](../migration/saves/README.md). OpenTTD 15.x is the save-compatibility scope ([ADR 0002](adr/0002-original-game-is-the-specification.md)); only the bundled version-211 internal fixture `regression/stationlist/test.sav` remains for `disasters.py` behaviour. See [speed](speed.md), [deep checks](deep-checks.md).

### Worlds

`world-*` scenarios are whole games ([`worlds.py`](../tools/simulation/worlds.py)): current AIs that compete, game scripts, sets of add-ons, every climate, and settings that differ on purpose. They run their full length as ordinary games, with every command, script log line and monthly save compared, and their first months in the slow mode that checks each cache every tick.

- **Promises.** A world names what must happen while it runs, such as `"moved/rail/MGLV": 1` or `"subsidy_won": 1`. [`ledger.py`](../tools/simulation/ledger.py) counts it in the original from saves and commands. A script that dies, or never starts, breaks a promise; the comparison alone would call two idle games equal.
- **`everything` and `everything-modern`** play what no competitor does. [`WorldTycoon`](../tools/world-tycoon-ai/main.nut) builds a line for each rail type, a street with buses, trams and articulated vehicles, an airport of each kind, and then changes something every ten days; [`WorldDirector`](../tools/world-director-game/main.nut) does what only a game script may. **Add a behaviour** as a work of one of them and promise `work/<name>`.
- **Grown worlds** go on from a save that the original alone played for years ([saves](../migration/saves/README.md#grown-worlds-1624)).
- `python3 -m tools.simulation.worlds audition NAME [--months N]` plays the original alone, twice at once, and prints the ledger; it refuses a world that the original does not repeat. Do that first: it takes about a minute.
- A script waits for its commands, so nothing in it may run inside a native call: call `body()`, never `body.call(this)`. A test mode lasts until its function returns, not its block.

### Planted faults

[`tools/planted_faults.py`](../tools/planted_faults.py) measures what the suite notices. In a scratch checkout it makes thousands of expressions of the Rust game (`openttd-core`, the `openttd-strgen` library, `openttd-kernels` and `openttd-gui`) able to go wrong in one way each (a negated condition, a boundary, a constant, a dropped operand or statement), all in one build, and switches one on per game. It omits `openttd-crypto` (no dependency on `openttd-core`), `openttd-gui-input` (preloaded harness helper, not game code) and `rust/openttd-strgen/src/main.rs` (standalone build-time `strgen` CLI).

```sh
git worktree add --detach .local/worktrees/planted
python3 tools/planted_faults.py plant .local/worktrees/planted --count 3000 --seed 7
python3 tools/planted_faults.py build .local/worktrees/planted
BUNDLE=.local/worktrees/planted/.local/bundle OUT=.local/faults
python3 tools/planted_faults.py reach --bundle $BUNDLE --out $OUT            # which scenario runs what
python3 tools/planted_faults.py run --bundle $BUNDLE --out $OUT --count 400  # which one notices
python3 tools/planted_faults.py report --bundle $BUNDLE --out $OUT --missed
```

- Hours of a free host; `reach` and `run` continue where they stopped. `--out` belongs to one planting, bundle and state of the scenarios; any other is refused there. `report` separates semantic diffs and crashes from timeouts and harness errors, and warns when a partial run creates survivorship bias.
- **Limits — never use alone to delete scenarios.** It samples a small fraction of mutable Rust expressions (statistically insufficient on its own to prove a subsystem has zero regressions), and it skips C++ code (`src/`), table/constant data (`table/`, `townname_data`), `openttd-crypto`, build-time `strgen`, memory faults, other platforms, and `-vnull` visual/pixel/blitter output (`-vnull` runs window and drawing code while comparing no pixels). Never delete scenarios covering still-C++ code, visual/pixel/blitter output (`draw-*`, `gui-*`), OS-specific paths, or rare deterministic edge cases solely from `planted_faults.py` reach or sampling.
- A missed fault is a gap, or changes nothing that a game can show: read each one.
- It informs [steering](skills/steer/SKILL.md) and deletions alongside human/agent code inspection. It is no gate, and an implementer does not run it on its own port.

### Windows (`gui-*`)

A `gui-*` scenario gives both games one script of mouse and keyboard input on a clock that moves only when they sleep, and compares every frame, the commands sent, the exit save and the configuration files (`tools/simulation/gui.py`; its preloaded library is `rust/openttd-gui-input`).

- **Add one** to `SCRIPTS`, from `click`, `drag`, `wheel`, `key`, `text`, `paste`, `move` and `pause`. Give each step a label that says what it does, and name the commands the script must send. Positions are pixels at 640x480.
- **Read positions** from `python3 -m tools.simulation.gui NAME --where`, which prints every window that is open after each step of the original, with the ID, type and middle of each widget (`gdb` reads them, `gui_where.py`). Then look at every image that the command writes without `--where`, one for each step: a missed click gives equal frames too. The check fails a step that changes nothing on the original's screen, unless it is `unseen(...)`, but moving water or vehicles hide a miss from it.
- **A menu entry** is two steps (`opens`): the one chooses it, the other closes the window. In a scene where nothing else moves, the second fails if no window opened. Any other change of the frame satisfies it too, so pause the game, use a blitter without palette animation, and look at the images.
- **Options of a script:** `editor` starts the scenario editor; `additions` pauses the save, gives the player money and adds what a game script would have (a goal, a story page, league tables); `shows_folder` gives both games one path and one amount of free space, for the windows that show them; `pickers` gives the save the objects and houses of `newgrf_pickers.py`; `favourites` names the groups of `favs.cfg` that the original must write, in order; `complaints` names what it must say about a NewGRF; `changes` sets fields of the save, and `changed_by` is a function that writes any other copy of it; `seed` generates a map of 64 by 64 tiles in place of a save.
- **A failure** names the first step that differs, its rectangle, and an image of the original, the candidate and the differing pixels in red. Frames alone point to drawing or layout; frames and commands to input or a click handler; configuration alone to settings or window sizes.
- **Not observed:** fast forward without a speed limit (it never sleeps, so the library stops the game), threads, OpenGL, full screen, other screen sizes, input methods and the clipboard of a system (`paste` uses the one of SDL's dummy driver).

## Platform linkage

`rust_archive(build)` (`tools/migration.py`) locates the archive; `tools/check-rust-platform.py` checks linkage and refusals. Local builds link the game and the test programs with one Rust archive (`OPTION_RUST_SHARED_TEST_ARCHIVE`); instruction builds and CI compile a separate one for the test programs, which `rust_test_archive(build)` finds in either mode.

### Windows MSVC

- VS 2022 MSVC, x64, single-config Ninja, `RelWithDebInfo`, `OPTION_USE_ASSERTS=ON`, static release CRT, `x86_64-pc-windows-msvc` std; CMake refuses others.

## Shared-code checks and port metrics

Quick runs all except `port-metrics.py`; baselines only shrink. To measure a window, check out a commit of `rust-migration` and pass its first commit as `--base-ref`; from a branch with commits of its own the gates count only those.

| Tool (`tools/...`) | Checks |
| --- | --- |
| `shared-accessors.py` | [Shared accessors](porting.md#callees-and-shared-accessors). |
| `rebound-callees.py` | Duplicate bindings / forwarded fields. |
| `rust-only.py` | `WITH_RUST` conditionals in `src/`. |
| `ffi-bool-returns.py` | Rust-defined C `bool` returns. |
| `orphan-exports.py` | Unused exports/declarations/functions (`--help`). |
| `port-metrics.py` | Line counts/retirement (`.local/growth-inputs` cache). |

`growth-ratchet.py` and `code-standards-inventory.py` (except `--gate`) keep what they read from a commit's tree in `.local/commit-results` for every worktree (`commit_cache.py`): a changed commit, tool source or parser version is read again. The inventory also keeps what it parsed from each file there, so a new commit parses only the files it changed.

No checker catches copied header helpers/constants. Report `rust_code` vs `rust_text` separately; line metrics never claim behavioral completion.
