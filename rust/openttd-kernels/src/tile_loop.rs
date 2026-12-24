/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tile scheduler (`RunTileLoop`): the LFSR walk, tile-zero handling and dispatch to the tile
//! loop owners. Map arrays stay in C++. Batch settings are read once per entry and only the map
//! descriptor's allocation metadata spans dispatch; `docs/design/world-state.md` ("Shared
//! map view") gives the interval that permits both.
#![allow(unsafe_code)]

use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::landscape::{TILE_UPDATE_FREQUENCY, TILE_UPDATE_FREQUENCY_LOG};
use crate::map_type::{MAX_MAP_SIZE_BITS, MIN_MAP_SIZE_BITS};
use crate::services_assert::native_check;
use crate::tile_type::{TileIndex, TileType};
use crate::{ground, industry, services, town, trees, water};
use std::ffi::c_uint;
use std::mem::MaybeUninit;

/// `feedbacks`: maximal length LFSR feedback terms, from 12-bit (for 64x64 maps) to 24-bit
/// (for 4096x4096 maps). Extracted from <http://www.ece.cmu.edu/~koopman/lfsr/>. The length
/// is the original's `static_assert`: a table of any other size does not compile.
const FEEDBACKS: [u32; (2 * MAX_MAP_SIZE_BITS - 2 * MIN_MAP_SIZE_BITS + 1) as usize] = [
    0xD8F,
    0x1296,
    0x2496,
    0x4357,
    0x8679,
    0x1030E,
    0x206CD,
    0x403FE,
    0x807B8,
    0x0010_04B2,
    0x0020_06A8,
    0x0040_04B2,
    0x0080_0B87,
];
/// `static_assert(2 * MIN_MAP_SIZE_BITS >= TILE_UPDATE_FREQUENCY_LOG)`: the unsigned
/// difference fails constant evaluation when it would be negative.
const _: u32 = 2 * MIN_MAP_SIZE_BITS - TILE_UPDATE_FREQUENCY_LOG;

/// `_cur_tileloop_tile`. Serialized by the game-state mutex on both GUI threads; raw
/// save/load access occurs only at the original serial boundaries. Never form a Rust reference.
static mut CUR_TILELOOP_TILE: TileIndex = TileIndex::from_base(0);

/// Stable canonical storage for DATE, old-loader, reset and afterload repair, as the
/// base integer of the `#[repr(transparent)]` tile.
pub(crate) fn cur_tileloop_tile_storage() -> *mut u32 {
    (&raw mut CUR_TILELOOP_TILE).cast::<u32>()
}

/// [`cur_tileloop_tile_storage`].
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tile_loop_cursor() -> *mut u32 {
    cur_tileloop_tile_storage()
}

/// Existing industry tables consumed by this entry, borrowed for the batch.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IndustryServices {
    pub production: *const industry::Services,
    pub construction: *const industry::ConstructionServices,
    pub lifecycle: *const industry::LifecycleServices,
    pub tiles: *const industry::TileServices,
    pub generation: *const industry::GenerationServices,
}

/// Direct ground owners and the batch's settings.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GroundServices {
    pub clear: *const ground::ClearServices,
    pub rail: *const ground::RailServices,
    pub road: *const ground::RoadServices,
    pub road_command: *const crate::road_cmd::CommandContext,
    pub tunnel: *const ground::TunnelServices,
    pub water: *const water::WaterServices,
    pub climate: crate::landscape_type::LandscapeType,
    pub editor: bool,
    pub rebuild: bool,
}

/// Each native handler remains separately typed; map reads use the shared table.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Services {
    pub shared: *const services::Services,
    pub trees: *const trees::TreeServices,
    pub industry: IndustryServices,
    pub ground: GroundServices,
    pub town: *const town::Leaves,
    pub station: *const crate::station_lifecycle::Services,
    pub objects: *const crate::objects::ObjectServices,
}

// The measured scheduler budget requires dispatch inside the LFSR loop; an
// uninlined closure cost 47 instructions per visit versus the native 18.
// `AMBIENT` is the batch's `AmbientSoundEffect` feature gate, so a disabled gate costs
// nothing per clear, tree or water tile. `ground` is the batch's context, built once per
// call to `run`; its silent reader serves every arm.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) unsafe fn dispatch<const AMBIENT: bool>(
    tile: TileIndex,
    settings: trees::LoopSettings,
    tick_counter: u64,
    s: &Services,
    ground: &ground::TileLoop<'_>,
) {
    // Reached tables are immutable and live for the synchronous batch. Owner
    // entries end their accesses before callbacks; only scalar cursor is local.
    let types = &ground.world.types;
    let map = ground.world.dimensions;
    let size_y = ground.size_y;
    let tile_type = ground.world.kind(tile);
    let g = &s.ground;
    match tile_type {
        TileType::MP_CLEAR => ground::tile_loop_clear::<AMBIENT>(ground, tile),
        TileType::MP_RAILWAY => ground::tile_loop_track(ground, tile),
        TileType::MP_ROAD => ground::tile_loop_road(ground, tile),
        TileType::MP_HOUSE => unsafe { town::house::tile_loop(s.town, s.shared, tile) },
        TileType::MP_TREES => unsafe {
            let settings = trees::LoopSettings {
                ambient_callback: AMBIENT,
                ..settings
            };
            trees::tile_loop_trees(
                &trees::Trees::new(s.trees, s.shared),
                types,
                tile,
                &settings,
                tick_counter,
            );
        },
        TileType::MP_STATION => unsafe {
            crate::station_lifecycle::tile_loop_station(
                tile,
                &*s.station,
                types,
                settings.size_x,
                size_y,
            );
        },
        // `TileLoop_Void` is exactly `TileLoop_Water(tile)`.
        TileType::MP_WATER | TileType::MP_VOID => unsafe {
            water::tile_loop_water(
                &water::Flood::new(&ground.world, &*g.water),
                tile,
                tile_type,
                AMBIENT,
            );
        },
        TileType::MP_INDUSTRY => unsafe {
            // A branch-local copy keeps the batch snapshot's address from escaping,
            // so its hot fields stay in registers for the other arms.
            let industry_services = s.industry;
            industry::tile_loop(tile, map, &industry_services);
        },
        TileType::MP_TUNNELBRIDGE => ground::tile_loop_tunnel_bridge(ground, tile),
        TileType::MP_OBJECT => unsafe {
            crate::objects::tile_loop_object(&*s.objects, tile);
        },
        // `_tile_type_procs[GetTileType(tile)]` indexes its 16 entries without a check, and
        // only the original tile types above are ever stored, so this arm is unreachable
        // rather than a `NOT_REACHED`.
        _ => unsafe { std::hint::unreachable_unchecked() },
    }
}

/// `RunTileLoop`: gradually iterate over all tiles on the map, calling their tile loop
/// once every `TILE_UPDATE_FREQUENCY` ticks.
/// # Safety
/// Dimensions are legal original map dimensions. All service
/// reached pointers/tables are immutable and live; each native entry owns its lazy
/// result context independently. Calls are serialized with reset and
/// save/load. Callbacks are noexcept; reentry sees the cursor before this batch.
pub(crate) unsafe fn run(settings: trees::LoopSettings, services: *const Services) {
    let mut storage = MaybeUninit::uninit();
    // SAFETY: `RunTileLoop` runs in the game loop or world generation, serialized by the
    // game-state mutex; the guard drops at the end of this body.
    let _framerate =
        unsafe { PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_LANDSCAPE) };

    // `Map::LogY()` and `TimerGameTick::counter` are the original's reads inside the
    // accumulator's scope, each read once for the batch; `run_batch` takes `Map::LogX()`
    // from its descriptor.
    // SAFETY: The caller's live immutable table.
    let shared = unsafe { &*(*services).shared };
    let log_y = shared.map_log_y();
    let tick_counter = (shared.tick_counter)();
    // SAFETY: Same contract; the gate was read once for the batch.
    unsafe {
        if settings.ambient_callback {
            run_batch::<true>(log_y, settings, tick_counter, services);
        } else {
            run_batch::<false>(log_y, settings, tick_counter, services);
        }
    }
}

/// `run` with the batch's ambient feature gate as a constant.
/// # Safety
/// As `run`.
#[allow(clippy::inline_always)]
#[inline(always)]
unsafe fn run_batch<const AMBIENT: bool>(
    log_y: c_uint,
    settings: trees::LoopSettings,
    tick_counter: u64,
    services: *const Services,
) {
    // SAFETY: The caller supplies a live immutable table; no state borrow spans
    // dispatch. A nested call therefore preserves original commit-after-batch.
    // Copy only immutable pointer/function/settings metadata into an unescaped
    // entry-local value; unused/null child tables are never dereferenced.
    let snapshot = unsafe { *services };
    let s = &snapshot;
    // The batch loads the descriptor once. Its serialized no-reset/no-yield call
    // graph keeps it live; only descriptor metadata, never a map access, spans dispatch.
    let shared = unsafe { &*s.shared };
    // The descriptor's `Map::LogX()` is the batch's one read of the map width.
    let world = crate::map_func::World::new(shared);
    let log_x: c_uint = world.dimensions.log_x;
    let size_y: c_uint = 1 << log_y;
    let ground = ground::TileLoop::new(
        &world,
        size_y,
        &s.ground,
        trees::LoopSettings {
            ambient_callback: AMBIENT,
            ..settings
        },
    );

    // The pseudorandom sequence of tiles is generated using a Galois linear feedback
    // shift register (LFSR). This allows a deterministic pseudorandom ordering, but
    // still with minimal state and fast iteration.
    let feedback = FEEDBACKS[(log_x + log_y - 2 * MIN_MAP_SIZE_BITS) as usize];

    // We update every tile every TILE_UPDATE_FREQUENCY ticks, so divide the map size by
    // 2^TILE_UPDATE_FREQUENCY_LOG = TILE_UPDATE_FREQUENCY.
    let mut count: c_uint = 1 << (log_x + log_y - TILE_UPDATE_FREQUENCY_LOG);

    let mut tile = unsafe { CUR_TILELOOP_TILE };
    // The LFSR cannot have a zeroed state.
    native_check!(tile != 0);

    // Manually update tile 0 every TILE_UPDATE_FREQUENCY ticks - the LFSR never iterates
    // over it itself.
    if tick_counter.is_multiple_of(u64::from(TILE_UPDATE_FREQUENCY)) {
        unsafe { dispatch::<AMBIENT>(TileIndex::from_base(0), settings, tick_counter, s, &ground) };
        count -= 1;
    }

    while count != 0 {
        count -= 1;
        unsafe { dispatch::<AMBIENT>(tile, settings, tick_counter, s, &ground) };

        // Get the next tile in sequence using a Galois LFSR.
        tile = TileIndex::from_base(
            (tile.base() >> 1)
                ^ ((tile.base() & 1)
                    .cast_signed()
                    .wrapping_neg()
                    .cast_unsigned()
                    & feedback),
        );
    }

    unsafe { CUR_TILELOOP_TILE = tile };
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGroundLoopServices" ["landscape"] => GroundServices {
        clear,
        rail,
        road,
        road_command,
        tunnel,
        water,
        climate,
        editor,
        rebuild,
    };
    "OpenTTDIndustryLoopServices" ["landscape"] => IndustryServices {
        production,
        construction,
        lifecycle,
        tiles,
        generation,
    };
    "OpenTTDLandscapeLoopServices" ["landscape"] => Services {
        shared,
        trees,
        industry,
        ground,
        town,
        station,
        objects,
    };
}

/// `RunTileLoop` on every original map size, five tick phases, three start cursors and
/// reentry, plus the live LFSR-neighbour mutation, against the original's visits and cursors
/// in `tile_loop/comparison-oracle.txt`.
#[cfg(test)]
mod comparison_tests {
    use super::*;
    use crate::framerate_type::testing::{self as framerate, Effect};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::oracle;
    use crate::test_tables::{OBJECTS, SHARED};
    use std::cell::{Cell, RefCell};
    use std::ptr;

    const ORACLE: &str = include_str!("tile_loop/comparison-oracle.txt");
    /// Station (5) and object (10) kinds; other kinds would dispatch elsewhere.
    const NATIVE_TYPES: [u8; 4] = [5, 10, 10, 5];

    /// The fixture's visit observation and reentry state.
    #[derive(Default)]
    struct Run {
        hash: u64,
        count: u64,
        reenter: bool,
        nested: bool,
        mutate: bool,
        start: u32,
        feedback: u32,
    }
    thread_local! {
        static RUN: RefCell<Run> = RefCell::new(Run::default());
        static TILES: Cell<*mut BaseTileLayout> = const { Cell::new(ptr::null_mut()) };
        static EXTENDED: Cell<*const ExtendedTileLayout> = const { Cell::new(ptr::null()) };
        static ENTRY: Cell<Option<(trees::LoopSettings, *const Services)>> =
            const { Cell::new(None) };
        static TICK: Cell<u64> = const { Cell::new(0) };
        /// The next tile of the running entry's LFSR walk, the one tile that belongs to the
        /// headquarters.
        static NEXT: Cell<u32> = const { Cell::new(0) };
        /// The feedback term of the batch's map.
        static FEEDBACK: Cell<u32> = const { Cell::new(0) };
        /// `Map::Size()` of the batch's map.
        static SIZE: Cell<u32> = const { Cell::new(0) };
        /// Map log sizes withheld from the statics until the accumulator begins.
        static DEFERRED: Cell<Option<(c_uint, c_uint)>> = const { Cell::new(None) };
    }
    /// `TimerGameTick::counter` of the batch under test.
    extern "C" fn tick_counter() -> u64 {
        STEPS.with(|steps| steps.borrow_mut().push(Step::Tick));
        TICK.get()
    }

    /// The fixture's `NativeVisit`: hash, count, optional mutation, then one nested entry.
    fn visit(tile: u32, kind: u8) {
        let start = RUN.with(|run| run.borrow().start);
        // The walk goes on from its start after tile 0, which it never iterates over itself.
        let following = if tile == 0 {
            start
        } else {
            (tile >> 1) ^ (0_u32.wrapping_sub(tile & 1) & FEEDBACK.get())
        };
        let (mutate, feedback) = RUN.with(|run| {
            let mut run = run.borrow_mut();
            run.hash = (run.hash ^ (u64::from(tile) << 4) ^ u64::from(kind))
                .wrapping_mul(1_099_511_628_211);
            run.count += 1;
            (run.mutate, run.feedback)
        });
        STEPS.with(|steps| {
            let mut steps = steps.borrow_mut();
            if steps.last() != Some(&Step::Visits) {
                steps.push(Step::Visits);
            }
        });
        if mutate && tile != 0 {
            let next = (tile >> 1) ^ (0_u32.wrapping_sub(tile & 1) & feedback);
            // SAFETY: The LFSR successor stays inside the live allocation.
            unsafe {
                let cell = TILES.get().add(next as usize);
                (*cell).r#type =
                    (NATIVE_TYPES[((next + 1) & 3) as usize] << 4) | ((*cell).r#type & 15);
            }
        }
        let nest = RUN.with(|run| {
            let mut run = run.borrow_mut();
            let nest = run.reenter && !run.nested;
            run.nested |= nest;
            nest.then_some(run.start)
        });
        if let Some(start) = nest {
            // Both entries must retain the pre-batch canonical cursor until return.
            // SAFETY: Serialized test access to the scheduler's cursor.
            assert_eq!(unsafe { *openttd_rust_tile_loop_cursor() }, start);
            let (settings, services) = ENTRY.get().expect("live entry");
            begin_walk(start);
            // SAFETY: The same live tables as the outer entry.
            unsafe { run(settings, services) };
        }
        expect(following);
    }
    /// An entry's walk begins at tile 0 where its tick visits that tile, else at `start`.
    fn begin_walk(start: u32) {
        let visits_zero = TICK.get().is_multiple_of(u64::from(TILE_UPDATE_FREQUENCY));
        expect(if visits_zero { 0 } else { start });
    }
    /// The walk's next tile is `tile`: it alone holds object 0, the headquarters, and the other
    /// object tiles hold object 1, for which the tile loop draws nothing. A loop that is handed
    /// another object tile makes no visit.
    fn expect(tile: u32) {
        for (tile, index) in [(NEXT.replace(tile), 1), (tile, 0)] {
            if tile < SIZE.get() {
                // SAFETY: A tile inside the live allocation.
                unsafe { (*TILES.get().add(tile as usize)).m2 = index };
            }
        }
    }
    /// `BaseStation::cached_anim_triggers`, which the tile loop of a rail station tile reads once
    /// for the station of the tile: the visit of the walk's next tile. No trigger is set.
    extern "C" fn station_triggers(_: *mut crate::base_station_base::BaseStation) -> u16 {
        // Each handler visits with the kind it handles, so a misdispatched tile changes the hash.
        visit(NEXT.get(), TileType::MP_STATION.to_underlying());
        0
    }
    /// The station resolver table over `shared`, installed until dropped.
    struct StationTriggers(*const crate::newgrf_station::Services);
    impl StationTriggers {
        #[expect(unsafe_code, reason = "exchanges the process-wide table")]
        fn install(shared: &'static crate::services::Services) -> Self {
            let table = Box::leak(Box::new(crate::newgrf_station::Services::trigger_fixture(
                shared,
                station_triggers,
            )));
            // SAFETY: The leaked table; the caller holds the game-state test lock.
            Self(unsafe { crate::newgrf_station::openttd_rust_station_resolver_exchange(table) })
        }
    }
    impl Drop for StationTriggers {
        #[expect(unsafe_code, reason = "restores the process-wide table")]
        fn drop(&mut self) {
            // SAFETY: As `install`; the lock is still held.
            unsafe { crate::newgrf_station::openttd_rust_station_resolver_exchange(self.0) };
        }
    }
    /// `Random`, which the object tile loop draws once for each headquarters tile: the visit of
    /// the walk's next tile, the only one of the headquarters ([`expect`]). The types are past
    /// the empty specs, so each spec is the empty record. A draw of all ones makes no cargo.
    extern "C" fn object_random(_: *mut std::ffi::c_void) -> u32 {
        visit(NEXT.get(), 10);
        u32::MAX
    }

    /// Run one batch from `start` and return the visit hash, count and committed cursor.
    fn batch(log_x: c_uint, log_y: c_uint, tick: u64, start: u32) -> String {
        let size = 1_u32 << (log_x + log_y);
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: TILES.get(),
                extended: EXTENDED.get(),
                count: size,
                assertions: true,
            },
            log_x,
        );
        TICK.set(tick);
        let mut shared = SHARED;
        shared.tick_counter = tick_counter;
        shared.random = object_random;
        // The tiles' station indices, which [`expect`] sets.
        let mut stations = crate::test_kit::TestStations::new();
        for id in [0, 1] {
            stations.add(crate::station_type::StationID::from_base(id), |_| ());
        }
        shared.station_pool = stations.slot();
        shared.map = crate::map_func::fixture::statics();
        let movement = crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        };
        shared.movement = Box::leak(Box::new(movement));
        // The station table holds `&'static` shared services, as the native facade does.
        let shared: &'static crate::services::Services = Box::leak(Box::new(shared));
        let _triggers = StationTriggers::install(shared);
        let mut station = crate::station_lifecycle::Services::TEST_TABLE;
        station.shared = shared;
        let mut objects = OBJECTS;
        objects.shared = shared;
        let live_objects = crate::object_base::fixture::TestObjects::new();
        live_objects.add(|o| o.r#type = crate::object_type::ObjectType::OBJECT_HQ);
        live_objects.add(|o| o.r#type = crate::object_type::ObjectType::OBJECT_TRANSMITTER);
        SIZE.set(size);
        FEEDBACK.set(FEEDBACKS[(log_x + log_y - 2 * MIN_MAP_SIZE_BITS) as usize]);
        let services = Services {
            shared,
            trees: ptr::null(),
            industry: IndustryServices {
                production: ptr::null(),
                construction: ptr::null(),
                lifecycle: ptr::null(),
                tiles: ptr::null(),
                generation: ptr::null(),
            },
            ground: GroundServices {
                clear: ptr::null(),
                rail: ptr::null(),
                road: ptr::null(),
                road_command: ptr::null(),
                tunnel: ptr::null(),
                water: ptr::null(),
                climate: crate::landscape_type::LandscapeType::from_underlying(0),
                editor: false,
                rebuild: false,
            },
            town: ptr::null(),
            station: &raw const station,
            objects: &raw const objects,
        };
        let settings = trees::LoopSettings {
            size_x: 1 << log_x,
            climate: crate::landscape_type::LandscapeType::Temperate,
            extra: trees::ExtraTreePlacement::ETP_NO_SPREAD,
            ambient: false,
            ambient_callback: false,
        };
        ENTRY.set(Some((settings, &raw const services)));
        RUN.with(|run| {
            let mut run = run.borrow_mut();
            (run.hash, run.count, run.nested, run.start) = (0, 0, false, start);
        });
        begin_walk(start);
        if DEFERRED.get().is_some() {
            // Zero log sizes until the accumulator's begin publishes this batch's.
            DEFERRED.set(Some((log_x, log_y)));
            crate::map_func::fixture::set_dimensions(0, 0);
        }
        // SAFETY: Serialized test access to the scheduler's cursor and live tables.
        let cursor = unsafe {
            *openttd_rust_tile_loop_cursor() = start;
            run(settings, &raw const services);
            *openttd_rust_tile_loop_cursor()
        };
        ENTRY.set(None);
        RUN.with(|run| {
            let run = run.borrow();
            format!("{} {} {cursor}", run.hash, run.count)
        })
    }

    /// Raw station tiles store `StationType::Rail` in m6 bits 3..6, as `GetStationType` reads them.
    fn rail_station_tiles(size: u32) -> Vec<ExtendedTileLayout> {
        (0..size)
            .map(|_| ExtendedTileLayout {
                m6: crate::station_type::StationType::Rail.to_underlying() << 3,
                m7: 0,
                m8: 0,
            })
            .collect()
    }

    /// The fixture's map: kinds cycle station, object, object, station; low bits vary by tile.
    fn map_tiles(size: u32) -> Vec<BaseTileLayout> {
        (0..size)
            .map(|tile| BaseTileLayout {
                r#type: (NATIVE_TYPES[(tile % 4) as usize] << 4) | (tile & 15) as u8,
                height: 0,
                m2: 1,
                // `WaterClass::Invalid`: the fixture's objects stand on land.
                m1: 3 << 5,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect()
    }

    /// One map of the fixture's matrix: every tick, start and reentry.
    fn map_cases(log_x: c_uint, log_y: c_uint) -> Vec<(String, String)> {
        let size = 1_u32 << (log_x + log_y);
        let mut tiles = map_tiles(size);
        TILES.set(tiles.as_mut_ptr());
        let extended = rail_station_tiles(size);
        EXTENDED.set(extended.as_ptr());
        let mut cases = Vec::new();
        for tick in [0, 1, 255, 256, u64::MAX] {
            for start in [1, size - 1, 0x5A5] {
                for reenter in [false, true] {
                    RUN.with(|run| run.borrow_mut().reenter = reenter);
                    let inputs = format!(
                        "log_x={log_x} log_y={log_y} tick={tick} start={start} reenter={reenter}"
                    );
                    cases.push((inputs, batch(log_x, log_y, tick, start)));
                }
            }
        }
        TILES.set(ptr::null_mut());
        cases
    }

    /// A tile type read with no storage panics, as `World::byte` does: no game reads an
    /// empty allocation, or a tile off the map under assertions by a reader that does not
    /// report, whether the bare reader or `World::kind` reads it.
    /// On the map, the reader that does not report returns each tile's own type.
    #[test]
    fn tile_type_reader_without_storage_panics() {
        let mut tiles = map_tiles(4096);
        let extended = rail_station_tiles(4096);
        let allocation = TileTypeAllocation {
            base: tiles.as_mut_ptr(),
            extended: extended.as_ptr(),
            count: 4096,
            assertions: true,
        };
        let empty = TileTypeAllocation {
            base: ptr::null(),
            extended: ptr::null(),
            count: 0,
            assertions: true,
        };
        // SAFETY: The test's live allocation; only tiles on it are read.
        let reader = unsafe { crate::map_func::TileTypeAccess::raw(allocation) };
        for tile in 0..4096 {
            assert_eq!(
                reader.read(TileIndex::from_base(tile)).to_underlying(),
                NATIVE_TYPES[(tile % 4) as usize]
            );
        }
        // `World::kind` retries a failed read through the shared table's movement table; a
        // fixture with none has no handler either, and panics the same way.
        let shared = SHARED;
        assert!(shared.movement.is_null());
        for (allocation, tile) in [(allocation, 4096), (allocation, u32::MAX), (empty, 0)] {
            for through_world in [false, true] {
                let read = std::panic::catch_unwind(|| {
                    // SAFETY: As above; an off-map tile or an empty allocation is never read.
                    let types = unsafe { crate::map_func::TileTypeAccess::raw(allocation) };
                    if through_world {
                        crate::map_func::World {
                            types,
                            shared: &shared,
                            dimensions: crate::map_func::Map::from_log_x(6),
                        }
                        .kind(TileIndex::from_base(tile))
                    } else {
                        types.read(TileIndex::from_base(tile))
                    }
                });
                let payload = read.expect_err("no storage to read");
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied());
                assert_eq!(
                    message,
                    Some("live map scalar"),
                    "tile={tile} through_world={through_world}"
                );
            }
        }
    }

    #[test]
    fn tile_loop_matches_original_scheduler() {
        // The cursor is process-wide; the save/load tests hold the same lock.
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let oracle = oracle::parse(ORACLE);
        // SAFETY: Serialized test access to the scheduler's cursor.
        let saved = unsafe { *openttd_rust_tile_loop_cursor() };
        let cases =
            (6..=12).flat_map(|log_x| (6..=12).flat_map(move |log_y| map_cases(log_x, log_y)));
        assert_eq!(oracle::check(&oracle, "loop", cases), 1470);
        // The first callback mutates the next LFSR tile; nested entries mutate the same live
        // allocation.
        let mut tiles: Vec<_> = (0..4096_u32)
            .map(|tile| BaseTileLayout {
                r#type: NATIVE_TYPES[(tile % 4) as usize] << 4,
                height: 0,
                m2: 1,
                // `WaterClass::Invalid`: the fixture's objects stand on land.
                m1: 3 << 5,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        TILES.set(tiles.as_mut_ptr());
        let extended = rail_station_tiles(4096);
        EXTENDED.set(extended.as_ptr());
        RUN.with(|run| {
            let mut run = run.borrow_mut();
            (run.reenter, run.mutate, run.feedback) = (true, true, 0xD8F);
        });
        STEPS.with(|steps| steps.borrow_mut().clear());
        framerate::take();
        framerate::observe(Some(record_framerate));
        // The map's log sizes appear only at the accumulator's begin, so a dimension read
        // before it would index the feedback table with zero sizes.
        DEFERRED.set(Some((0, 0)));
        let output = batch(6, 6, 1, 1);
        DEFERRED.set(None);
        framerate::observe(None);
        RUN.with(|run| *run.borrow_mut() = Run::default());
        // `RunTileLoop`'s accumulator is its first statement, before its reads of the map's
        // log sizes and `TimerGameTick::counter`, and ends with its body, in the nested entry that the
        // first visit makes as in the outer one.
        assert_eq!(
            STEPS.with(|steps| std::mem::take(&mut *steps.borrow_mut())),
            [
                Step::Begin,
                Step::Tick,
                Step::Visits,
                Step::Begin,
                Step::Tick,
                Step::Visits,
                Step::End,
                Step::Visits,
                Step::End
            ]
        );
        TILES.set(ptr::null_mut());
        assert_eq!(
            oracle::check(&oracle, "mutation", [(String::new(), output)]),
            1
        );
        // SAFETY: Same serialized scalar.
        unsafe { *openttd_rust_tile_loop_cursor() = saved };
    }

    thread_local! {
        static FAILED_AT: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
        static STEPS: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    }
    /// The `PFE_GL_LANDSCAPE` accumulator's begin and end, the batch's tick-counter read and
    /// each run of tile visits.
    #[derive(Debug, PartialEq, Eq)]
    enum Step {
        Begin,
        Tick,
        Visits,
        End,
    }
    fn record_framerate(effect: Effect) {
        let step = match effect {
            Effect::AccumulatorBegin(PerformanceElement::PFE_GL_LANDSCAPE) => {
                if let Some((log_x, log_y)) = DEFERRED.get() {
                    crate::map_func::fixture::set_dimensions(log_x, log_y);
                }
                Step::Begin
            }
            Effect::AccumulatorEnd(PerformanceElement::PFE_GL_LANDSCAPE) => Step::End,
            _ => return,
        };
        STEPS.with(|steps| steps.borrow_mut().push(step));
    }
    /// The native assertion service, recording the visit count at each failure.
    extern "C" fn record_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        let visits = RUN.with(|run| run.borrow().count);
        FAILED_AT.with(|failed| failed.borrow_mut().push(visits));
    }

    /// `assert(tile != 0)` fails once per batch, after the cursor is loaded and before the
    /// tile-zero phase or the first LFSR visit; a nonzero cursor passes it.
    #[test]
    fn zero_cursor_fails_the_native_assertion_before_the_first_visit() {
        // A child process keeps this batch off the process-wide cursor the comparison
        // test drives; the shared table's recording assertion observes the failure.
        if crate::services_assert::isolate_test_check(
            "tile_loop::comparison_tests::zero_cursor_fails_the_native_assertion_before_the_first_visit",
            record_failed_check,
        ) {
            return;
        }
        let size = 1 << 12;
        let mut tiles = map_tiles(size);
        TILES.set(tiles.as_mut_ptr());
        let extended = rail_station_tiles(size);
        EXTENDED.set(extended.as_ptr());
        for (tick, start, failures) in [(1, 0, &[0][..]), (256, 0, &[0]), (256, 1, &[])] {
            FAILED_AT.with(|failed| failed.borrow_mut().clear());
            let output = batch(6, 6, tick, start);
            // A zeroed LFSR stays at tile 0 for all 16 visits of a 64x64 batch.
            if start == 0 {
                assert!(output.ends_with(" 16 0"), "{output}");
            }
            assert_eq!(
                FAILED_AT.with(|failed| failed.borrow().clone()),
                failures,
                "tick={tick} start={start}"
            );
        }
        TILES.set(ptr::null_mut());
    }

    /// A loaded cursor past the map, which the original's loader keeps, fails
    /// `GetTileType`'s native assertion in `RunTileLoop`, and the station tile loop's
    /// `GetStationIndex` and `GetStationType` each fail it again, all before the station's
    /// triggers are read; a returning handler reads the padded tile.
    #[test]
    fn cursor_past_the_map_fails_the_tile_type_assertion() {
        if crate::services_assert::isolate_test_check(
            "tile_loop::comparison_tests::cursor_past_the_map_fails_the_tile_type_assertion",
            record_failed_check,
        ) {
            return;
        }
        // Backing arrays twice the map's size: the original reads past `Map::Size()`.
        let mut tiles = map_tiles(2 << 12);
        TILES.set(tiles.as_mut_ptr());
        let extended = rail_station_tiles(2 << 12);
        EXTENDED.set(extended.as_ptr());
        FAILED_AT.with(|failed| failed.borrow_mut().clear());
        // Tile 4100 is a station tile; the LFSR's next tile is back on the map.
        batch(6, 6, 1, 4100);
        assert_eq!(FAILED_AT.with(|failed| failed.borrow().clone()), [0, 0, 0]);
        TILES.set(ptr::null_mut());
    }

    /// `dispatch` passes the batch's `TimerGameTick::counter` to `TileLoop_Trees`: over the
    /// tree tests' tile 2, whose tree is at growth stage 7, a counter of 2304 makes the tile's
    /// cycle 31 and the growth advances; a counter of 0 makes it 22 and nothing is written.
    #[test]
    fn dispatch_passes_the_tick_counter_to_the_tree_loop() {
        use crate::tree_map::{TreeGround, TreeGrowthStage, TreeType};
        use crate::trees::tests as t;
        for (tick, grows) in [(2304, true), (0, false)] {
            let _map = t::install(6, TileType::MP_CLEAR, true);
            t::tree(
                TileIndex::from_base(2),
                TreeType::from_underlying(0),
                1,
                TreeGrowthStage::from_underlying(7),
                TreeGround::TREE_GROUND_GRASS,
            );
            let shared = t::shared();
            let services = Services {
                shared,
                trees: t::services(),
                industry: IndustryServices {
                    production: ptr::null(),
                    construction: ptr::null(),
                    lifecycle: ptr::null(),
                    tiles: ptr::null(),
                    generation: ptr::null(),
                },
                ground: GroundServices {
                    clear: ptr::null(),
                    rail: ptr::null(),
                    road: ptr::null(),
                    road_command: ptr::null(),
                    tunnel: ptr::null(),
                    water: ptr::null(),
                    climate: crate::landscape_type::LandscapeType::from_underlying(0),
                    editor: false,
                    rebuild: false,
                },
                town: ptr::null(),
                station: ptr::null(),
                objects: ptr::null(),
            };
            let settings = t::loop_settings(
                crate::landscape_type::LandscapeType::Temperate,
                trees::ExtraTreePlacement::ETP_NO_SPREAD,
            );
            let world = crate::map_func::World::new(shared);
            let ground = ground::TileLoop::new(&world, 64, &services.ground, settings);
            t::events();
            // SAFETY: The tree tests' tables and map live for the call.
            unsafe {
                dispatch::<false>(TileIndex::from_base(2), settings, tick, &services, &ground);
            }
            if grows {
                assert_eq!(
                    t::events(),
                    [t::Event::Write("add_growth", 2), t::Event::Dirty(2)]
                );
                assert_eq!(
                    t::growth(TileIndex::from_base(2)),
                    TreeGrowthStage::Growing1
                );
            } else {
                assert_eq!(t::events(), []);
                assert_eq!(
                    t::growth(TileIndex::from_base(2)),
                    TreeGrowthStage::from_underlying(7)
                );
            }
        }
    }
}
