# World-state ownership and placement

Design: [#90](https://github.com/fetch-laboratories/openttd-rust/issues/90). Ownership transfers follow [storage ports](../porting.md#storage-ports); per-owner work-order specs live on their GitHub issues (#716, #656, #634, #635, #637, #638, #717, #906, #907).

## Constraints in the current game

- `Map::Allocate` replaces both map arrays; mutable C++ tile references must move with their allocation. Tile indices are `uint32` and type-dependent fields share bits.
- Pools select the first free slot, support indexed load allocation and ID reuse, optionally cache allocations and invoke destruction hooks. An ID is not generation-checked: resolve IDs under source lifetime rules. Do not add compaction, generation counters, refcounts or new stale-ID rejection.
- `StateGameLoop` orders timers, tiles, vehicles and landscape; `RunTileLoop` uses LFSR order and special tile-0 handling. Sorting or parallelizing changes observations and RNG draws.
- Rust owns temporary link-graph job computation snapshots and TGP heightmaps; neither moves global map/station storage. Until a storage owner moves them, C++ owns map arrays and live pools; C++ pointers remain opaque contexts (never Rust views of STL/pool internals or polymorphic shells).

## Map access and shared view (#108, #274, #565)

- C++ retains canonical map allocation, setters and field-wise save adapters until the map storage port. Rust accesses live fields via `map_func::World` ([map access](../porting.md#map-access)); C++ references may alias its pointers, so raw access forbids concurrent conflicting access. Preserve observation/write order across callbacks.
- `Map::Allocate` covers new games, modern/legacy loads and tests. Serialization reads live fields before async compression. Link-graph workers use private graph copies and map dimensions, not tile arrays; keep job join/reset order.
- The shared map descriptor table holds addresses of native map statics; entries load current pointers, `log_x` and size, pinned by generated ABI probes.
- **`tile_loop.rs` invariant:** handlers may mutate tiles/pools, run landscape/road/crash commands and queue script events (`InsertEvent`), but cannot reset, load, report progress or run a script VM, and do not change map dimensions, climate, tree placement, tick counter, editor mode, road-rebuild, ambient settings, or `_misc_grf_features` (changes only on reset / GRF `ActionD`). Batches may read those settings once and retain descriptor metadata across dispatch; keep ambient callback RNG order and post-callback tree field reads.
- Road YAPF searches may resolve unchanging vehicle facts (road/tram kind, owner, compatible types, display/order speed) once per search while reading tile fields/limits at source points.

## Saves

- Keep chunk IDs, versions, field widths and reference numbering (`index + 1`, `0` for null) without whole-record byte serialization or version bumps. Rust-owned persistent state must be visible before mutating calls return.
- Named native descriptors address shared record fields directly (`Record().x_pos` saves as `x_pos`), without copied scalar staging. Preserve partial writes on load error, `NULL` cleanup and pointer-fixup order.
- Resolve record references via internal adapters and native pools; end the loader's temporary integer-in-pointer phase before Rust follows links. Keep throwing loaders in C++ with no Rust frame spanning them.
- Back links, caches, shell pointers and dispatch metadata stay `NOSAVE` and rebuild at the original phase.

## Records and ABI evidence

- Build platform-specific consumers (textual search cannot certify types).
- Pin size, alignment and every field offset/width (including union arms) with named ABI probes across supported targets ([ADR 0044](../adr/0044-supported-targets-no-releases.md)); do not assume LP64 padding or class-return ABI. Generate scalar base types with inline conversions — never overlay `StrongType` or `EnumBitSet` on an integer. Generated headers are build outputs, not checked-in schemas.
- Keep desync snapshots and plain runs ([evidence](../porting.md#evidence)); rebuilding caches can hide faults.

## Pool record placement (#634, #635)

Pool records sit **beside** their shells (measurements on [#634](https://github.com/fetch-laboratories/openttd-rust/issues/634#issuecomment-6671702315)). Every brief enforces:

1. **No out-of-line record↔shell call:** Rust typed ID resolution returns the record directly; slot iteration reaches the record in one load; C++ reads inline via `Record()` (`this->record->field`). Routing a Rust-called service through `Record()` is a [design fault](../porting.md#design-faults).
2. **No stored references:** replace every reference member (e.g. `GoodsEntry` / town / industry reference blocks).

- **Beside:** station, waypoint, `GoodsEntry`, airport, town, subsidy, vehicles (retire remaining `VehicleRecordFromShell` in `#656`/`#275`).
- **No shell:** cargo packets, cargo payments, road stops and industries; the record is the pool item ([below](#cargo-packets-cargo-payments-and-road-stops-634)).
- **If inside placement is ever chosen:** allocate in the pool slot immediately before the shell, never as a C++ member or base class (base-class tail padding differs between Itanium and MSVC).
- **Revisit trigger:** record↔shell hops reach 0.5% of loop Ir (#275) or cache profiling shows record-line misses.

## Orders and order backups (#906)

- `OrderListPool` is a `RustPool`. Each `OrderList` shell binds one `OpenTTDOrderListRecord` (the NOSAVE members, the orders and `old_order_index`) at its index from its constructor to its destructor; the record keeps its address while the list lives, pool growth included, and a reused ID is a new list.
- The orders are a `Vector` (`data`, `length`, `capacity`) C++ reads in place. Every slot below `capacity` holds a live order: an erased slot keeps its bytes until a resize exposes it again with the default order. `insert` clamps to the length; growth follows the target's standard library.
- `Vehicle::orders` holds the list's record (`OrderListLink`): Rust loads it directly and C++ reaches the shell inline. During a load it holds the reference number until pointer fixing resolves `REF_ORDERLIST` through the pool; the NOSAVE members are zero until `AfterLoadVehiclesPhase1` calls `Initialize`. `first_shared`, `next_shared` and `previous_shared` hold vehicle shells until #656.
- `ORDR`, `ORDL` and the old order pool are Rust; the C++ facades of the old pool serve `AfterLoadVehiclesPhase1`, `LoadOldVehicle` and the load's start and end until their owners move (#656, #669).
- `OrderBackup` has no C++ shell: the order backup pool is a `RecordPool`, `BKOR` is Rust, and C++ keeps only static facades and the pool's `RustRecordPoolBase`. A backup's `clone` is null or a live vehicle's record (`ClearVehicle` rewrites it before the vehicle dies), and holds the reference number until pointer fixing. Bodies go by the slot the pool's iterator yields: a loaded backup's `index` member is 0 in any slot, as the original's value-initialisation leaves it (#1322).
- A Rust table's struct member runs a Rust `StructHandler`, which keeps one process-wide load description that each completed header read replaces.

## Link graphs (#717)

- `LinkGraphPool` and `LinkGraphJobPool` are `RustPool`s whose shells stay as thin C++ pool items (the GUI and the console fixtures read `LinkGraph` shells; the job shell holds the `std::thread`). Each shell's constructor binds one Rust record, `OpenTTDLiveGraph` or `OpenTTDLinkGraphJobRecord`, and writes the record's `index` there; Rust reads the index in place for the scheduler's assertions, `Merge`, station membership, the chunk rows and the reference numbers.
- A job's `graph` is a private snapshot of the live graph: a copy of its nodes and edges with no shell and the index of the graph it copied (the original's job-to-graph link). The worker reads only the snapshot and the job's settings copy and writes `nodes` and `edge_flows` once, before `completed`.
- `LinkGraphSchedule::schedule` and `running` are `VecDeque`s of record pointers in a process-wide Rust static. `LGRS` reads and writes them in place (`SL_REFLIST` over a Rust list), so a failed load leaves what it read and the null-pointers pass clears them; between load and pointer fixing they hold reference numbers.
- `LGRP`, `LGRJ`, `LGRS` and `AfterLoadLinkGraphs` are Rust. The job's description copies the settings rows the native settings table gives once (a leaf that retires with the settings owner, #1321) and adds the job's own members.
- **Flow publication boundary (#634):** the one entry is `cargo_flow::link_graph_job_destruct`, reached only from `~LinkGraphJob` after the join on the game thread. It returns while the job pool is cleaning, asserts that the job was not aborted, and hands over the job's snapshot, its nodes' flow maps and its edge flows. It writes only the stations' `GoodsEntry` flows (`GetOrCreateData`, `ClearData`), the reroute and the station windows; no flow borrow spans a station call. `automatic_distribution` stays a live settings query, which leaves with the settings owner (#1321).

## Cargo packets, cargo payments and road stops (#634)

- `CargoPacket`, `CargoPayment` and `RoadStop` are `RecordPool` items, and their generated declarations are C++'s types of those names. An item's `index` is always its slot. Only the packet pool caches freed items.
- **Packets** (`cargopacket.rs`, `cargo_storage.rs`). A cargo list's node holds the packet's address; while a save loads it holds the reference number until pointer fixing resolves `REF_CARGO_PACKET`, and nothing dereferences it before. `CARGOPACKET_POOL.can_allocate` runs where the original calls `CanAllocateItem`, before `Split` computes the feeder share.
- **Payments** (`cargo_payment.rs`). `CargoPayment::delete` settles, then frees, and does nothing for null; cleaning the pool frees without settling. `Vehicle::cargo_payment` stays a C++ member, null or a live payment, read by `get_payment` and written by `set_payment` until #656 PR 2.
- **Road stops** (`roadstop_base.rs`, `road_stop.rs`). `next` holds a stop, or the reference number until pointer fixing. Every stop of a drive-through line points at one `Entries` box, which the `BaseEntry` stop frees when it is dropped, in cleaning too. `Station::bus_stops` and `truck_stops` stay C++ members until #634 PR 2, reached through `primary`, `head` and `set_stop_head`.
- `CAPA`, `CAPY`, `ROAD`, `CargoPacket::AfterLoad` and both payment loops of `AfterLoadGame` are Rust. C++ makes packets for `STNS`, `VEHS` and the old loader and road stops for the `SLV_6` conversion, and deletes payments in `vehicle.cpp` and `vehicle_sl.cpp`, through free functions; the station window and two script files read packets in place.

## Shared pool policy (#716)

- Reuse `#716`'s shared Rust pool primitives (`src/rust/pool.hpp`, `rust/openttd-kernels/src/pool.rs`, shared-record generator) with no second metadata authority or stored field references.
- Keep typed native allocation/deallocation, pool-index access and shell destruction while C++ shells exist. Preserve publication before construction, live shell slot throughout destruction, record binding/retirement at original owner-member points and free-before-post-hook order. Return indexed load errors to C++ before `SlErrorCorruptFmt` throws; keep borrowed resolver shells nonpooled.
- **Pools with no C++ shell** use `pool.rs`'s `RecordPool`: the slot holds the Rust record as shell and record. A record supplies its name, maximum, growth step and index through `PoolRecord`. `allocate` takes the slot, then has a closure build the record from its index, then binds it, as C++ allocates before it evaluates a constructor's arguments; `delete` unbinds the record, drops it, asserts that its `index` named its slot and frees the slot, as C++ runs the destructor before `operator delete`. C++ reads such a pool through `pool.hpp`'s read-only `RustPoolView` over one export of its owner and lists it for `PoolBase::Clean` with `RustRecordPoolBase`; it never allocates or deletes.
- All-pools-before-map includes `SpriteGroupPool`, which moved with #1192: a Rust `PoolCore` owner of the group records, with no C++ shell, and a C++ `PoolBase` facade for `PoolBase::Clean`. It excludes the three phase-5 network pools (`NetworkClientInfoPool`, `NetworkClientSocketPool` in #730; `NetworkAdminSocketPool` in #1199; [ADR 0057](../adr/0057-networking-moves-to-phase-5.md)). Read-only native iterator wrappers may stay with later consumers.
- **Nonpooled vs pooled shell binding:** pooled production shells bind/retire by index — never infer membership from an uninitialized/copied index or retire a caller-owned record from a borrowed shell. The O(extent) shell-identity scan is quadratic on LGRP/`CleanPool`/`CargoPacket` and serves nonpooled shells only: delete fixture-only stack/copy shells rather than keeping the scan alive for them.

## Readers and pool briefs

### Readers (phase 3)

- `#669` tracks remaining reader owners and selection events. Retain script VM, registration glue, stack conversions and exception/suspension shims until phase 6.
- Executable API header methods belong to their API owners; whole headers and forwarding methods are not savings.
- Reader evidence compares API returns, errors, command results/enumeration and protocol packets/ordering/timeouts/errors — world-state equality alone misses these.
- Reader owners use integrated interfaces only; root supplies shared services once ([integration](../root-workflow.md#integration)).

### Every pool brief (phase 2)

- Include full allocation bookkeeping (`data`, `used_bitmap`, `first_free`, `first_unused`, `items`, `checked`, `cleaning`, cache state), normal/indexed allocation, reuse, iteration, reset/cleanup, publication and destruction hooks.
- Generic native `Pool<...>` earns no repeated deletion credit while any C++ pool instantiates it.
- Move every Rust-used name, container or cache field in phase 2; only C++-only fields wait for a named later owner. `#627`'s per-container STL leaves were a phase-3 necessity and do not justify per-field leaves in phase-2 records.
- List and retire the pool's [#736](https://github.com/fetch-laboratories/openttd-rust/issues/736) console probes, dual-role `tools/simulation/*-fixture.hpp` headers and Catch2 files inside the pool port rather than adding fixture shims (keep one only for a named unported C++ consumer, recorded on #736).

### Shell dispositions

| Boundary | Phase-2 ownership and exact later-owned remainder |
| --- | --- |
| Vehicle/type shells | `#656`/`#598`/`#599` takes maintenance, cargo/identity/loading, resolver fields, names and Rust-used sprite/cache fields; existing controller/cargo/order/visual/occupancy owners stay canonical. The scalar members are in `VehicleRecord`, `Consist` (`service_interval`), `TrainState` (`cached_override`) and the road state (`roadtype`, `compatible_roadtypes`) since #656's first PR. Still in the shells: `name`, `sprite_cache`, `cargo`, `cargo_payment`, `vcache`, `grf_cache`, `current_order`, `orders`, `next_shared`, `previous_shared`, the consist aliases, `gcache`, `gv_flags` and the aircraft aliases (#656 PR 2); `coord`, `bounds`, viewport hash links and `fill_percent_te_id` → phase 5; `old_orders` → `#669` legacy conversion. |
| Stations/road stops/cargo | `#634` takes names, Rust-used caches, spec-ref vectors, custom road-stop data, catchment/loading/nearby facades, `GoodsEntry` cargo/flow attachments and `CargoPacket`/`CargoPayment` pools. Link-graph owner takes flow/completed-job publication. `sign` → phase 5; specs → `#669`. |
| Town/industry/subsidy | `#635` takes town `psa_list`, Rust-used `cached_name`/caches, town/station links and subsidy flags. The industry has no shell since its PR 1; `IBLD`, `ITBL` and the builder's C++ view follow in a later PR. Town `cache.sign`/`show_zone` → phase 5; presentation-only `cached_name` → phase 4 (the industry's is a member of its record, which Rust fills through the C++ formatter; formatting `STR_INDUSTRY_NAME` reads it again, so the fill holds no borrow); PSA pool → `#638`; `HouseSpec` → `#669`. |
| Engine | `#637`/`#497` holds info, vehicle-specific info, original image/type/list position, GRF/override/badge payloads, lifecycle, names, `index` and the display members in one record (`engine.rs`). `EnginePool` and `EngineRenewPool` are `RustPool`s; every shell is a pool item, and a renewal link is null or a live renewal's record (its reference number between `ERNW`/`PLYR` load and `FixPointers`). The load staging (`saveload/engine_sl.rs`) and the TTO engines (`saveload/oldloader_sl.rs`) are Rust statics of records with no shell; a staged `index` is its position. `EIDS`, `ENGN`, `ENGS` and `ERNW` are Rust. Both shells and their allocation stay native until the engine and autoreplace GUI (phase 5). The original engines are `table/engines.rs`; `CommitVehicleListOrderChanges` sorts through `std_sort.rs`, whose order on equal keys is libstdc++'s on every platform. |
| Orders/lists/backups | `#906` takes all fields, pool state, `old_order_index` and `OldOrderSaveLoadItem::{index,next,order}`; backups have no shell. `Vehicle::orders` alias and `Order::ConvertFromOldSavegame` with its four afterload statements wait for `#656`. |
| Company/group | `#907` takes settings, finance/stats aliases, identity, names/livery, free-unit/free-group state and Rust-used links. PR 1 moved the company record (`OpenTTDCompanyRecord`: identity, names, finances, colour and liveries, settings, renewal list, available types, infrastructure) and `CompanyPool` (`RustPool`) to `company_base.rs`; `face`, `group_all`, `group_default`, the unit-number bitmaps and `GetEngineLivery`'s livery read stay C++ until its second and third PRs. AI instance/config → `#669`; auth-list → phase 5 networking ([ADR 0057](../adr/0057-networking-moves-to-phase-5.md)); `Group::folded` → phase 5 GUI. |
| LinkGraph/LinkGraphJob | `#717` took the records with their index, graph/settings snapshots, join/abort state, annotations, flows, the three chunks and completed-job publication. The shells (pool identity, GUI and fixture readers) and the job's thread handle behind named start/join stay until phase 5 platform threading. |
| Small pools | `#638` (+ `#498` `ObjectSpec`) takes objects, depots, signs, goals, story pages/elements, league tables/elements, persistent storage and Rust-used strings. `Sign::sign` → phase 5 drawing/viewport. |

**Persistent storage (`#638` PR 1).** `PersistentStorage` is a `RustPool` item that holds only its record pointer: its constructor body creates the Rust record (`grfid`, `feature`, `tile`, `storage`, the private `prev_storage`) and binds it at `this->index`; its destructor retires the record, deletes it (leaving the changed-array registry, then freeing it), and the pool then frees the slot. C++ reads the record's declared prefix in place through `Record()`. The registry stays keyed by the shell's address. Allocation stays a native operation behind the storage table, whose descriptor member Rust iterates through a `TypedPool`; `PSAC` is Rust (`saveload/storage_sl.rs`). The 16-entry old-save arrays are plain shells over a Rust array, not pool items. `ObjectSpec` is the generated Rust record itself (no C++ subclass); C++ reaches it through free functions (`GetObjectSpec`, `IsObjectSpecAvailable` and the like) over the stable view `openttd_rust_object_specs()` returns, and `_object_specs` and the empty record are Rust statics C++ reads in place.

**Objects (`#638` PR 2).** `Object` is a `RecordPool` item, and its generated declaration is C++'s `Object` (`object_base.rs`, `object_base.h`). An object's `index` is always its slot. `town` holds the town's shell, or the reference number between load and pointer fixing; `CmdDeleteTown` nulls it before the town goes and `Town::PostDestructor` rehomes the object after the town has left its pool. Rust reaches an object by its tile through `object_map.rs` and iterates the live pool, so a body may delete the object it visits. The type counts stay beside the pool in `objects.rs`: allocation, deletion and cleaning do not touch them. `OBJS` and the object conversions of `AfterLoadGame` are Rust. `MakeObject` and `GetObjectRandomBits` stay native leaves (#565); drawing, the object GUI and the inspect window read through the view (phase 5).

**Goals, story book and league tables (`#638` PR 3).** `Goal`, `StoryPage`, `StoryPageElement`, `LeagueTable` and `LeagueTableElement` are `RecordPool` items whose generated declarations are C++'s types of those names (`goal_base.rs`, `story_base.rs`, `league_base.rs`). A text is a Rust-owned `NativeVec<u8>` of encoded bytes, which C++ reads as `RustEncodedText`; a view of it expires on assignment. References between records are IDs. `StoryPageRef::delete` deletes the page's elements first, while cleaning the page pool deletes none, as `~StoryPage` returned early then. The two sort counters are Rust's. `GOAL`, `STPE`, `STPA`, `LEAE` and `LEAT` are Rust: a row's index narrows to its ID's width before the pool tests it, and its texts pass through `StagedTexts`, since the codec's string is a `Vec<u8>`. The command facades (phase 5) and the goal, story book, league and toolbar windows (phase 5), which read through the views, stay C++.

**Industries (`#635` PR 1).** `Industry` is a `RecordPool` item, and its generated declaration is C++'s `Industry` (`industry/record.rs`, `industry.h`). Its slots and texts are Rust-owned vectors that C++ reads and never resizes; an accepted slot's history is its own allocation, which keeps its address while the slots move. `town`, `neutral_station` and `psa` hold C++ shells, or reference numbers between load and pointer fixing. An industry a check only proposes lives on the caller's stack with the index `Invalid` and never enters the pool. `delete_industry` runs the destructor, frees the slot, then makes the two window calls of `PostDestructor`; cleaning the pool drops the records and runs neither. The registry of each type's industries is the builder's, which allocation and cleaning do not touch: construction, `INDY` and the old loader insert, the destructor erases. `INDY` narrows a row's index before the pool tests it, and its staged arrays keep `last_month_transported` from one load to the next, as the original's do. The windows, the script API and drawing read through the view (phase 5).
