# NewGRF

<!-- Add a new entry at the end of this file. -->

## Vehicle NewGRF resolver runtime (#392)

- Rust owns: Vehicle resolver cache, scope/root selection, wagon overrides, real-group selection, vehicle/purchase variables, callback/property/probability entries, subtype/aircraft helpers, randomisation and trigger recursion.
- C++ keeps: Specifications, pools, saved vehicle random/waiting fields and rendering.
- Checks: Default fleet resolver/reload, rail and aircraft fixtures, native ABI and aircraft comparison probes.
- Limits: #156 (arbitrary external GRF programs, historical saves, GUI scheduling and remaining branch combinations); fixtures do not claim persistent synthetic sprite groups.
- PRs: #397, integrated in #415.

## NewGRF transactional storage (#393)

- Rust owns: Transactional storage modes, changed registry, temporary registers/generation keys, payloads/backups, industry/airport/town `StorePSA` and town GRFID selection/traversal.
- C++ keeps: Pool shells, IDs, feature associations, allocation/publication, town associations, save/load and error frames.
- Checks: Default `town-storage-reload` scenario and native storage tests.
- Limits: These remain #156 gaps: external NewGRF programs, complete pre-161 conversion saves and GUI thread scheduling.
- PRs: #400.

## Industry and industry-tile NewGRF resolvers (#398)

- Rust owns: Industry and industry-tile feature contexts, roots/town, variables, count/search, tile-relative helpers, probability/refusal and resolution policy.
- C++ keeps: Action2 frames, virtual facades, specs/map/pool identity and result copying.
- Checks: Default `industry-resolver` scenario and existing production/lifecycle/animation/acceptance and cargo probes.
- Limits: These remain #156 gaps: external and historical gaps.
- PRs: #407, integrated in #415.

## Rail-station and waypoint NewGRF resolution (#399)

- Rust owns: Rail-station/waypoint scope, root, cargo and town state, variables, group selection, platform/end/continuation, slope callbacks, randomisation and resolver caches.
- C++ keeps: Associations, map/station shells, saved random/waiting bits, Action2 and optional TownScope frames.
- Checks: Default resolver/reload fixtures.
- Limits: These remain #156 gaps: arbitrary external-GRF, historical and GUI paths.
- PRs: #411.

## Common Action2 execution and invocation state (#417)

- Rust owns: Action2 group dispatch, deterministic adjustments, variables/procedures/ranges/errors/defaults, randomized selection, resolver reset/callback/rerandomisation state and shared global variables including Action7/9/D.
- C++ keeps: Parsed graphs/specs, pools, terminal payloads, profiler output and remaining feature scopes.
- Checks: Default `town-storage-reload` scenario, native layouts and table visitors.
- Limits: These remain #156 gaps: arbitrary external GRFs/loader conditionals, historical saves, remaining native feature combinations and GUI scheduling. Native signed dword MIN/-1 division overflow has a compiler/platform-dependent undefined result; the cross-game fixture excludes it and Rust uses explicit wrapping division.
- PRs: #425.

## Station and road-stop definitions and associations (#484)

- Rust owns: `StationSpec` and `RoadStopSpec` as shared records (`newgrf_station.rs`, `newgrf_roadstop.rs`), each file's specs as boxes, and `NewGRFSpriteLayout` as a shared record (`newgrf_commons.rs`) with `Allocate` and `AllocateRegisters`, which Action 2 and the station properties fill in place; `CargoGRFFileProps` of the specs as the engine's record (`engine::bindings::GrfProps`); Station/road-stop Action0 properties, group publication, shared class reset/allocation/membership/lookup, rail association allocation/assignment/deallocation, trigger rebuilding, afterload rebinding, the file badges and the waypoint layout. Every Rust reader reads spec and layout fields in place.
- C++ keeps: `_station_display_datas_rail` (`table/station_land.h`), which property 09 reads in place, and `GetStationBridgeableTileInfo`'s tables (phase 5); `speclist` and `roadstop_speclist` (#634); the drawing bodies, `SpriteLayoutProcessor` and `TileLayoutSpriteGroup` with its `dts` (phase 5, #1192); the airport and object class tables (#1227's third PR, #638); `CargoGRFFileProps` as the holder of the `SG_*` keys.
- Checks: the `stations` group's definitions scenarios (`station-resolver-console.hpp`: the original layout of property 09, a copied layout with registers, the waypoint layout and the file badges), `newgrf-loading-*`, and the Rust tests of the layout lookup and the default road stop.
- Limits: These remain #156 gaps: historical STNN/STNS/legacy save frames, real exhaustion, arbitrary GRFs and GUI scheduling.
- PRs: #488, #1227's second PR.

## Road-stop NewGRF runtime and associations (#410)

- Rust owns: Road-stop/road-waypoint resolver context, root/cargo selection, parent and variables, callback/randomisation control, spec-slot selection, assignment/removal and trigger-cache reconstruction.
- C++ keeps: Station spec/tile vectors, saved bits and serialization, Action2 and rendering.
- Checks: Explicit `CBID_RANDOM_TRIGGER` fixtures.
- Limits: #156 (historical, external-GRF and unreachable reseed/consumption branches); transient spec/group reattachment after load does not establish arbitrary external-GRF loading.
- PRs: #422, integrated in #427.

## Airport and airport-tile NewGRF runtime (#418)

- Rust owns: Airport and airport-tile resolver contexts, roots/scopes/town, variables, random packing, tile callbacks and airport selection/availability/bounds.
- C++ keeps: Parsing, spec/layout/override storage, rendering, preview drawing, text, hangar and rotation algorithms. `GetAirportCallback`, which the original does not call, has no C++ or Rust body.
- Checks: Default airport/reload fixtures.
- Limits: These remain #156 gaps: external loading, historical saves, GUI scheduling and native removal setup. Temporary admission builds carry no storage-writing group because native removal leaves a deleted PSA pointer; retained airport PSA is saved and reloaded.
- PRs: #428, integrated in #444.

## Airport and airport-tile definitions (#492)

- Rust owns: Airport/tile Action0 interpretation, allocation, reset, publication, override consumption, temporary file-spec cleanup and class binding.
- C++ keeps: Spec payloads, layouts, defaults, strings, badges, FSMs, graphics, stations and APID/ATID save/error frames.
- Limits: These remain #156 gaps: arbitrary external grammar, historical malformed save mappings, remaining layout rotations and offset combinations, missing-GRF recovery and GUI/network scheduling. The airport-removal PSA gap is outside this definition owner.
- PRs: #499.

## Generic NewGRF callbacks (#429)

- Rust owns: Generic feature registry, candidate traversal, invocation/root/scope/variables, AI selection and ambient enable/chance/parameter/playback policy.
- C++ keeps: Files, parsed graphs, specs, map, loading callers, playback and evaluation/profiler frame.
- Checks: Default `landscape-generic-callbacks` scenario.
- Limits: These remain #156 gaps: external-GRF loading, script station-build integration, other feature registrations, arbitrary programs, historical saves and GUI scheduling.
- PRs: #436, integrated in #444.

## Staged NewGRF loading interpreter (#471)

- Rust owns: Staged/file traversal, pseudo-sprite decoding, actions 6/7/9/8/D/E/10, patch flags/variables, GRM, labels, Action6 buffers, reset/status, finalization, `_cur_gps`, spriteset maps and spritegroup references.
- C++ keeps: Config/GRF/spec objects, parameters, sprite/file I/O and feature parsers.
- Limits: These remain #156 gaps: arbitrary feature grammars/data sections, historical saves, network clock and static influence, remaining GRM/variable/target combinations and GUI scheduling.
- PRs: #473.

## Cargo registry, translation and callback lifecycle (#467)

- Rust owns: Cargo label/default/climate tables, masks, sorted/reverse order, town-production lists, translation, finalization, callback invocation, identity, sprites and register output.
- C++ keeps: CargoSpec/default data, per-file GRF vectors, strings, class/name sort, Action0 reader/error frames and resolver/profiler frames.
- Limits: These remain #156 gaps: arbitrary external GRF loading, historical saves and GUI scheduling. Runtime fixture graphs reconstructed after reload do not establish file-loaded persistence.
- PRs: #472.

## GRF text and Actions 4 and 0x13 (#652, #497)

- Rust owns: `newgrf_text.cpp` up to `CleanUpStrings` in the original's shape: `_grf_text` as `GRFTextEntry` records with Rust-owned `GRFText` lists, `_current_lang_id`, `AddGRFString`, `GetGRFStringID`, `GetGRFStringFromGRFText` (shared by the Rust table and the native lists' export), `GetGRFStringPtr`, `SetCurrentGrfLangID`, `CheckGrfLangID`, `TranslateTTDPatchCodes` with `UnmappedChoiceList`, and `CleanUpStrings`; `MapGRFStringID` (`newgrf_stringmapping.rs`); `IsValidChar` (`string_func.rs`); Action 4's `FeatureNewName` and Action 0x13's `TranslateGRFStrings` (`newgrf_text/actions.rs`).
- C++ keeps: the text table's seven leaves in `newgrf_text_table.h` (`LanguageMap::GetLanguageMap`, `GetMapping`, `GetReverseMapping` and `plural_form`, `_current_language`'s case and gender counts, and `TTDPStringIDToOTTDStringIDMapping`) for #669's "GRF configuration/common publication/actions" line and phase 4; the four `AddGRFTextToList` overloads over `GRFConfig`'s lists, `AddStringForMapping` and `FinaliseStringMapping` (#669); the formatting-time text stack and `GetStringPtr` (phase 4); the export facades of `newgrf_text.cpp` and `MapGRFStringID`'s, which leave with their last C++ callers; `GRFFile::badge_map` and the badge records behind the shared table's `grf_file_badge_map_find`, `get_badge` and `badge_set_name`, and `grf_features` behind `grf_file_grf_features_set`.
- Limits: #156 tracks remaining malformed-choice/control combinations, table and engine-pool exhaustion, historical saves, rendering, external GRFs and GUI/network scheduling. #1041 holds the Action 4 destination writes no observation reads back, `IsValidChar`'s filters other than `CS_ALPHANUMERAL` and its `NOT_REACHED` arm, and `assert(c <= 0xFF)`. Text views retain the original invalidation rules. `LANGUAGE_MAX_PLURAL_FORMS` is `table/strings.rs`'s copy of strgen's value, held by `src/newgrf_text.cpp`'s `static_assert` until #998's strgen port derives it.
- Checks: `newgrf-loading-bindings` and `-reload` (the text fixtures and `GrfStrings`), `newgrf-loading-v1` and `-v2`, the `fleet-*` scenarios, the GRF town-name fixtures, `newgrf-sets-arctic`, `community-newgrf-large-reload`; the `newgrf_text` and `newgrf_townname` Rust tests.
- PRs: #655, #1179.

## NewGRF vocabulary, global variables, generic callbacks and town names (#1062 part 1)

- Rust owns: `newgrf.h`, `newgrf_callbacks.h`, `newgrf_commons.h`, `newgrf_config.h`, `newgrf_engine.h` and `newgrf_sound.h` vocabulary as wrappers; `GetGlobalVariable`, `HasGrfMiscBit` and `GetActiveCargoLabel`; the generic callback registry `_gcl` and every `newgrf_generic.cpp` body; the town-name lists `_grf_townnames` and `_grf_townname_names`, every `newgrf_townname.cpp` body and Action 0F. `newgrf::GRFFileRef` is the handle through which Rust reads a C++-stored `GRFFile`'s members, over the record's members in place (#1192's PR 3).
- C++ keeps: `GRFConfig` storage and its member readers (#669; `GRFFile` moved to Rust in #1192's PR 3), `PlayTileSound` (#669), the generic resolver's native frame (#1064), `CargoSpec::bitnum` (#1057) and the facades `AddGenericCallback`, `GetAiPurchaseCallbackResult`, `GRFTownNameGenerate` and `GetGRFTownNameList` for C++ callers.
- Limits: #156 tracks Action D's target `0x9E` and `GetActiveCargoLabel`'s `NOT_REACHED` arm, which no scenario reaches. The other files' `GRFFile` member slots move to the handle in this workset's later parts and those files' passes (#734).
- PRs: #1080.

## NewGRF classes, override managers, properties and parser results (#1064 part 1)

- Rust owns: `NewGRFClass` for stations, road stops, airports and objects (`classes`, each class's specs and UI count, and every `newgrf_class_func.h` body), with each instantiation's `InsertDefaults` and `IsUIAvailable` in its feature module; `OverrideManagerBase`'s storage and every body of `newgrf_commons.cpp`'s base class with `IndustryOverrideManager::GetID`, and the registered managers `_house_mngr`, `_industry_mngr`, `_industile_mngr`, `_airport_mngr` and `_airporttile_mngr`; `newgrf_properties.h`'s `PropertyID` and `newgrf_internal.h`'s `ChangeInfoResult` and `MAX_SPRITEGROUP`.
- C++ keeps: the `NewGRFClass` facade, whose inline `Get` reads the shared class record in place, and the manager objects, their virtuals, copy and lifetime, the spans the facade and `SlObject` read and write, and `ObjectOverrideManager::SetEntitySpec`.
- Limits: #156 tracks `Allocate`'s full-registry branch, which no scenario reaches. The raw `PROP_*` and `CIR_*` adapters serve unfinished files until their passes (#734).
- PRs: #1096.

## Rail and road type registry, definitions and availability (#1064 part 2)

- Rust owns: the globals and bodies over `_railtypes` and `_roadtypes` (`ResetRailTypes`, `InitRailTypes`, `AllocateRailType`, `GetRailTypeByLabel`, the translations, `ConvertRailTypes` and the label lists, with their road counterparts), the four Action 0 handlers of `newgrf_act0_railtypes.cpp` and `newgrf_act0_roadtypes.cpp`, and the engine availability test of `GetCompanyRailTypes` and `GetCompanyRoadTypes`.
- C++ keeps: the type records and the stores Rust calls, `GRFFile` storage behind `GRFFileRef`'s six type readers, `AddStringForMapping` behind one shared binding, the RAIL and ROTT chunk handlers, and the availability table's engine iteration and company stores.
- Limits: the lookup by label resolves each element through a slot call, which no retained profile observes, since none loads a NewGRF. `engine_loading` keeps two raw adapters (`railtype_list_raw`, `rail_label_raw`) until its pass (#734).
- PRs: #1098.

## Byte reader, storage arrays, spec leaves and translation tables (#1064 part 3)

- Rust owns: `ByteReader` over the pseudo-sprite buffer of the actions Rust interprets, with `ReadExtendedByte` and `ReadVarSize` written once for it and for the view of a C++ reader; `PersistentStorageArray`'s storage, backup and bodies, the three mode flags, `_changed_storage_arrays` and `SwitchMode` with its discard message; `TemporaryStorageArray`, whose one instance, `ResolverObject::temp_store`, is in `newgrf_spritegroup.rs` behind `get_register` and `set_register`; the three `StorePSA` bodies of industries, airports and towns in their features' files; `LoadTranslationTable`.
- C++ keeps: the `ByteReader` the unported handlers build, which Rust reads through `ByteReaderRef` until #669 ports those handlers; the `PersistentStorage` pool and the shell that holds `grfid`, `feature`, `tile` and the saver's `storage` alias; the six spec records behind the spec table; the translation vectors of `GRFFile` (#669).
- Limits: the `PersistentStorage` pool and its shell move with #638; the C++ reader view and the translation vectors with #669.
- PRs: #1102.

## Sprite-group evaluation and the resolver record (#1064 part 4a)

- Rust owns: every body of `newgrf_spritegroup.cpp` but `TileLayoutSpriteGroup::ProcessRegisters`, and `newgrf_spritegroup.h`'s vocabulary; `ResolverObject` as one record (`newgrf_spritegroup::ResolverObject`) that the C++ object embeds and reaches through its active-record pointer, with its scopes as values; the generic, cargo, house and object resolver objects, which their Rust callers build on their own stacks, and the house's rerandomisation (`DoTriggerHouseRandomisation`).
- C++ keeps: the sprite-group pool and its classes, read through one leaf for each member a body reads (#669's line that holds `SpriteGroupPool`); a view of a Rust-built record for a native fixture group's `Resolve` and `NewGRFProfiler::BeginResolve`; `resolver_binding` and `scope_binding` for C++-built objects; and the C++ classes below with their remaining builders.

  | C++ class | Rust-called leaf still building it | Remaining C++ builders |
  | --- | --- | --- |
  | `HouseResolverObject` | none | `DrawNewHouseTile`, `DrawNewHouseTileInGUI`; debug row; `house-resolver-console.inc` |
  | `TownResolverObject` | none | debug row; `house-resolver-console.inc` |
  | `IndustriesResolverObject` | none (#1064 part 4b) | debug row; `industries-console.cpp`, `storage-console.inc` |
  | `IndustryTileResolverObject` | none (#1064 part 4b) | `DrawNewIndustryTile`; debug row; `industries-console.cpp`, `newgrf-loading-console.cpp` |
  | `StationResolverObject` | none (#1062 part 2a) | `GetCustomStationRelocation` (both), `GetCustomStationFoundationRelocation`; debug row; `station-resolver-console.hpp`, `station-spatial-console.hpp` |
  | `AirportResolverObject` | none | `GetCustomAirportSprite`, `GetAirportTextCallback`; debug row; `airport-resolver-console.hpp` |
  | `AirportTileResolverObject` | none (#1062 part 2b) | `GetAirportTileCallback` for the foundation callback, `DrawNewAirportTile`; debug row; `airport-resolver-console.hpp` |
  | `RoadStopResolverObject` | none after #1062 part 3b | `DrawRoadStopTile`, `GetRoadStopLayout`; debug row; `stations.py`'s fixture, `station-resolver-console.hpp` |
  | `VehicleResolverObject` | none (#1062 part 4) | `GetCustomEngineSprite`'s and `GetRotorOverrideSprite`'s sprite resolution; debug row; `fleet-console.cpp` |
  | `ObjectResolverObject` | none | `DrawNewObjectTile`, `DrawNewObjectTileInGUI`; debug row; `objects-console.cpp` |

- Limits: a narrowed zero divisor and `INT32_MIN / -1` in `EvalAdjustT` diverge from the original's trap (#1040). #156 tracks the range assertion, which cannot fail, and the order of the house rerandomisation's tile reads, which no fixture observes.
- PRs: see #1064.

## Industry and industry-tile resolver objects (#1064 part 4b)

- Rust owns: `IndustriesResolverObject` and `IndustryTileResolverObject` (`industry::resolver`), which `GetIndustryCallback`, `GetIndustryTileCallback`, `CheckIfCallBackAllowsCreation`'s and `PerformIndustryTileSlopeCheck`'s callbacks, `IndustryProductionCallback`, `DoTriggerIndustryTileRandomisation`, the animation binding's `GetSimpleIndustryCallback` and the industry callbacks of `DoCreateNewIndustry`, the special effects and production changes build on their own stacks; the two scope constructors, the root-group bodies and the file lookups, which the C++ constructors call; `IndustriesResolverObject::GetTown`, one body over two holders: a Rust-built object's own optional town scope, which `scopes.state` reaches, and a C++-built object's `std::optional<TownScopeResolver>` through `existing_town` and `make_town`.
- C++ keeps: the two C++ classes for their remaining builders (the table above), with the scope overrides' exports, `openttd_rust_industry_resolver_town` and the two `GetScope` exports as shims; `GetIndustryCallback`, `GetIndustryTileCallback` and `IndustryProductionCallback` as facades over one export each for their C++ callers; the eight `IndustryProductionSpriteGroup` member leaves of the sprite-group table (#669); the two `StorePSA` shims, which `storage-console.inc` calls (#736).
- Checks: the `industries` group, including the parent-scope town cases of `industries-console.cpp`; `newgrf-loading-console.cpp`'s production callback over a loaded group; `newgrf-sets-arctic`; the production corpus test over the production path; the kept C++ test of the borrowed shell.

## Station resolver object and newgrf_station.rs (#1062 part 2a)

- Rust owns: every body of `newgrf_station.cpp` but the drawing functions and the spec association, with `newgrf_station.h`'s vocabulary; `StationScopeResolver` as one record (`newgrf_station::StationScopeResolver`) that the C++ scope embeds; `StationResolverObject`, which `GetStationCallback`, `PerformStationTileSlopeCheck`, `TriggerStationRandomisation` and the animation binding's `GetAnimStationCallback` build on their own stacks; the scope constructor and the constructor's root-group body, which the C++ constructors call; `GetTown`, one body over the Rust object's own optional town scope and the C++ object's `std::optional<TownScopeResolver>` through `existing_town` and `make_town`; `Station::GetNewGRFVariable` and `Waypoint::GetNewGRFVariable`; `GetNearbyTile` (`newgrf_commons::get_nearby_tile`); the eight `GRFFile::stations` and `roadstops` accessors as `GRFFileRef` methods.
- C++ keeps: the C++ classes for their remaining builders (the table above), with the scope overrides' exports, `openttd_rust_station_town_scope` and the `GetScope` export as shims; `GetStationCallback`, `PerformStationTileSlopeCheck` and `TriggerStationRandomisation` as facades over one export each; `GetErrorMessageFromLocationCallbackResult` behind one shared binding (#669); `GetCompanyInfo` behind one binding in the shared table, which the station, road-stop and vehicle resolvers read (#1062 part 4).
- Checks: the `stations` group, with `station-resolver-console.hpp`'s three parent-scope `GetStationCallback` calls; `station-spatial-console.hpp`; `animation-console.hpp`'s station animation; `newgrf-loading-bindings` and `-reload`; `get_nearby_tile`'s Rust test.
- PRs: see #1062.

## Airport resolver objects and newgrf_airport.rs (#1062 part 2b)

- Rust owns: every body of `newgrf_airport.cpp` and `newgrf_airporttiles.cpp` but the drawing and GUI functions and the airport-tile animation, with both headers' vocabulary; `AirportScopeResolver` and `AirportTileScopeResolver` as records (`newgrf_airport::AirportScopeResolver`, `AirportTileScopeResolver`) that the C++ scopes embed; `AirportTileResolverObject`, which the animation binding's `GetSimpleAirportTileCallback` builds on its own stack through `get_airport_tile_callback`; the scope constructors and both constructors' root-group bodies, which the C++ constructors call; `AirportResolverObject::GetTown` over the C++ object's `std::optional<TownScopeResolver>` through `existing_town` and `make_town`, since only C++ builds that object; `Station::Get`, `Airport::GetSpec` of a station and `Airport::GetFTA` in `station_base.rs`; the twelve `GRFFile::airportspec` and `airtspec` accessors as `GRFFileRef` methods.
- C++ keeps: the C++ classes for their remaining builders (the table above), with the scope overrides' exports, `openttd_rust_airport_town` and the two `GetScope` exports as shims; `AirportSpec::Get`, `IsAvailable`, `IsWithinMapBounds` and `GetTranslatedAirportTileID` as facades over one export each; `AirportSpec::specs` and `AirportTileSpec::tiles` bound in both the airport and the definitions tables (`base_spec` and `airport_base`, `tile_spec` and `tile_base`), and the airport table's `station_id` and `engine_if_valid` beside their other bindings (#734).
- Checks: `stations-commands-airport` and `-reload`, with `airport-resolver-console.hpp`'s `airport-parent` lines for the Rust-built object's airport scope; the `stations-airport-*` definitions scenarios; `animation-console.hpp`'s airport animation; `newgrf-loading-bindings` and `-reload`; the `stations`, `aircraft` and `orders` groups; three Rust tests of `StorePSA` and the tile scope's two assertions.
- PRs: see #1062.

## Road stop resolver object and newgrf_roadstop.rs (#1062 part 3b)

- Rust owns: every body of `newgrf_roadstop.cpp` but the drawing functions and `GetIfClassHasNewStopsByType` and `GetIfStopIsForType`, with `newgrf_roadstop.h`'s vocabulary; `RoadStopScopeResolver` as one record (`newgrf_roadstop::RoadStopScopeResolver`) that the C++ scope embeds; `RoadStopResolverObject`, which `GetRoadStopCallback`, `TriggerRoadStopRandomisation` and the animation's `GetAnimRoadStopCallback` build on their own stacks; the constructor's root-group body, which the C++ constructor calls; `GetTown`, one body over the Rust object's own optional town scope and the C++ object's `std::optional<TownScopeResolver>` through `existing_town` and `make_town`; `AnimateRoadStopTile` and `TriggerRoadStopAnimation`; the spec association and `RoadStopUpdateCachedTriggers`; `RoadStopSpec::GetBuildCost` and `GetClearCost`; `BaseStation::GetByTile` (`base_station_base::get_by_tile`). The road-stop table has its own registry, which `InitializeAnimatedTiles` installs.
- C++ keeps: the C++ classes for their remaining builders (the table above), with the scope overrides' exports, `openttd_rust_roadstop_town`, the `GetScope` export and the constructor's body export as shims; every other function of the file as a facade over one export each; the speclist, tile data and cached triggers of `BaseStation` behind one binding per member (#634).
- Checks: the `stations` group's road-stop and waypoint commands and reloads, with `stations.py`'s `resolver-parent-town` lines for the Rust-built object's town; `station-resolver-console.hpp`'s road stop build and clear prices; `animation-console.hpp`'s road-stop animation; two Rust tests of the triggers' assertions.
- PRs: see #1062.

## NewGRF animation and newgrf_animation_base.rs (#1062 part 3a)

- Rust owns: `newgrf_animation_base.h` as `newgrf_animation_base::AnimationBase`, a trait with the template's parameters, whose provided `animate_tile` and `change_animation_frame` are `AnimateTile` and `ChangeAnimationFrame`, and `TileAnimationFrameAnimationHelper`; the six instantiations, each in its original's file (`HouseAnimationBase` in `town::resolver`, `IndustryAnimationBase` in `industry::resolver`, `StationAnimationBase`, `AirportTileAnimationBase`, `ObjectAnimationBase`, and `RoadStopAnimationBase` with `RoadStopAnimationFrameAnimationHelper` in `newgrf_roadstop`), with the callback wrappers `GetSimpleHouseCallback`, `GetSimpleAirportTileCallback`, `StubGetObjectCallback` and `GetAnimRoadStopCallback`; `DeleteAnimatedTile` (`animated_tile::delete_animated_tile`); the spec services' `animated` capability, which reads `callback_mask` and the `AnimationInfo` members of the two native spec types that have them, while `HouseAnimationBase`, `StationAnimationBase` and `RoadStopAnimationBase` read the Rust specs' fields; the six `GRFFile::housespec` accessors as `GRFFileRef` methods.
- The five `Animate*Tile` bodies, `TriggerStationAnimation` and the three airport triggers are in their originals' modules (`town::house`, `industry::tile`, `newgrf_station`, `newgrf_airport`, `objects`), each reading its spec's flags through its feature's table (#1108).
- C++ keeps: `PlayTileSound` behind the shared table's one `play_tile_sound` binding (#669).
- Checks: the objects group's `gaps` scenario's `AnimationBindingsProbe` (`animation-console.hpp`), which drives the six features through the original's `Animate*Tile` and trigger functions; the `objects`, `stations`, `industry` and town scenarios' trigger callers; the generic callback scenarios for `play_tile_sound`; `town-house-definitions-reload`, `newgrf-loading-bindings` and the `stations-airport-*` definitions scenarios for the house and airport definitions' stores; two Rust tests of `AnimateTile`'s assertion and speed gate.
- Limits: #156 holds what the binding probe does not tell apart: the speed mask alone outside the version loop, the next-frame mask alone outside the station and road-stop trigger matrices, and the file, ID and tile `PlayTileSound` receives from an animation. The raw property speeds of 64 and more rely on the pinned build's shift masking (#156).

## NewGRF loader and newgrf_loading.rs (#1064 part 5a)

- Rust owns: `newgrf.cpp`'s loader (`DisableGrf`, `DisableStaticNewGRFInfluencingNonStaticNewGRFs`, `ClearTemporaryNewGRFData`, `GRFUnsafe`, `ResetNewGRF`, `ResetNewGRFErrors`, `ResetNewGRFData`, `InvokeGrfActionHandler`, `DecodeSpecialSprite`, `LoadNewGRFFileFromFile`, `LoadNewGRFFile`, `AfterLoadGRFs` and `LoadNewGRF`); `GrfProcessingState` (`CUR_GPS`, which C++'s `GrfProcessingState` in `newgrf_internal.h` views in place) with its sprite-set methods; actions 6, 7/9, 8, D, E and 10 and Action A's `IsGRMReservedSprite`; `ActivateOldShore` and `ActivateOldTramDepot` (#1192); `_ttdpatch_flags`, `_grm_engines`, `_grm_cargoes`, `_grm_sprites`, `_grf_line_to_action6_sprite_override` and the files' `labels`. The `_gted` and `_grf_id_overrides` statements of `ResetNewGRFData` and `AfterLoadGRFs` are written in those bodies; the statics stay in `engine_loading.rs`.
- C++ keeps: `SpriteFile`, read through one leaf per operation (the loader table); `GRFFile` is Rust's since #1192's PR 3 and `GRFConfig` and Action 14 since its PR 4; the reset and finalise bodies of `newgrf.cpp` and other unported files (#669); facades `DisableGrf`, `GRFUnsafe`, `ResetNewGRFData` and `LoadNewGRF` over one export each.
- Checks: `newgrf-loading-v1`, `-v2`, `-bindings` and `-reload`; the `engines-*` scenarios; `engines-types-definitions`; `newgrf-sets-arctic`; `community-newgrf-large-reload`; the industry and station definitions scenarios; the Action 2 and Action 0F evidence tests.
- Limits: #156's NewGRF list holds `ParamSet` targets `0x8E`, `0x8F` and `0x9E` with a static file, `GetPatchVariable`'s `0x0B` and the networking clock reset and static desync, which no scenario reaches.
- PRs: see #1064.

## NewGRF Actions 1, 5, 0A, 0B, 0C, 11 and 12 (#1192 PR 1)

- Rust owns: one module per original file, `newgrf_act1.rs`, `newgrf_act5.rs`, `newgrf_acta.rs`, `newgrf_actb.rs`, `newgrf_actc.rs`, `newgrf_act11.rs` and `newgrf_act12.rs`, which the loader dispatch calls directly; the Action 5 type table, one shared record (`Action5Type`) that C++'s sprite aligner reads in place through `GetAction5Types()`.
- C++ keeps: the loader table's leaves `LoadNextSprite`, `DupSprite`, `GetGRFSpriteOffset` and `SetUnicodeGlyph` (phase 4) and `GRFError`'s members (#1192's PR 4), in `src/rust/newgrf_loading_table.h`; `_sounds`, written through `newgrf_sound::SoundEntryRef` over the shared table's sound slots until F2 moves it; `GRFFile::sound_offset` and `num_sounds` behind `GRFFileRef` (#1192's PR 3).
- Checks: `newgrf-loading-v1` (the fallback set), `-v2`, `-bindings` and `-reload` (the precedence set), whose `LOADING features`, `sprite`, `sprite-set`, `sound`, `glyph` and `error` lines `check` requires in every phase, plus Action 0x0C's log line on `v1`, `v2` and `bindings`; `newgrf-sets-arctic` and `community-newgrf-large-reload` as regression runs.
- Limits: #1041 holds `GRFSound`'s store through `sound + i` past the file's own block on the inline path, which no fixture provokes because it writes outside the allocation.

## GRFFile and _grf_files (#1192 PR 3)

- Rust owns: `GRFFile`, `CanalProperties` and `GRFLoadedFeatures` (`newgrf.rs`), `WaterFeature` (`newgrf_canal.rs`) and `LanguageMap` (`newgrf_text_type.rs`) as shared records; `_grf_files`, `_loaded_newgrf_features`, `_misc_grf_features` and `_water_feature` as statics; both `GRFFile` constructors, `GetParam`, `GetFileByGRFID`, `GetFileByFilename`, `InitNewGRFFile`, `FinaliseCanals`, `FinaliseObjectsArray`, `FinalisePriceBaseMultipliers` and `LanguageMap::GetLanguageMap`, `GetMapping` and `GetReverseMapping`; `_price_base_specs` (`table/pricebase.rs`). The six spec vectors own their C++ specs through the shared table's `*_spec_new` and `*_spec_delete`.
- C++ keeps: readers that view the records in place through the generated headers (`newgrf_badge.cpp`, `newgrf_commons.cpp`, `FinaliseBadges` until PR 5; `newgrf_sound.cpp` until #1227; `newgrf_text.cpp` and `newgrf_profiling.cpp` until phase 4; the console, GUI and train drawing until phase 5); `GetAllGRFFiles` as a span over one export; the loader slots `ObjectOverrideManager::SetEntitySpec`, `ObjectSpec::BindToClasses` (#638/#498) and `GRFConfig::param` (PR 4).
- Checks: `newgrf-loading-v1`, `-v2`, `-bindings` and `-reload`, whose `LOADING price` lines give each price file's features and 71 multipliers, every price and a file's constructor defaults; TX52's language-7 string with an unmapped gender; fixtures build files through `tools/simulation/grf-file-fixture.hpp`.
- Limits: #156 holds `InitNewGRFFile` finding a file already loaded under the same name, which no fixture reaches.

## NewGRF Action 0 and newgrf_act0.rs (#1064 part 5b)

- Rust owns: `newgrf/newgrf_act0.cpp`'s `HandleChangeInfoResult`, `InvokeGrfChangeInfoHandler`, `FeatureChangeInfo`, `SafeChangeInfo` and `ReserveChangeInfo`, and the eleven ported features' `GrfChangeInfoHandler` members, which the dispatch calls directly. The reserve and activation stages read through a C++ `ByteReader` constructed in Rust-held storage over the pseudo sprite (`newgrf_bytereader::ByteReaderStorage`); a failed read returns through Rust to `DecodeSpecialSprite`. Property 0x09 of stations builds its `tmp_layout` vector in Rust-held storage (`newgrf_layout::SequenceStorage`) and destroys it on every exit.
- C++ keeps: `SkipBadgeList` and `ReadBadgeList`; the handlers of badges, bridges, canals, cargoes, global variables, objects and sounds, which the loader table's eight `GrfChangeInfoHandler` leaves call (#669's "NewGRF configuration/common publication/actions delivery" line); the primary template's two members in `newgrf_internal.h`, over `openttd_rust_grf_change_info_reserve` and `_activation`, for the fixtures that call a ported feature's member with their own reader (#736).
- Checks: `newgrf-loading-v1` and `-v2`'s Action 0 files (`change-*`: an unknown property, an invalid ID, a feature past `GSF_END`, `GSF_SIGNALS`, cargoes in activation, a short property list and a read past a C++ handler's sprite; `safety-*`: the safety scan's three outcomes) and `B471`'s read past a Rust handler's sprite; the `engines-*`, `engines-types-definitions`, industry and station definitions scenarios; `newgrf-sets-arctic` and `community-newgrf-large-reload`.
- Limits: #1041 holds `tmp_layout`'s destruction on property 0x09's two early returns and a stage other than reserve or activation reaching the dispatch's `NOT_REACHED`.

## Vehicle resolver object and newgrf_vehicle.rs (#1062 part 4)

- Rust owns: every body of `newgrf_engine.cpp` but the drawing functions (`GetCustomEngineSprite`'s and `GetRotorOverrideSprite`'s sprite resolution), the engine-override storage and the GUI and save helpers, with `newgrf_engine.h`'s vocabulary; `VehicleScopeResolver` as one record (`newgrf_vehicle::VehicleScopeResolver`) that the C++ scope embeds; `VehicleResolverObject`, which `GetVehicleCallback`, `GetVehicleCallbackParent`, `GetVehicleProperty`, `GetEngineProperty`, `TestVehicleBuildProbability` and `TriggerVehicleRandomisation` build on their own stacks; the scope constructor, `GetScope` with its relative-scope cache, and the constructor's root-group body, which the C++ constructors call; `Vehicle::InvalidateNewGRFCache` and `InvalidateNewGRFCacheOfChain` (`newgrf_vehicle::invalidate_newgrf_cache`); `FillNewGRFVehicleCache`; the vehicle members the variables read, through `VehicleRef` and `train::Handle` readers in `newgrf_vehicle.rs` and `vehicle_base.rs`.
- C++ keeps: the C++ class for its remaining builders (the table above), with the scope overrides' exports and the `GetScope` export as shims; `GetWagonOverrideSpriteSet`, `GetVehicleCallback`, `GetVehicleCallbackParent`, `GetVehicleProperty`, `GetEngineProperty`, `TestVehicleBuildProbability`, `TriggerVehicleRandomisation` and `FillNewGRFVehicleCache` as facades over one export each for their C++ callers; `Vehicle::grf_cache`'s storage behind the record's `grf_cache` pointer; one leaf per vehicle member the variables read, in the vehicle resolver table (#669's vehicle pool line).
- Checks: the `fleet` group, with `fleet-console.cpp`'s resolver profile of the Rust-built callback object; the rail, road, ship and aircraft fixtures and their native ABI probes, whose property callbacks run the production resolver over a native group (`vehicle-callbacks.hpp`); `aircraft-range`; the engine and road vehicle C++ tests; Rust tests of `GetVehicleProperty`'s fallback, `VehicleResolverObject`'s wagon-override assertion and `DoTriggerVehicleRandomisation`'s `AnyNewCargo` assertion after its one draw.
- PRs: see #1062.

## NewGRF Actions 2 and 3 (#485, #1064 part 7)

- Rust owns: `newgrf/newgrf_act2.cpp` (`newgrf_act2.rs`): `NewSpriteGroup` as one body, `ReadSpriteLayoutSprite`, `ReadSpriteLayoutRegisters`, `ReadSpriteLayout`, `MapSpriteMappingRecolour`, `GetCallbackResultGroup` with `_cached_callback_groups`, `GetGroupFromGroupID` and `CreateGroupFromGroupID`; `newgrf/newgrf_act3.cpp` (`newgrf_act3.rs`, `newgrf_act3/loading.rs`): `TranslateCargo`, `IsValidGroupID`, `VehicleMapSpriteGroup` with `last_engines`, `MapSpriteGroup`, `FeatureMapSpriteGroup` and one type per `MapSpriteGroupHandler`; `TileLayoutRegisters` as a shared record (`newgrf_commons.rs`); `WaterFeature` behind `newgrf_canal::water_feature`.
- C++ keeps: the sprite groups and `NewGRFSpriteLayout`, built through Action 2's table in `newgrf_act2_table.h`, one leaf per constructor, member or container operation (#669's sprite-group pool line); `MapSpriteMappingRecolour`'s facade for `newgrf_act0_bridges.cpp`; `_water_feature`, `_railtypes`, `_roadtypes`, `CargoSpec::array` (#1058, #669), the badges and `GRFFile::objectspec` behind their tables' member stores (#669); the two `CargoTypeMapSpriteGroupHandler` bodies of stations and road stops live in `station_definitions.rs` (#734).
- Checks: `newgrf-loading-bindings` and `-reload` (each handler's stores, the vehicle body), `newgrf-loading-v1` and `-v2` (the deterministic case, the callback interner, the production case), `newgrf-sets-arctic` and `community-newgrf-large-reload` (the real and randomized cases); the Action 2 evidence tests and `last_engines`' test.
- Limits: #1041 holds the two `NOT_REACHED` arms of `NewSpriteGroup`, its three assertions, the null `GetNewEngine` path, `TranslateCargo`'s out-of-range message with an empty list, the badge's `local_id` and file after Action 3, and a real file's tile-layout registers and offsets, which no scenario reads back.
- PRs: #493, #1188.

## GRFConfig, its lists and Action 0x14 (#1192 PR 4)

- Rust owns: `GRFIdentifier`, `GRFError`, `GRFParameterInfo` with its value names, `GRFConfig`, `GRFText` and `GRFTextWrapper` as shared records (`newgrf_config.rs`, `newgrf_text_type.rs`) that C++ reads in place; the four config lists `_all_grfs`, `_grfconfig`, `_grfconfig_newgame` and `_grfconfig_static` as Rust statics of owned configs; `newgrf_config.cpp`'s copy constructor, parameter, name, palette and Action 14 finalising bodies, `FillGRFDetails`, the list bodies (`ClearGRFConfigList`, `CopyGRFConfigList`, `AppendStaticGRFConfigs`, `AppendToGRFConfigList`, `RemoveDuplicatesFromGRFConfigList`, `ResetGRFConfig`, `IsGoodGRFConfigList`), `FindGRFConfig`, `GetGRFConfig` and `GRFFileScanner::AddFile`; Action 0x14 (`newgrf_act14.rs`); `newgrf_text.cpp`'s list functions over the typed lists. The loader reads and writes config fields directly; the C++ `ByteReader` is gone.
- C++ keeps: the scan's shell (`GRFFileScanner`, `DoScanNewGRFFiles`, `ScanNewGRFFiles`, `GRFSorter`), `CalcGRFMD5Sum` and `GRFGetSizeOfDataSection` behind the loader leaf `calc_grf_md5sum`, `GRFBuildParamList`, `GetTextfile`, `UpdateNewGRFScanStatus` and `_missing_extra_graphics` (phase 4 and 5, held on #3); facades over one export each for the staying GUI, network, save and console callers (`MakeGRFConfig`, `GRFConfigPtr`, `OwnedGRFConfigList`, the list functions and the config's free functions in `newgrf_config.h`, the text functions in `newgrf_text.h`); `LoadNewGRFFile`'s `std::optional<SpriteFile>` in Rust-held storage behind `open_temporary` and `close_temporary`.
- Checks: `newgrf-loading-v1`, `-v2`, `-bindings` and `-reload`: each Action 0x14 fixture's config after the file scan and after `SetParameterDefaults`, `_all_grfs` and `_grfconfig` in order, the scan's duplicate test, and in `-reload` the inspecting run's second fixture set for `IsGoodGRFConfigList`'s outcomes; `newgrf_config::tests`, variable `0x0D`'s test in `newgrf::tests`; fixtures build configs through `tools/simulation/grf-config-fixture.hpp`.
- Limits: #156 holds `complete_labels` for a parameter with no names on the 32-bit web build and `AddFile` when `_exit_game` is set.

## Badges, FinaliseBadges and the newgrf_commons helpers (#1192 PR 5)

- Rust owns: `Badge` with its sprite information and `GetBadgeSprite`'s result as shared records (`newgrf_badge.rs`) that C++ reads in place; `_badges.specs` and `_badges.classes` as Rust statics, which `newgrf_badge.h` names through inline references; `newgrf_badge.cpp`'s `GetOrCreateBadgeClass`, `ResetBadges`, `GetOrCreateBadge`, `GetBadge`, `GetBadgeByLabel`, `GetClassBadge`, `GetBadgeVariableResult`, `MarkBadgeSeen`, `AppendCopyableBadgeList`, `ApplyBadgeFeaturesToClassBadges` and `GetBadgeSprite` with the badge resolver (`ResolverClass::BADGE`, `ScopeClass::BADGE`); `newgrf.cpp`'s `FinaliseBadges` and `AddBadgeToSpecs` (`newgrf_loading.rs`); `newgrf_commons.cpp`'s `GetTerrainType`, `GetNearbyTileInformation`, `ErrorUnknownCallbackResult`, `ConvertBooleanCallback` and `Convert8bitBooleanCallback`, which every Rust caller calls directly; `VariableGRFFileProps`' sprite-group lookup and insert, shared by the badge and engine props (`newgrf_commons.rs`); `ResultSpriteGroup`'s `num_sprites` and `sprite` through one sprite-group leaf each, which the cargo registry also uses.
- C++ keeps: `GetBadges`, `GetClassBadges`, `GetBadge` and `GetClassBadge` as inline readers in `newgrf_badge.h`; `UsedBadgeClasses`, `BadgeTextFilter` and `BadgeDropdownFilter` (phase 5, #3); facades over one export each for `GetBadgeSprite` (the badge windows), `GetTerrainType` (rail and road types, canals), `ErrorUnknownCallbackResult` and the two boolean converters (windows, drawing builders, `town_cmd.cpp`, `newgrf_airport.cpp`); `AddBadgeClassesToConfiguration` behind the loader slot `add_badge_classes_to_configuration` (phase 5); `badge_list_push_back` for the station, road stop, airport, airport tile and object specs C++ still stores (#1227, #638); `GetErrorMessageFromLocationCallbackResult` (phase 4) and `GetCompanyInfo` (#907).
- Checks: `newgrf-loading-v1`, `-v2`, `-bindings` and `-reload`: the badge table and class list with the class rules, `GetBadgeSprite` over `badge-sprites.grf`'s sets and variational group, and in `-bindings` and `-reload` `FinaliseBadges`' file badge on each spec of the bindings files; the objects scenario's unknown-callback diagnostics through `DebugPrint`; the resolver consoles' variable `0x7A` and terrain variables; `newgrf_badge::tests`, `newgrf_commons`' terrain and callback tests.
- Limits: #156 holds `GetTerrainType`'s unreachable arm and `GetBadge`'s null dereference in the callers that do not test it. #1269 records `ErrorUnknownCallbackResult`'s inverted bug test as a deferred improvement.
