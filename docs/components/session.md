# Session

<!-- Add a new entry at the end of this file. -->

## Calendar and economy clocks (#527)

- Rust owns: the ten clock members under the original's names, `TimerGame<T>` and `TimerGameConst<T>` for both clocks with typed dates and years, the timer sets with registration, validation and period change, Gregorian and wallclock conversion, `SetDate`, advancement, daily-to-yearly dispatch, the max-year shift of vehicle and link-graph dates, and the bodies of the twelve owner timers (#1101).
- C++ keeps: timer shells and their registration, `UsingWallclockUnits`' settings read, `Vehicle::ShiftDates`, presentation and network services and the scheduled-console exception frame.
- Limits: Gaps remain in historical save versions, full external-AI memory-limit failures or GUI/network scheduling.
- PRs: #539.

## World-generation lifecycle (#546)

- Rust owns: generation mode/dimensions, saved local company, done/abort callbacks, abort request, generating flag, setup, orchestration, rough/rocky terrain, warm-up, completion and cleanup.
- C++ keeps: map/pool allocation, presentation, resource scratch, company backup, callbacks and generation exception frames.
- Checks: Instruction profiling selects the Rust generation entry and the original reference body.
- Limits: Gaps remain in GUI scheduling, arbitrary scripts/NewGRFs, and unexercised exception combinations (#156).
- PRs: #547.

## Simulation-session lifecycle and pause control (#551)

- Rust owns: game mode, pending switch, pause bits, scan requests/callbacks, survey prompt, `StateGameLoop`, `GameLoop`, mode switching, `SafeLoad` recovery, intro/new-game/editor startup and completion, settings publication and `CmdPause`.
- C++ keeps: allocation/decoding, script VMs, networking, presentation, chrono samples, resource/profiling objects and exception frames.
- Checks: Instruction profiling selects Rust state-loop and generation entries for the candidate and C++ bodies for the reference.
- Limits: Calendar non-advancement and a scheduled-console exception have different outcomes. Gaps remain in external GUI/network scheduling, historical saves, and arbitrary script-error combinations (#156).
- PRs: #554.

## Goals, story pages and league commands (#572)

- Rust owns: destination/content validation, command test/execute, page/element ordering and deletion, goal mutations, league ratings/links, GS event eligibility and next-sort counters.
- C++ keeps: pools/records/strings, button packing/getters, windows, rendering, save/load and script VM execution.
- Limits: The port does not claim record-storage or presentation-pixel equivalence. Window presentation remains a #156 limit.
- PRs: [#578](https://github.com/fetch-laboratories/openttd-rust/pull/578).

## Simulation-setting transitions and setting commands (#587)

- Rust owns: through `settings_table.rs`, the simulation callbacks of `settings_table.cpp` (consists; company and client service-interval defaults, ranges and vehicle updates; train and road acceleration and slope caches; airport noise and catchment; road-side, dynamic-engine, height-limit and freeform-edge checks; freeform-edge map writes; timekeeping units and minutes per year, including the editor's link-graph, vehicle and economy-date shift) and the decisions of `CmdChangeSetting` and `CmdChangeCompanySetting`. Existing owners are direct Rust callees: train, ground vehicle, station, station command, engine loading, link-graph schedule, clocks and session. Map reads and writes use `map_func::World`, which gains field-sized stores, and the `tile_map`/`void_map` helpers.
- C++ keeps: opaque setting descriptors (lookup, validation and `IntSettingDesc::ChangeValue` are whole native operations, which reenter these callbacks); `VehicleDefaultSettings`, read and written in place under a pinned layout; ini-named facades; presentation.
- Limits: A ship or buoy on the northern border during a freeform-edge change is not reached. The service-interval refusal is unreachable through `ChangeValue`. The new-game forced-wallclock branch needs a configuration the range callback prevents (#156).
- PRs: [#594](https://github.com/fetch-laboratories/openttd-rust/pull/594).

## Save/load codec and chunk execution (#573)

- Rust owns: through `saveload.rs` and its submodules, the codec state, read buffer and memory dumper, gamma and length encoding, member conversion, references and strings, `SlObject` with its length calculation, the list-like members, the table and compatibility headers, and the save, load, load-check, pointer-fixing and pointer-nulling loops over the chunk registry. The scalar members of `SaveLoad` and `SaveLoadCompat` are Rust-defined bases that the native descriptors derive from.
- C++ keeps: the filters and lifecycle (`SaveOrLoad`, `DoSave`, `DoLoad`, threading), `SlError`, the chunk and struct handlers and their registry tables, `SlSkipHandler` and the default `ChunkHandler::LoadCheck`, the descriptors' `name` and `handler`, and the containers, which Rust reaches through one record per container type. Each handler virtual, container growth and table-header append is a named native frame that returns its exception to the facade; a sub-table is built in a native vector scoped to the build and moved into its handler's `load_description` by a plain leaf once complete.
- Limits: `std::vector<std::string>` loads, 16-bit reference-list lengths, the autolength size mismatch, a throwing `reserve`, and the state at the moment of rejection outside the kept native chunk probes are not observed (#1041, #156).
- PRs: [#627](https://github.com/fetch-laboratories/openttd-rust/pull/627), [#1246](https://github.com/fetch-laboratories/openttd-rust/pull/1246).
