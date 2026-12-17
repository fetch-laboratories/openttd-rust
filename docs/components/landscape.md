# Landscape

<!-- Add a new entry at the end of this file. -->

## TGP terrain generation

- Rust owns: Temporary height map, TerraGenesis stages, height estimation, noise, histogram, smoothing, regional curves and advance/apply loops.
- C++ keeps: Settings, RNG, map storage, progress and abort hooks.
- Checks: Default generation scenarios and native cancellation probe.
- Limits: Maximum-map performance and Windows/macOS runtime parity remain untested.
- PRs: #94; loops moved in #364.

## Landscape scheduler, ground and flooding

- Rust owns: `RunTileLoop` (LFSR walk and saved cursor), seven Rust tile owners; clear, rail, road and tunnel ground evolution; flooding, half-tile rail removal, dry-up, neighbour wakeups and flood-victim traversal.
- C++ keeps: Map arrays and allocation, and the map writes without a Rust port. The clear, rail, road and tunnel/bridge ground loops (`ground.rs`) read the map in place through the shared map descriptor (#274) and write clear density, clear counter, roadside and road-works fields in place; the snow/desert, owned-land, track and any-road-bits reads keep their typed leaves until #565. Standalone water and other owner reads use typed callbacks.
- Checks: the `tile_loop::comparison_tests`, `movement::evidence_tests` and `ground::tests` Rust tests over frozen original observations, the native map-read probe in `src/tests/landscape_tile_loop.cpp`, and `python3 tools/migration.py simulate landscape roads-flooding`.
- Limits: These remain #156 gaps: matrix, editor, NewGRF, threaded.
- PRs: #255; descriptor #351; file pass #963.

## Landscape clear, terraform and level (#348)

- Rust owns: `CmdLandscapeClear`, `CmdClearArea`, `terraform_cmd.cpp`, ordered height/dirty state, recursive propagation, validation, height commit, `CmdTerraformLand` and `CmdLevelLand`.
- C++ keeps: Map arrays and setters, unported tile procedures and presentation.
- Checks: Default `landscape` simulation.
- Limits: These remain #156 gaps: editor, NewGRF, threaded.
- PRs: #353.

## Landscape partial-pixel height

- Rust owns: `GetPartialPixelZ`, the landscape height kernel.
- C++ keeps: The public interface.
- Checks: Rust `landscape::partial_pixel_z_tests`.
- Limits: Original signed-overflow inputs have no equivalence guarantee. The test excludes executed signed-overflow expressions and its bounded corpus does not cover every coordinate pair.
- PRs: #6 and #91.

## Spiral tile traversal

- Rust owns: Square/hole initialization, spiral position and movement, shell jumps, outside-map skipping, end detection and equality; orthogonal and diagonal tile-area algorithms.
- C++ keeps: Typed iterator/sequence facade, `TileXY` dereference, wrappers and map storage.
- Limits: Positive diameter/radius and increment-before-end are preconditions; the huge inherited perimeter after a wrapped extent is not traversed. Native generators do not use spiral traversal.
- PRs: #23.

## Tree generation, simulation and planting

- Rust owns: Tree generation, scattering, grove geometry, placement, growth, climate loops, tick seeding, persisted counter, `CmdPlantTree` with its tree limit and town ratings, and `ClearTile_Trees`. Every tree, clear and water map read is in place through the shared map descriptor.
- C++ keeps: The `tree_map.h` and `clear_map.h` writers as leaves, rendering, tile descriptions, the editor forest-brush loop and save/load adapters; the brush calls Rust placement.
- Checks: `python3 tools/migration.py simulate trees`, the `trees::tests` Rust tests over a fixture map of real tile bytes, and the native ABI probe.
- Limits: Editor interaction, diagonal traversal, legacy saves, NewGRF ambient callbacks and abort rethrow are unreached.
- PRs: #102, #208 and the finished-file pass of #954.

## Water-region cache and graph service

- Rust owns: Water-region cache, validity, tile labels, edge masks, patch counts, aqueduct flags, flood scratch, rebuild, invalidation, neighbour traversal and the region debug dump (`water_regions.rs`, a finished file).
- C++ keeps: Map storage and the `water_regions.h` facade: the owner pointer, `AllocateWaterRegions`, `CalculateWaterRegionPatchHash`, `GetWaterRegionCenterTile` and `GetWaterRegionInfo`, which retire as their callers are ported. A visit is a caller-held `OpenTTDWaterVisit` record stepped by one export.
- Checks: `python3 tools/migration.py simulate water --jobs 2` and native ABI probes. See `tools/water-scenario-ai/README.md` for preparation, negative probes and optional crossing/timing measurements.
- Limits: Map replacement during a visitor violates original reference lifetimes. Arbitrary maps/NewGRFs and exhaustive region/path limits remain open.
- PRs: #114.

## Water construction, clearing and restoration (#294)

- Rust owns: Ship depot, lock and canal construction/removal, water clearing/restoration, river/desert traversal and owner/terraform/build-above policy.
- C++ keeps: Map primitives, depot identities, drawing, command results and area iterator.
- Checks: Default `water-commands` and water traffic/mutation/reload scenarios.
- Limits: These remain #156 gaps: pool exhaustion, construction under bridges, water objects, arbitrary NewGRF/legacy layouts, GUI.
- PRs: #317.

## Tunnel and bridge commands and ownership (#293)

- Rust owns: Bridge/tunnel construction, removal permission and clearing, ownership, terraform, build-above, reservations, infrastructure updates and hidden tunnel end tile.
- C++ keeps: Map/spec/pool storage, rendering and command results.
- Checks: Default `roads-commands` scenario and reload.
- Limits: These remain #156 gaps: live train re-reservation, rectangular-map tunnel intersection choices, external NewGRFs, legacy layouts.
- PRs: #352.

## Object construction, generation and HQ lifecycle (#295)

- Rust owns: Object build/area commands, clearing, ownership, terraform/build-above, HQ lifecycle, colour updates, tile loops, generation, NewGRF variables, nearby/sister queries, animation triggers, type counts and cleared-area scratch; tile ownership uses the shared dispatcher (#333).
- C++ keeps: Object pool/specs/map/save/render records, badge, override and animation-frame services.
- Checks: Default `objects` scenarios and unchanged-body probes.
- Limits: These remain #156 gaps: external NewGRF/legacy, autoslope and generation branches.
- PRs: #313.

## Object invocation and eligibility (#430)

- Rust owns: Object/spec/tile/view context, root and parent selection, scope/feature/debug identity, callback entry and spec eligibility.
- C++ keeps: Object/spec vectors, overrides, map/save adapters, rendering and resolver/town facades.
- Checks: Default `objects-commands`, `objects-gaps` and `objects-reload` scenarios.
- Limits: #156 (external GRF loading and historical layouts); the fixture does not establish loader equivalence.
- PRs: #438, integrated in #444.

## Shared tile ownership dispatch (#331)

- Rust owns: The general `ChangeTileOwner` tile-kind dispatch. It calls the integrated rail, road, station, water, industry, tunnel/bridge and object owners directly.
- C++ keeps: Clear, house, tree and void handlers, which the Rust dispatch calls as typed leaves.
- Checks: Default `water-commands` and `ownership-dispatch` scenarios.
- PRs: #333 and #335.

## Landscape generation and rivers (#350)

- Rust owns: Landscape initialization and generation, terrain templates, coverage lines, desert/rainforest, springs, lakes/wetlands, river flow/widening and YAPF, heightmap greyscale conversion/loading, flat worlds, slope repair and ground watering.
- C++ keeps: Decoding, the map writers left to #565, sprite lookup and presentation; generation reads the map in place and settings through the shared catalog.
- Checks: Default `generated.py`/`landscape.py` cases, and the Rust sea-set and sea-search tests against an oracle of libstdc++'s `std::unordered_set` order, which the Rust build follows on every platform ([ADR 0055](../adr/0055-linux-order-where-the-original-differs-by-platform.md)).
- Limits: These remain #156 gaps: external heightmap formats, maximum dimensions, alternate graphics and late/GUI aborts.
- PRs: #364.

## Snow-line ownership and map water borders (#617)

- Rust owns: the process-wide snow-line pointer, install/replacement/null/clear, static and seasonal reads, supplied extrema, and the ordered water-border scan through canonical map/header helpers. Rust consumers call these owners directly.
- C++ keeps: the native SnowLine record, unchanged Action0 loader construction/scaling/duplicate rejection, typed whole-record deletion, the live configured-height byte, loader/GUI facades and static-shutdown cleanup. Existing generated ABI checks pin the native record view; no record or setting copy is introduced.
- Checks: native landscape fixtures, generation borders and file-loaded NewGRF seasonal/reset/reload scenarios.
- Limits: External seasonal mods, historical save reconstruction and live GUI/network scheduling remain outside the bounded evidence (#156).
- PRs: [#618](https://github.com/fetch-laboratories/openttd-rust/pull/618).

## Map-only savegame conversions and their map setters (#1242)

- Rust owns: the 33 conversions of `AfterLoadGame` that touch only the map, with `ConvertTownOwner`, `UpdateVoidTiles`, `SetWaterClassDependingOnSurroundings` and `MayHaveBridgeAbove`, in `afterload.rs`; and the setters they call, in place through `map_func::World`: `SetTileOwner`, the water class, tile type, docking and non-flooding setters with `MakeWater`, `MakeSea` and `MakeCanal`, `SetStationGfx`, the rail type, signal and reservation setters, the road type, owner and crossing reservation setters, `SetTunnelBridgeReservation`, `SetFence`, and the house type, completion, protection and lift setters with `GetTranslatedHouseID`. Every Rust caller uses them; their services are gone.
- C++ keeps: each conversion's version gate in `AfterLoadGame`, which is its sequence and moves last; the settings write of `SLV_194`; `SLV_99`, which reads the industry pool and goes with #635; raising the `SlErrorCorrupt` a conversion returns; and the inline setters native code and fixtures still call.
- Checks: the `legacy-*` scenarios load five pinned upstream title games and scenarios (versions 4, 18, 41, 136 and 194) and four edited variants in both games and compare the world each load upgraded; the session probe loads two variants the original rejects.
- Limits: #1041 lists the conversions' arms no input reaches (`ConvertTownOwner`, headquarters bits, NewGRF and protected houses, drive-through stops before `SLV_72`, both water-class errors).
- PRs: #1245.

## Old-savegame reader and the old loader's map parts (#1242)

- Rust owns: `oldloader.cpp`'s reader in `saveload/oldloader.rs` (run-length decoding, the `OldChunks` walk, the header's type, title and checksum, and the load's dispatch, error and pause) and `oldloader_sl.cpp`'s map parts in `saveload/oldloader_sl.rs` (`LoadOldMapPart1`, `LoadOldMapPart2`, `ReadTTDPatchFlags`, `ClearOldMap3`, `FixOldMapArray`, `FixTTDMapArray`, `FixTTOMapArray`). `LoadgameState`, with the reader's former file statics, and `OldChunks` are Rust-defined records both languages use in place.
- C++ keeps: the `LoadOldSaveGame`, `GetOldSaveGameName`, `ReadByte` and `LoadChunk` facades; the native `OldChunks` tables and procedures, each in a `noexcept` frame Rust calls; `LoadTTDMain` and `LoadTTOMain` (the last pool owner), `LoadTTDPatchExtraChunks` and `LoadOldCustomString` (#1201), `main_chunk` with the difficulty table (phase 4); `Map::Allocate` (#565).
- Checks: the `oldloader-*` scenarios load synthetic TTD, TTO and TTDPatch saves written from the loader's tables in both games and compare the upgraded world, the reader's positions and the listed title; the session probe loads six saves the original rejects.
- Limits: no save written by TTO, TTD or TTDPatch itself, and no TTDPatch 1 header (#1041).
- PRs: #1250.
