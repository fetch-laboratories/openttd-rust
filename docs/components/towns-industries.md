# Towns and industries

<!-- Add a new entry at the end of this file. -->

## Built-in town-name generation

- Rust owns: 21 built-in generators, seed selection, English replacements, Finnish vowels, Czech grammatical matching and constants. Czech grammar uses the original byte-backed elements and flag sets; table bytes, seed arithmetic and append order are preserved. `TownNameGenerator` names the shared generator function type.
- C++ keeps: NewGRF routing, settings and save/load; town founding (#246) owns retries/uniqueness.
- Checks: harness samples seeds through read-only AI logs.
- Limits: The checks do not cover all 21 * 2^32 combinations, allocator failures or NewGRF town-name behavior.
- PRs: #98, #754.

## Town growth and lifecycle state

- Rust owns: town tick traversal, road/build choices, terrain retries, house selection/placement/expansion, metadata, histories, ratings and building counts (#148); house tile loops and deletion belong to #256.
- C++ keeps: native field aliases.
- Checks: default `town-growth` simulation and native tests.
- Limits: Gaps remain in natural tunnel construction, custom NewGRF callbacks or complete historical saves.
- PRs: #127, #216.

## Town founding, generation and names

- Rust owns: custom-name bytes, founding, placement/coastal/grid search, initial growth, generation counts/retries, layout, rename and name uniqueness.
- C++ keeps: map/pool shells, rendering/NewGRF resolvers, noise/news services, save decoding and presentation name cache.
- Checks: `python3 tools/migration.py simulate town-founding- --jobs 2`; module-owned adapters compare cancellation, full-width count clamps/RNG and otherwise unreachable name bytes.
- Limits: Gaps remain in real NewGRFs, historical saves, GUI threading or the final 10,000-attempt fallback (#156).
- PRs: #258.

## Town commands, authority actions and deletion (#247)

- Rust owns: encoded town text, deity/editor commands, eight authority actions, `TestTownOwnsBridge`, town destructor and cleanup.
- C++ keeps: pool/map identities, persistent-storage shells, costs, news/events and save decoding.
- Checks: `python3 tools/migration.py simulate town-commands town-commands-reload --jobs 2`.
- Limits: Gaps remain in station allocation and statue search, NewGRF callbacks, live-vehicle deletion, legacy text decoding, and threaded GUI (#156).
- PRs: #347.

## House lifecycle and tile simulation (#256)

- Rust owns: `TileLoop_Town`, construction/rebuild, cargo, lift animation, north-part normalization, clearing/terraform/placement, caches, yearly aging, NewGRF house loop, deletion, animation triggers and rerandomisation.
- C++ keeps: virtual facades. House resolution (#409) shares the north-part helper; the tile loop uses `StationFinder` (#516).
- Checks: `python3 tools/migration.py simulate town-houses- --jobs 2`.
- Limits: Gaps remain in station removal on house clearance (#156).
- PRs: #269.

## House definition loading and publication (#477)

- Rust owns: `HouseSpec` as a shared record (`house.rs`), `_house_specs` and `HouseSpec::Get`'s empty spec as statics, each file's house specs as boxes, property decoding, substitute allocation, multitile validation, publication, earliest-year repair, reset and the file badges. Every Rust reader reads spec fields in place.
- C++ keeps: `_original_house_specs` (`table/town_land.h`), which reset copies, until #635; `_house_mngr`'s shell until this owner's fourth PR (#1227); the inline accessors `GetHouseSpec`, `GetHouseSpecs` and `GetHouseIndex` (`house.h`) for the GUI, drawing and debug readers (phase 5).
- Checks: `town-house-definitions` scenarios, `house.rs`'s empty-spec test and `newgrf_commons.rs`'s `Convert8bitBooleanCallback` test.
- Limits: Gaps remain in historical HIDS, other climates, and unreached property branches (#156).
- PRs: #486, #1227's first PR.

## House and shared-town NewGRF resolution (#409)

- Rust owns: `HouseScope`/`HouseResolver` and `TownScope`/`TownResolver` query policy, scope selection, house classes and count reset.
- C++ keeps: virtual facades, Action2, specs/override managers and map/pool shells.
- Checks: default `town-houses-` scenarios with real groups reinstalled after reload.
- Limits: Gaps remain in external-GRF badge/content combinations, historical save adapters, and GUI-thread integration (#156).
- PRs: #416.

## Industry and tile definitions and shared mapping storage (#475)

- Rust owns: Action0 industry/tile properties and layouts, allocation, publication, reset/finalization and `OverrideManagerBase` mappings/overrides.
- C++ keeps: manager virtual facades, IIDS/TIDS save/error frames, specs/defaults, GRF files, Action2 graphs, strings and badges.
- Limits: Gaps remain in historical IIDS/TIDS and malformed saves, exhaustion, undefined-spec/property/layout branches, and arbitrary GRFs (#156).
- PRs: #479.

## Industry periodic production and builder ownership (#129)

- Rust owns: produced/accepted slots, histories, production fields, sound countdown, builder records, production/transport ticks, farm/lumber updates, NewGRF production, monthly statistics/closure, daily changes and builder targets/retries.
- C++ keeps: pool/map/spec storage, presentation, bounded NewGRF resolution and load adapters.
- Checks: default `industry-` scenarios and native ABI/lifetime tests.
- Limits: The checks do not exhaust legacy saves, NewGRF resolver programs or industry layouts.
- PRs: #144, #205; boundary #203.

## Industry construction and tile lifecycle (#150)

- Rust owns: industry metadata/text, type registries, builder scratch, destruction, generation, validation/funding/prospecting, initialization, construction completion, tile loops, animation, acceptance, clear/terraform and NewGRF triggers.
- C++ keeps: map/pool shells, rendering, specs, resolvers and persistent storage.
- Checks: `python3 tools/migration.py simulate industry-command-fund industry-command-prospect industry-command-clear industry-command-terraform --jobs 2`, default industry scenarios/comparisons and `industry-water-check-*` (#234).
- Limits: Gaps remain in legacy saves, resolver programs and industry layouts (#156).
- PRs: #218.

## Subsidy lifecycle, route search and awards (#316)

- Rust owns: subsidy scalars, route search, creation/deity checks, cache rebuild/deletion, monthly generation/expiry, delivery awards and company transfer/deletion.
- C++ keeps: pool identity/allocation, cargo specs, news formatting and event enqueueing.
- Checks: default `subsidies-control` and `subsidies-reload`; console adapter compiling unchanged reference monthly lambda.
- Limits: Gaps remain in external NewGRF programs, legacy conversion fixtures, and threaded GUI/presentation (#156).
- PRs: #346.

## Town spatial index and remaining policy (#600)

- Rust owns: the simulation town k-d tree and its insertion, deletion, rebuild and nearest lookups; random-town selection; road-type availability; monthly maximum passenger/mail production; climate masks; cargo-effect selection; house removal costs; the radius, acceptance and supplied-history facades.
- The shared Rust index preserves uint16 coordinates, signed int Manhattan distances, strict splits, the original rebuild threshold and lower-ID nearest ties. Queries allocate nothing. Town and station trees use one stateless native STL selection primitive for the original unsorted permutation; Rust owns tree state and traversal. Town nearest results retain lower-ID ties. Station-radius consumers and their traversal-sensitive town ratings belong to #602.
- C++ keeps: town pool shells and their coupled constructors/destructors, viewport signs and the local-authority presentation index, error formatting, cargo scaling and map/pool access. The shared native k-d template remains compiled for GUI users.
- Limits: Arbitrary NewGRF road availability/error combinations, historical saves and GUI/game-thread integration remain outside the default corpus (#156).
- PRs: #608.

## NewGRF town names and Action 0F (#585)

- Rust owns: Action 0F parsing (`FeatureTownName`) in the INIT stage, per-GRF style and part lists, the generator-name list, recursive seeded generation, style/GRF lookups and cleanup. The loader calls the parser, cleanup and list rebuild directly. Both `TownNameParams` constructors are shared Rust logic; town founding reads its style setting directly and keeps the parameters locally. Name verification calls the Rust generator directly.
- C++ keeps: a facade. `TownNameParams`, the genworld drop-down and `GetGRFTownNameName` read the Rust lists; `GRFTownNameGenerate` passes its `StringBuilder` with an append callback that receives each selected part's bytes. The parser calls the Rust GRF text owner for translation and string insertion, so `TranslateTTDPatchCodes` and `AddGRFString` are facades; debug messages remain native, behind one loading service.
- Limits: Generation preserves the native `gen < styles.size()` assertion. Self-referencing definitions recurse without a guard, as in the original.
- PRs: pending.

## Industry servicing, selection and specification policy (#601)

- Rust owns: servicing classification over vehicles, consist cargo and orders; production-news category and opening event order; random pool selection and registry totals; forest-industry checks; industry history reduction; raw/processing and original-economy policy; construction/removal price arithmetic.
- C++ keeps: pool shells and allocation, specification fields behind canonical accessors, and one native formatting/publication operation per news kind. Station naming and subsidies call the shared Rust owners directly.
- Limits: Distinct train/order/refusal combinations, pool cardinality extremes, native news presentation and scheduling, arbitrary mods and historical saves remain on #156. News and interactive RNG are not serialized; reload observes the original reset and command-phase interactive RNG reseeding.
- PRs: #609.

## Original industry and subsidy vocabulary (#734)

- Industry and subsidy bodies use the original IDs, behaviour/life/control/trigger elements and sets, availability causes, graphics, terrain, production bounds and sound names. Their canonical definitions live in the original-header modules; graphics remain uint16 and sound calls retain uint16 promotion.
- Original explanations sit at the corresponding production, generation, construction, tile, resolver and subsidy operations. History reducers and monthly dispatch bodies remain unchanged.
- C++ ownership, scalar ABI/save views and raw compatibility adapters remain. Private wrapper fields and unused operator/Default APIs belong to the later cleanup closure.
- Checks: original operations/order source reviews and combined exact-head Full. Existing NewGRF, historical-save and presentation limits remain on #156; no C++ retirement is claimed.
- PRs: #753, integrated in #758.

## Original house flags and property vocabulary (#734)

- House properties, validation, publication and climate selection use the original byte-backed flags/elements and word-backed town/climate zones. Raw constructors retain unnamed bits; scalar result adapters preserve all five original `ChangeInfoResult` values and read-failure handling.
- Original explanations accompany the corresponding branches. Property reads, callbacks, diagnostics, GRF disabling and publication keep their order; native specs, defaults and GRF graphs remain owned by C++.
- Checks: original operations/order source review and exact-head Full. The archive attempt differed, so archive equivalence is unclaimed. Inherited malformed-property, historical-save and scheduling limits remain on #156.
- PRs: #759. The remaining town/house vocabulary work stays open.

## Original Town production, road and removal-cost vocabulary (#734)

- `UpdateTownMaxPass`, `CheckTownRoadTypes` and `HouseSpec::GetRemovalCost` use canonical cargo/effect IDs, full-width road-type masks, signed calendar dates and Money. The compatibility re-export preserves the unchanged generation caller and one helper body.
- Passenger/mail random draws, live lookup order, road filtering and saturating removal-cost arithmetic keep the original operations and order. Monthly/history bodies, storage and scalar ABI remain unchanged.
- Checks: original operations/order source review and combined exact-head Full. Archive equivalence is unclaimed; existing save, NewGRF and scheduling limits remain on #156.
- PRs: #764, integrated in #765. Other Town vocabulary remains in the cleanup workset.

## Original Town naming and import vocabulary (#734)

- Existing name validation, custom-name handling and import bodies use the original helper names and explanatory comments. The shared `MAX_LENGTH_TOWN_NAME_CHARS` includes the terminating NUL; raw IDs, seed arithmetic, callback order and partial import effects are preserved.
- Native parsing, file/JSON access, pool/map shells and presentation remain in C++. The cleanup adds no storage owner or interface.
- Limits: Existing empty-spiral TownID and floating-conversion qualifications, arbitrary NewGRF names, malformed imports and historical-save domains remain on #156.
- PRs: #768, integrated in #776. Other Town vocabulary remains in the cleanup workset.

## Original Town generation vocabulary (#734)

- Generation, default-count, random-placement and immediate name/grid helpers use the original names and canonical IDs, layouts, sizes and difficulty constant. `TownSize` and `TownLayout` have one definition in `town_type`; founding reexports preserve existing caller paths. `Tile` reuses `TileIndex`.
- Raw byte/word domains, count clamps, allocation/retry and RNG order, name scratch, progress/cancellation and scalar service contracts remain unchanged. Native map/pool/frame ownership stays in C++.
- Limits: Existing deletion-assert ordering, invalid setting domains, final-fallback, NewGRF, historical-save and scheduling qualifications remain on #156. Other founding families remain in the cleanup workset.
- PRs: #779, integrated in #780.

## Original Town creation vocabulary (#734)

- Town creation and layout initialization use the original helper names, canonical sizes/layouts, cargo effects, company IDs and growth flags. Initial rating and winter/desert cargo-goal constants have one definition in the original header modules.
- Field/count initialization, generating context, climate goals, layout/RNG decisions, growth iteration and directory/noise callbacks keep their captured operations and order. Raw service/record contracts and native ownership are unchanged.
- Limits: Inherited initialization/assertion ordering and finite raw-setting, mod/save and scheduling coverage remain on #156. Other Town families remain in the cleanup workset.
- PRs: #783, integrated in #786.

## Original Town placement and coastal vocabulary (#734)

- Grid alignment, placement checks and coastal search use the original helper names, canonical tile/layout/ground values and explanatory comments. Map-edge and close-town checks, spiral counts and height bounds, short circuits, scan order, strict furthest-distance selection and the invalid-tile sentinel retain their captured operations.
- Native map/pool storage, service observations, records and raw interfaces remain unchanged. Source review, the exact unchanged depth-6 lint carry and exact-head Full pass; archive equivalence is unclaimed. Inherited read-staging differences and coverage limits remain on #156.
- PRs: #790, integration 122. Other Town vocabulary remains in the cleanup workset.

## Original Town found and rename command vocabulary (#734)

- Town founding policy retains its full byte domain in `town_type.rs`, with compatibility reexports for existing callers. Found/rename commands use canonical settings, command/name limits and the original local price-table spelling.
- Existing validation, coordinate/name observations, costs, callbacks and execution order are preserved. Native records, scalar interfaces, macro types still in use and unselected generation/creation helpers retain their shapes.
- Source operations/order review, exact contract acceptance and combined Full pass. Archive equivalence is unclaimed; inherited fidelity differences and coverage limits remain on #156. PR #795, integrated in #799; remaining Town vocabulary stays open.
