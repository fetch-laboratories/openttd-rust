# OpenTTD-Rust migration tools

Building, local checks and the comparison harness. CI is in [CI](ci.md).

## Repository and reference

| Item | Location |
| --- | --- |
| Fork and `origin` | https://github.com/fetch-laboratories/openttd-rust |
| `upstream` | https://github.com/OpenTTD/OpenTTD.git |
| Integration branch | `rust-migration` |
| Original | OpenTTD 15.3, `14ec60f248547d4d062a1160f0fc26d742319888`, pinned in `migration/baseline.json` |
| Shared reference worktree and build | `.local/reference/openttd` and `.local/build-reference` in the main checkout |
| Candidate build | `build-rust` in each worktree; the game is `build-rust/openttd-rust` |
| Rust crates | `rust/openttd-core`, shared host-buildable primitives; `rust/openttd-kernels`, the staticlib game umbrella; `rust/openttd-strgen`, the master language file's string-ID assignment (target layout in [workspace crate boundaries](design/reader-pool-placement.md#workspace-crate-boundaries)) |

- Read the original from any worktree with `python3 tools/migration.py original show FILE[:A-B]` or `original grep PATTERN [PATH ...]`, which run `git show <baseline commit>:src/FILE` and `git grep PATTERN <baseline commit> -- src/`; `original path` prints the reference worktree after checking it is clean and at the pin.
- Direct CMake builds need the pinned commit object for the native-test oracle headers: `git fetch --no-tags --depth=1 origin 14ec60f248547d4d062a1160f0fc26d742319888`.

## Prerequisites and host

Native Linux builds need a C++20 compiler, CMake, Ninja, Python 3.11 or newer, the libraries in `COMPILING.md`, OpenGFX and the Rust toolchain pinned in `rust-toolchain.toml`. Node.js runs `tools/test-ci.py`; an authenticated `gh` sends CI requests.

```sh
sudo apt-get install build-essential cmake ninja-build python3 pkg-config \
  libsdl2-dev liblzma-dev libpng-dev libcurl4-openssl-dev libfreetype-dev \
  libfontconfig-dev libharfbuzz-dev libicu-dev liblzo2-dev openttd-opengfx
```

- This host runs Ubuntu 24.04 x86-64 with these packages plus `valgrind`, `ccache`, `unifdef` and `gdb`. Keep `.local/deps` absent here: the driver puts it ahead of the system on every compiler, library and pkg-config path.
- `tools/bootstrap-local.py --install` is for an Ubuntu 26.04 host without administrator access. Do not run it here.

### Hardware

- Since 2026-11-23 the host has an Intel i7-4790K with four cores and eight threads at up to 4.4 GHz, 32 GB of DDR3-2133 as the user reports it, and a 4 TB SSD that holds the system and all output ([output disk](#output-disk)). The GTX 970 graphics card plays no part: games run with the null or SDL dummy video driver and draw in software.
- From 2026-11-05, when the project moved to this machine, until 2026-11-23, the same processor ran without the user's overclock (they report 4.0 GHz and DDR3-1333), on a 220 GB SSD with output on the hard disk. Wall times, compile-step times, speed-pass wall ratios and per-hour pace from before 2026-11-23 do not compare with later ones. Instruction counts do: they do not depend on clock, memory or disk speed.
- A quiet speed pass on 2026-11-23 timed the unchanged original game within 4% of its 2026-11-05 times, faster or slower by scenario: one game on one thread barely gained. All eight threads now hold 4.4 GHz under load, so parallel builds gain more than single games.

## Build and verification

| Command | Use |
| --- | --- |
| `python3 tools/migration.py rust-checks` | The four Cargo checks (fmt, check, clippy, test), without building the reference. Run Clippy only this way, so the ratchet's replay of the same command stays cached. |
| `python3 tools/migration.py build` | Build both games without tests. |
| `python3 tools/migration.py verify` | Cargo checks, both games and both CTest suites. Logs go to `.local/verification/<timestamp>/`. |
| `python3 tools/migration.py tools` | Build the native Rust generators. |
| `python3 tools/migration.py simulate`, `coverage`, `deep` | See [simulation comparison](#simulation-comparison), [coverage](#original-simulation-coverage) and [deep checks](deep-checks.md). |
| `python3 tools/run-comparisons.py` | Run every `tools/*-comparison.py`: the component comparisons, not the simulation scenarios. |
| `python3 tools/migration.py exec -- CMD ...` | Run one command, such as `cargo test -p openttd-kernels`, in the driver environment. |
| `python3 tools/migration.py fmt` | Format the Rust workspace and the Python Quick checks, at the pinned versions; `--check` only reports, `--fix` also applies Ruff's lint fixes. It stages nothing. |
| `eval "$(python3 tools/migration.py env)"` | Set the driver environment in a shell that runs many commands. |
| `python3 tools/git_hooks.py install` | Install the pre-push, pre-commit and commit-msg hooks. |

- Run the candidate with `./build-rust/openttd-rust -X`, which avoids the global game folders.
- `rust-checks` runs Linux test binaries through `tools/crash_stacks.py` as Cargo's runner. A binary killed by a core-writing signal (SIGSEGV, SIGABRT and the like) gets every thread's stack from its core with `gdb`, printed whole in the failed step's output and kept in its log folder under `crash-stacks/`. On CI the script points `kernel.core_pattern` at its own folder and installs `gdb` after a crash; locally it reads a core only where the host's pattern writes a file (not apport), and otherwise prints the command that reruns the binary under `gdb`. The 32-bit, Windows and macOS test steps call Cargo directly and are not covered.
- `table::strings` is generated by `openttd-kernels`' build script, which derives each `STR_*` ID from `src/lang/english.txt` with `openttd-strgen`. Every CMake build runs `openttd-strgen` against the `table/strings.h` its C++ strgen wrote and fails on any differing name or value before linking the game or its native tests.
- Supported targets: native GNU/Linux x86-64 (aarch64 builds but no CI job tests it), Emscripten and the scoped [Windows MSVC mode](#windows-msvc). Unsupported / deferred during the rewrite: 32-bit Windows, macOS (deferred until after the rewrite, [ADR 0044](adr/0044-supported-targets-no-releases.md)), other platforms, cross compilation.

### Quick cleanup checks

[Quick](ci.md#jobs-and-profiles) runs the Cargo checks and these gates; `python3 tools/preflight.py` runs them all locally, against the merge base of `--base` (default `origin/rust-migration`) and the head. It runs `--jobs` steps at once (default half the host's threads, at most four), Quick's Rust checks and then the longest of the last run first; `--jobs 1` runs them in workflow order. A failure of the Rust checks (fmt, check, Clippy and tests, about a minute) stops the other steps and lists them: the Rust code must change before the next run, and the run no longer waits out the slower steps (#1103). `Force-warn Rust lint debt ratchet` always runs after the Rust checks finish so the two never contend on Cargo's target directory (#1170). `--keep-going` is only for diagnosing multiple failures at once: it bypasses the early stop and spends a full run on every Rust failure. A run that includes the probe compile refuses to start while `build-rust` predates the branch's latest base merge and its generated ABI differs from the tree's, since the adapters would link against the old build: run `python3 tools/migration.py build` first, or pass `--stale-build` to run anyway (#1170). Each full run, and each `--step` run of the Rust checks, the probe compile or steps of which one has no recorded time or whose last times sum to a minute or more, first waits for one of the clone's two build slots, which `migration.py`'s builds and Rust checks also take, printing what holds them; a lone run waits for nothing (#1178). When both build slots are busy on a normal full run, the Rust checks run first under one dedicated early-rust slot (capped at two jobs and two test threads) so a Rust failure does not wait behind two full builds (#1170). `--runs SINCE` counts this host's full runs since a UTC date, with their median, total time and minutes waited for a slot. Quick's `tools/test-*.py` regression checks (one step on CI, one file after another, its loop `TOOL_TESTS` in `tools/quick_workflow.py`) run in preflight as one step a file, `Python maintenance regression checks: test-NAME.py`, so the files share the jobs and no chain of them outlasts the run (#1170); `--step test-NAME.py` reruns one. Run one gate with `--step NAME`, which runs the Quick steps whose name contains NAME (`--list` names them) with Quick's pinned versions and base. `python3 tools/preflight.py --fast` is the seconds-long check before a commit: the pre-push hook's fast tier and Quick's Ruff and ty lines, with no stamp. Preserve the original's casts and control flow: a faithful truncation must not become a checked conversion to reduce debt.

| Command | Fails on |
| --- | --- |
| `python3 tools/lint-ratchet.py clippy --base-ref origin/rust-migration` | More or larger force-warned Clippy diagnostics than the merge base's `migration/clippy-debt.json` allows, or a measured row larger than the row the change records there. |
| `python3 tools/lint-ratchet.py ruff --base-ref origin/rust-migration` | The same for C901 and PLR0911/12/13/15 over `tools/`, against `migration/ruff-debt.json`. |
| `python3 tools/lint-policy.py --base-ref origin/rust-migration` | Weaker lint configuration, new Rust `allow`/`expect` or Python `noqa` sites. |
| `python3 tools/growth-ratchet.py --base-ref origin/rust-migration` | Growth in tools C++, fork-added `src/` test C++, Rust exports and callback fields. With `--event push`, each first-parent merge of the range is judged against its own first parent and its own PR's records. |
| `python3 tools/refactor-proof.py --base-ref origin/rust-migration` | A claimed release-archive equivalence that does not hold. |
| `python3 tools/code-standards-inventory.py --gate origin/rust-migration` | A game-crate Rust file under `rust/*/src/` (excluding tool crates such as `openttd-strgen`) gaining a raw adapter or export call, an internal `execute: bool` parameter, a `GameState<Vec<...>>` scratch pool or a command over seven parameters, against the merge base; a file new since the base is compared with empty text. No list names the files (#1221, multi-crate in #1256). |
| `python3 tools/check-rust-workspace.py` | Workspace hygiene violations (`M-CARGO-WORKSPACE`, `M-NO-GLOB-REEXPORTS`, `M-CRATES-IN-WORKSPACE`); `--feature-powerset` checks additive feature combinations (skipped in local preflight when manifests and feature gates did not change, always run on CI). |
| `python3 tools/update-third-party-notices.py --check` | `rust/THIRD_PARTY_NOTICES.txt` out of sync with `Cargo.lock` (`--write` regenerates it). |

- Function length, nesting and cognitive complexity are not measured ([ADR 0058](adr/0058-microsoft-rust-guidelines-and-ratchet.md)).
- When a ratchet reports `rename not recorded` or `debt not recorded`, or lint policy prints a ready carry, run the same command with `--write`.

#### Cleanup records

A change's carries and exception proposals go in `migration/cleanup-records/<branch with / as ->.json`, a JSON list of records, not in the PR body. The checks name any malformed field. A merged PR's file is inert at every later base; `--write` touches only the branch's own file, so a file pass leaves every other file in place, and each interval's tools batch deletes the merged ones with `python3 tools/lint-policy.py --retire-records`.

- **Carry**: a rename or move that keeps a lint row or suppression site. `{"kind":"carry","tool":"clippy"|"ruff"|"rust"|"python","from":"<base key>","to":"<head key>"}`; it needs no review. The tools print ready carries.
- **Lint exception** (`kind: lint`) or **suppression** (`kind: suppression`): add only the exact item or site row, and give `tool`, `site`, `operation`, `source_contract`, `reason`, `retiring_owner`, `retirement_condition`, and `before` and `after` (lint: the item's magnitude lists; suppression: occurrence counts). A lint exception's change also records the item's row, with the ratchet's `--write`: a merged record allows nothing to the next change. Module-wide attributes, lint groups, new `noqa` and weaker configuration are not accepted.
- **Cast reason**: an item-scoped `allow` or `expect` of `non_upper_case_globals` or the Clippy `cast_possible_truncation`, `cast_possible_wrap` or `cast_sign_loss` lints needs no record when its `reason = "..."` names the original definition or cast it preserves.
- **Growth exception** (`kind: growth`): the `counter` and `added` mapping the check prints, plus `reason`, `existing_alternatives`, `retiring_owner` and `retirement_condition`.
- **Archive proof**: `{"kind":"refactor-proof","method":"archive","renames":{}}`. A proof is not behavioural coverage of unexercised branches. A proof with renames needs an acceptance at the tested head itself; the carry rule below covers growth, suppressions and lint exceptions only.
- **Acceptance** (growth, lint exceptions and suppressions): the independent reviewer's attributed report repeats each proposal as `{"head":"<full SHA it reviewed>","accept":[<proposal>]}` in a `cleanup-acceptance` fence; a block whose `head` is not a full 40-digit SHA fails the gates. An acceptance matches a proposal on every field but its wording (`reason`, `retiring_owner`, `retirement_condition`, `existing_alternatives`, `source_contract`), so rewording keeps it, and it holds at any later head whose record is unchanged: an edit to the excepted file or item keeps it, and [review](workflow.md#review) covers that edit. A change to `counter` or `added`, or to a suppression's or lint exception's `tool`, `site`, `operation`, `before` or `after`, needs a new acceptance. The exception is a suppression of `unsafe_code`: its acceptance holds at its `head`, or later only while the item's code is unchanged, since an accepted `unsafe` is an argument about one body. Its comments, `# Safety` section and `SAFETY` lines included, are not its code.
- **`allow` and `expect`**: lint policy keys a Rust suppression with `expect` spelled `allow`, so a site, a record, a carry and an acceptance hold across the two keywords, and an `unsafe_code` item whose lint attribute changes only its keyword or `reason` keeps its code.
- **Pending review**: a growth, suppression or lint exception with a record but no acceptance prints `pending review`. It passes preflight, PR runs and requested runs, and fails in the merge group. The gates read the event from `--event`, then `GITHUB_EVENT_NAME`, then default to `pull_request`. A site or growth with no record fails on every event. `ci.py enqueue` refuses while any record lacks its acceptance, naming each one.

### Generated ABI probes and fixture defaults

- Add ABI declarations to `layouts!` in the owning Rust module, with `rust_field => cpp_field` for aliases and `width field: RustType` for a native-width check. Add no second C++ field list or numeric type ID.
- Fixtures specify the callbacks they use; other callback defaults abort.

## Original simulation coverage

`python3 tools/migration.py coverage --jobs 4` measures the default scenarios' coverage of the pinned original into `.local/coverage`. Re-measure after scenario inputs change. It is neither equivalence nor integration evidence. `--timeout SECONDS` sets the per-game limit (default 600).

## Compiler cache

Cache build outputs only when the key covers everything that determines them; do not cache test results. Worktrees share the main checkout's reference, reference build and `.local/compiler-cache/`. After a configure-time environment change, such as a dependency prefix, use a fresh build directory: the driver skips CMake configure when the cached `-D` values match.

A build reruns the compile of every object whose source, header or generated ABI header changed, and the cache may serve some of those reruns from text any worktree has compiled before. So a new worktree costs about a minute more than a warm one, while a change to a header that core headers include recompiles most of the 575 objects in either: port merges in late November changed the inputs of a median of 377, and on the builds measured nearly all of those missed the cache, about seven minutes at five jobs on an idle host ([#1070](https://github.com/fetch-laboratories/openttd-rust/issues/1070)). Most of those edits changed tables that C++ fills for Rust. Since #1074 those tables live in `src/rust/*_table.h` headers and the generated `abi-record-setting_addresses.h`, which reach 20 objects or fewer each, while `services_ffi.h` (354), `vehicle_ffi.h` (209) and `abi-record-settings.h` (404) keep only carriers, accessors and forward declarations ([porting](porting.md#boundary)). `python3 tools/retrospective.py rebuilds [REV ... | --since DATE]` counts, in a built tree's `ninja -t deps`, the objects whose inputs each merge changes, and `--reach HEADER` the objects that include a header.

## Output disk

All output lives on the SSD in ordinary folders, and each worktree's `.local` is a real folder ([ADR 0050](adr/0050-output-on-the-ssd.md)). No Git hook makes links.

- Until 2026-11-23 output lived on the hard disk behind symlinks, and records from then embed `/mnt/storage/openttd-rust/` paths. That folder now links to `~/storage/openttd-rust`, where `main-local` links to the main checkout's `.local` and each live `worktree-local/<key>/local` to its worktree's `.local`, so old paths still resolve while the hard disk is mounted. Write no new path through them.
- `~/storage/openttd-rust` also keeps what had no live owner: output of removed worktrees, `old-host-ubuntu2604-20261105` from the previous host, `overhaul-20261106`, and the old offload script and log.
- The checkouts in `.local/worktrees/root-*` were made on the hard disk, so their build files name `/mnt/storage` paths. The `root-profile-*` ones are kept as evidence; do not rebuild in them.

## Simulation comparison

`python3 tools/migration.py simulate` builds both games and runs `tools/simulate.py`. `simulate --list` (with any selectors) prints the scenario names and builds nothing; it takes a run's options and refusals. Scenario comparisons run on CI, not on this host; run one locally only by name, to diagnose a failure ([ADR 0020](adr/0020-scenario-comparisons-on-ci.md)). So an ordinary `simulate` that names no scenario, or an empty one, refuses before any build unless it passes the driver's `--all`; `--list`, `--instructions`, `--threaded`, `--multiplayer` and the fixture preparations run no whole set and need none. `--all` with a scenario name or `--pass-count`, or outside ordinary `simulate`, refuses. `--pass-count` counts the candidate's loop instructions in the named scenarios, for a pass's base and head; it builds as `--instructions` does.

- Add scenarios and their prepare and check hooks to the component's module in `tools/simulation/`; `tools/simulation/registry.py` assembles them, and a hook for other modules' scenarios goes in its `SHARED_HOOKS`.
- `MASKS` (`tools/simulation/savegame.py`) masks the random save ID, build revision, NewGRF version and the original's uninitialized `round_trip_time`; a port touching the last needs its own check. The session probe's TTO load leaves out the six reliability and duration fields of the default engines, which the original seeds from an unset engine index (#1252, `old_saves.without_unset_engine_index`), and the seventh, their derived `reliability`, only for an engine where one of those six differs (#1252). Record a known port divergence in `KNOWN_FAILURES` by first divergence and an open issue, not as a new mask.
- After changing scenarios, comparison cases, `MASKS` or `KNOWN_FAILURES`, run `python3 tools/harness_inventory.py --write`; after changing comparison cases, `python3 tools/run-comparisons.py --record`. Quick fails on an unrecorded change.
- `network-protocol-loopback` bounds each session wait at 120 seconds (or the game timeout when smaller). A client stuck in the original's `TCPConnecter` race (#693, #1016) fails that wait with `TCPConnecter stuck in Resolving (#693)`, and the session runs once more, under three conditions: `src/network/core/tcp_connect.cpp` and `src/thread.h` equal the pinned original's, checked at run time; at most one retry per scenario run, across both server roles; and each retry prints a `::warning::` annotation and sets `network_protocol_retries` in the shard report. A second stall fails. `content-protocol` has no retry.
- Community AI, arctic and NewGRF scenarios use pinned downloads ([input setup](../migration/community-ai/README.md), [evidence](porting.md#evidence)). Saves are described in `migration/saves/README.md`.
- A save's main viewport is put on its map at launch. The original moves a loaded viewport whose centre is off the map only when a 1 ms clock gate in `UpdateWindows` opens, so such an input makes both games' exit saves depend on host timing ([#1216](https://github.com/fetch-laboratories/openttd-rust/issues/1216)). `prepare_game` passes every `kind: save` input through `viewport_input` (`tools/simulation/savegame.py`) for the game's screen (640×480, or 64×64 when profiled): a save whose centre the map clamp leaves alone launches as it is; otherwise the game loads `input-viewport.sav` in its run folder, an uncompressed copy with only `VIEW`'s x and y moved to the nearest such point. A save from before table chunks, such as the original's `regression/stationlist/test.sav`, is read by its untabled `VIEW` and `MAPS` with `freeform_edges` taken as on, and is refused rather than copied if its viewport is off the map. A save it cannot read, and a scenario that sets a resolution in any form the game's option parser accepts, fail as harness errors. The three Padhattan saves 1996, 2000 and 2016 are the tracked inputs it copies.

See [speed](speed.md) for benchmarks and [deep checks](deep-checks.md) for soak, sanitizer, threaded and multiplayer runs.

## Platform linkage

`rust_archive(build)` in `tools/migration.py` locates the Rust archive. `tools/check-rust-platform.py` checks linkage and refusals of unsupported configurations.

### macOS

- Requires `CMAKE_OSX_ARCHITECTURES=arm64`, a deployment minimum of 11.0 or newer, and matching `SDKROOT` and `MACOSX_DEPLOYMENT_TARGET` for Rust. Linux results do not establish Darwin support.

### Emscripten

- Requires the `wasm32-unknown-emscripten` std, emsdk 4.0.23 and `-fwasm-exceptions`.

### Windows MSVC

- Supported: VS 2022 MSVC, x64, single-config Ninja, `RelWithDebInfo`, `OPTION_USE_ASSERTS=ON` and the static release CRT, with the `x86_64-pc-windows-msvc` std.
- CMake refuses every other configuration, naming the requirement.

## Shared-code checks and port metrics

Quick runs all but `port-metrics.py`, against `--base-ref origin/rust-migration` where they take one. Each baseline file only shrinks.

| Command | Checks |
| --- | --- |
| `python3 tools/shared-accessors.py` | The [shared-accessor rule](porting.md#callees-and-shared-accessors); macros, derived fields and compound callbacks need review. |
| `python3 tools/rebound-callees.py` | Duplicate bindings and forwarded service fields; macros, lambdas, wrappers, some templates and namespace resolution need review. |
| `python3 tools/rust-only.py` | `WITH_RUST` conditionals in `src/`. |
| `python3 tools/ffi-bool-returns.py` | Rust-defined C `bool` returns. |
| `python3 tools/orphan-exports.py` | Rust exports and C++ declarations without production use; tests and harnesses do not count. An export used only by uncalled C++ members needs a row in `tools/uncalled-export-baseline.txt`, and one used only by uncalled free functions a row in `tools/uncalled-function-baseline.txt`, each naming the owner issue that retires it. A C++ free function that nothing calls needs a row in `tools/uncalled-free-function-baseline.txt`, so a change that deletes a function's last caller deletes the function; the `CheckAbi_*` table checks and the platform's entries are exempt. `--report-uncalled` also lists uncalled free functions and those only tests or tools call. |
| `python3 tools/port-metrics.py` | Code-line counts and original retirement, pairing no renames in counts against the pin; `--whole-fork` adds source areas, C++ evidence and exports; `--functions [AREA ...]` adds remaining original lines per file and function. A result is cached by the pin, the two commits, the flags and the tools, in the clone's `.local/growth-inputs`, so a second call at the same revisions, from any worktree, prints it in seconds. |

- No checker detects Rust copies of original header helpers and constants ([porting](porting.md#callees-and-shared-accessors)).
- Metric scope: version 5 (#1221) adds each `*_SOURCE` Python string, C++ that compiles into the candidate (`tools/simulation/stations.py:COMMAND_SOURCE`), to `candidate_cpp_upper_bound` as `embedded_cpp.candidate_shared`, and reports oracle recipes, which patch only the pinned original, as `embedded_cpp.reference_only`; it moves 857 existing lines into the bound and deletes none, and `fork_cpp`, the source census, is unchanged. It names no reference-only evidence file, so a head before fbba823f7e recounts the deleted `tools/migration/crypto-vectors.cpp` inside the bound. Version 4 pairs no renames against the pin (`--no-renames`), so deleted originals are not paired with unrelated fork files through shared licence headers, and keeps version 3's minimal diff (`--diff-algorithm=minimal`); recount earlier endpoints with `--head` and report inventory corrections apart from retirement. No version counts extracted-original comparison fragments (`probe.body(`) in either total. Report a later coverage correction separately from deletion. `rust` totals every file under `rust/`; `rust_code` counts its `.rs` code and `rust_text` its `.txt` oracle and notice data, and the remainder is `.toml`; report implementation and oracle data apart. No line metric claims behavioural completion.
