# Infrastructure

<!-- Add a new entry at the end of this file. -->

## Rail and road introduction and construction availability (#440)

- Rust owns: Rail/road type availability and validation, engine aggregation, date-introduction fixed points and rail introduction reducer.
- C++ keeps: Type and engine specs/defaults, company masks and presentation.
- Limits: These remain #156 gaps: live GameScript construction, editor/generation commands, legacy saves and GUI scheduling.
- PRs: #447.

## Rail/road definitions, translation and saved identity (#476)

- Rust owns: Rail/road/tram reservation, property interpretation, allocation/reset/publication, lookup, translation, saved-label conversion, sorted lists and masks; cargo/rail/road/tram translation-table loading. Since #1098 every body is one function under its original's name (`type_registry.rs`, `type_definitions.rs`), the four masks are statics C++ binds references to, and the saved label lists hold `LabelObject`s.
- C++ keeps: `RailTypeInfo`/`RoadTypeInfo` storage and default tables, `ResolveRailTypeGUISprites`/`ResolveRoadTypeGUISprites`, the sort with `CompareRailTypes`/`CompareRoadTypes`, `AddStringForMapping`, `GRFFile` storage and RAIL/ROTT serialization. Rust reads a type through `RailTypeInfoRef` or `RoadTypeInfoRef` and writes it through one store per member in the registry's two tables; a file's six type members are `GRFFileRef` readers.
- Limits: Rendering/resolver ownership, historical save variants and GUI scheduling remain outside this component. `engine.rs` stores company availability through the availability table until its pass (#734).
- PRs: #481, #1098.

## Rail signal blocks and fixed work sets (#219)

- Rust owns: Signal-block exploration, immediate update/propagation, first-segment classification and 64/256/128 work sets.
- C++ keeps: Public signal constants, map/pools and rendering.
- Checks: Default `signals` simulation.
- Limits: These remain #156 gaps: real tbd/global propagation overflow, threaded play and arbitrary mod layouts.
- PRs: #245.

## Rail track, depot and signal commands (#265)

- Rust owns: Rail track build/remove/drag, depot construction/removal, signal commands and autofill, rail conversion and tile clear, owner-change, autoslope/terraform and build-above policy.
- C++ keeps: crossing and depot writes and drawing. Map reads but the reservation and signal-variant readers, the nested commands, the conversion iterator and the affected-train list are Rust since #1046 (below).
- Checks: `python3 tools/migration.py simulate signals-rail-commands --jobs 2`.
- Limits: These remain #156 gaps: coast/half-tile water and PBS path-end removal.
- PRs: #270.

## Road track, depot and conversion commands (#266)

- Rust owns: Road removal permissions and slopes, single/long build/removal, depots, clear/owner/nearest-town updates, terraform, conversion, build-above, prices and tile clearing.
- C++ keeps: Road-type allocation, drawing and map services.
- Checks: Default `roads-commands` and `roads-commands-reload` scenarios.
- Limits: The fixture declares builtin-like road-type inputs; external NewGRF programs and legacy save variants remain #156 gaps.
- PRs: #290.

## Road stop bays and drive-through entries (#354)

- Rust owns: RoadStop status and drive-through entries, bay admission/freeing, entrance status, `GetByTile`, continuation, `GetNextRoadStop`, `Enter`/`Leave`, joining/splitting, `Rebuild`, `CheckIntegrity`, destruction and `AfterLoadRoadStops`.
- C++ keeps: Shell, pool, links, station stop lists and vehicle reads.
- Checks: `stations-commands-road-stops` and `stations-commands-road-stops-reload`.
- Limits: These remain #156 gaps: articulated bay refusal and unreachable `include` duplicate.
- PRs: #362.

## Waypoint construction and command policy (#366)

- Rust owns: Deleted-waypoint reuse, rail/road axis selection, tile validation, rail/road/buoy construction, buoy removal, naming, rename and sign-move policy; the rail waypoint's tile layout (`RailStationTileLayout`, read from the Rust `StationSpec`'s layouts, as the rail station build reads it).
- C++ keeps: Waypoint/BaseStation shells, spec allocation, map setters, presentation and command costs.
- Checks: `python3 tools/migration.py rust-checks` and `python3 tools/migration.py simulate stations-commands-waypoints stations-commands-waypoints-reload stations-commands-commands stations-commands-reload water-commands`; the definitions fixture's two-tile waypoint of a custom layout (`station-resolver-console.hpp`).
- Limits: These remain #156 gaps: external station/road-stop GRFs, exhausted pools/spec lists and legacy saves.
- PRs: #369, #1227's second PR.

## Animated-tile scheduling and shared animation control (#385)

- Rust owns: Animated-tile queue, scheduling/control, trigger traversal and dispatch.
- C++ keeps: Map frames/bits, road records, pools/specs/PSA, resolvers and ANIT serialization.
- Checks: `python3 tools/migration.py simulate objects-gaps objects-reload effects-controllers-1`.
- Limits: Area/spec/member/mask reads and initial RNG before area are source-compared, not independently traced (#156). Historical/pre6/TTO saves, external GRFs, GUI threads and raw>=64 outside pinned Linux compilation remain #156 gaps.
- PRs: #389.

## Complete PBS reservation service (#367)

- Rust owns: PBS reservation reads/writes, platform scans, traversal, loop termination, train selection and waiting policy.
- C++ keeps: Map bits.
- Checks: Default rail-reservation, reload, controller and signal scenarios.
- Limits: These remain #156 gaps: external NewGRF trigger reentry, custom railtype turn flags, legacy conversion and threaded GUI coverage.
- PRs: #370.

## Track follower and platform length (#560)

- Rust owns: Rail, road and water track followers, admission, reversal, tunnel/bridge/platform skipping, reserved-track masking, errors, speed limits and station platform-length scans.
- C++ keeps: Map storage, vehicle shells and unmoved record fields; follower reads use the shared map descriptor.
- Limits: These remain #156 gaps: arbitrary NewGRF combinations, legacy saves and exhaustive map layouts.
- PRs: #569.

## Sign lifecycle and depot renaming (#586)

- Rust owns: Sign allocation eligibility, place/rename/move/delete command policy, edit permissions, UTF-8 limits and depot name uniqueness/reset policy. Sign heights call the movement owner directly.
- C++ keeps: Sign/depot records, pool and string storage, whole allocation/assignment/positioning/deletion and viewport operations, default depot naming and window refresh.
- Limits: GUI pixels, threaded GUI scheduling, arbitrary mod layouts and historical save variants remain outside the targeted scenario evidence. Interactive RNG is unsaved; command evidence observes it after deterministic seeding.
- PRs: #605.

## Original signal header and segment vocabulary (#734)

- Signal exploration and the fixed work sets use the original flags, segment-state names, track-bit masks and `SmallSet` helper vocabulary. Raw values, queue capacities, traversal order, callback observations and propagation decisions are preserved.
- `signal.rs` is a finished file: it reads the map in place through one map view per entry, with the original's accessors and assertions, and Rust callers reach the five original entries through typed `signal::Context` functions. Raw adapters serve the unfinished callers.
- Map/pool storage, commands, rendering and native facades remain in C++; no service or interface is added.
- Limits: Existing raw-domain and overflow qualifications, arbitrary mod layouts and threaded play remain on #156. Other signal/rail vocabulary remains in the cleanup workset.
- PRs: #772, integrated in #776; #956.

## Track helpers, rail map readers and rail type readers (#1046)

- `track_func.rs`, `rail_map.rs` and `rail.rs` are finished files. Each `track_func.h` helper but `TrackToOppositeTrack` (#1027 part 3) and the uncalled `TrackExitdirToTrackdir` has one definition under its original name, with the original's wrapper types and assertions through the caller's `check`; `rail_map.h`'s readers are `World` methods over `TileIndex`; `rail.cpp`'s bodies and `rail.h`'s unions and compatibility and power tests are Rust ports.
- `RailTypeInfo` stays a C++ record in `_railtypes`: `rail::get_rail_type_info` resolves a rail type once to a `RailTypeInfoRef`, whose methods read one member each through the shared table's `rail_type_*` readers.
- `_raw` adapters with integer signatures serve the files no pass has finished. The NewGRF resolver's rail type readers stay for its pass.
- `rail.h`'s cost helpers (`RailBuildCost`, `RailClearCost`, `RailConvertCost`) and `RailNoLevelCrossings` are `rail.rs` ports over the `cost_multiplier` and `flags` readers.
- PRs: #1054.

## Rail track, depot and signal commands (#1046)

- `rail_cmd.rs` is a finished file: the 17 command and tile-proc bodies of `rail_cmd.cpp` are `Ctx` methods under the original's names, over one map view and one PBS context per entry, each command taking an argument struct with the original's parameters. The single-rail, single-signal and conversion commands nest in Rust under `command::nested`; reservations, YAPF notification, level crossing updates and `Train::ConsistChanged` are direct calls to their Rust owners.
- C++ keeps: the command facades and `CmdBuildRailroadTrack`, `CmdRemoveRailroadTrack`, `CmdBuildSignalTrack` and `CmdRemoveSignalTrack` (until the command table is ported), the map writers, the reservation and signal-variant readers, depots, company pools and every `CommandCost`. `RailCommandServices` keeps 13 slots, most for the road, tunnel, water, depot and station commands.
- PRs: the workset 10 part 2 PR.
