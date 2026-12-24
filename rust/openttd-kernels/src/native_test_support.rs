/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native evidence bridges, linked by `openttd_test` and the fixture-only game
//! adapters. Each export hands a native fixture one production Rust function.
//!
//! # Safety
//! Fixtures run serialized. Every pointer, record and table an export receives
//! is live for the call; a `*mut` or `&mut` argument is borrowed exclusively
//! for the call, and a `*const` or `&` table is not mutated during it. An
//! export states its own `# Safety` only where it adds a condition.
#![allow(unsafe_code)]
use crate::base_station_base::BaseStation;
use crate::clear_map::{
    ClearGround, get_clear_counter, get_clear_density, get_fence, get_field_type,
    get_industry_index_of_field, is_clear_ground, is_snow_tile, require_field,
};
use crate::company_type::CompanyID;
use crate::direction_type::DiagDirection;
use crate::follow_track::{CFollowTrackT as State, get_speed_limit};
use crate::genworld::GWAbortProc;
use crate::heightmap::Input as HeightmapInput;
use crate::landscape_generation::{Frame as GenerationFrame, GenerationServices};
use crate::map_func::{MapStorage, TileTypeAccess, World};
use crate::movement::native_test_support::{MapLeafOracle, map_read_probe};
use crate::pbs::Pbs;
use crate::rail_type::RailTypes;
use crate::road_type::RoadBits;
use crate::services::Services;
use crate::station::{get_platform_length, get_platform_length_in_direction};
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::Trackdir;
use crate::transport_type::TransportType;
use crate::tree_map::{
    get_tree_count, get_tree_density, get_tree_ground, get_tree_growth, get_tree_type,
};
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehicleRecord;

/// `Edge::LastUpdate`, compared with the original graph trace.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_linkgraph_last_update(
    edge: *const crate::linkgraph::live::BaseEdge,
) -> i32 {
    unsafe { &*edge }.last_update().base()
}

/// `Edge::Update` on the economy date, with the original trace's inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_linkgraph_edge_update(
    edge: *mut crate::linkgraph::live::BaseEdge,
    capacity: u32,
    usage: u32,
    time: u32,
    modes: u8,
) {
    unsafe { &mut *edge }.update(
        capacity,
        usage,
        time,
        crate::linkgraph_type::EdgeUpdateModes::from_base(modes),
    );
}
/// `Edge::Restrict`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_linkgraph_edge_restrict(
    edge: *mut crate::linkgraph::live::BaseEdge,
) {
    unsafe { &mut *edge }.restrict();
}
/// `Edge::Release`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_linkgraph_edge_release(
    edge: *mut crate::linkgraph::live::BaseEdge,
) {
    unsafe { &mut *edge }.release();
}

/// `CommandCost(message)` into `out` through the production cost writer, for the native
/// observation that the `error` callback receives all 32 bits of a string.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_command_cost_error(
    costs: &crate::services::CommandCostServices,
    out: *mut crate::services::CommandCost,
    message: u32,
) {
    crate::services::Cost(out, costs).error(crate::strings_type::StringID::from_base(message));
}

/// Compare production industry removal arithmetic with native `Money` operators.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_removal_cost(multiplier: u32) -> i64 {
    crate::industry::removal_cost(multiplier)
}

/// `GetTileType` through the shared map descriptor.
/// # Safety
/// `TileTypeAccess::raw`'s contract holds for the call, and `tile` is on the
/// map: the reader does not report, so a tile off the map panics where
/// assertions are on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_shared_tile_type(
    statics: *const MapStorage,
    tile: u32,
) -> u8 {
    unsafe { TileTypeAccess::raw(MapStorage::load(statics).0) }
        .read(TileIndex::from_base(tile))
        .to_underlying()
}

/// Compare the in-place map reads with the typed services and with the native
/// header accessors that `observe` runs, before and after `mutate`.
/// # Safety
/// `statics` is the canonical descriptor after `Map::Allocate`, or a copy of it
/// with assertions off, so `TileTypeAccess::raw`'s contract holds: its base and
/// extended arrays are initialized for its count. `tile` is in range where
/// assertions are off. The allocation and dimensions stay live and unchanged
/// through both `observe` and `mutate` calls: `mutate` preserves them and
/// cannot reset, load or yield.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_map_read_probe(
    statics: *const MapStorage,
    shared: *const Services,
    tile: u32,
    mutate: extern "C" fn(u32),
    observe: extern "C" fn(u32, *mut MapLeafOracle),
) -> u8 {
    let s = unsafe { &*shared };
    let (allocation, dimensions) = unsafe { MapStorage::load(statics) };
    let world = World {
        types: unsafe { TileTypeAccess::raw(allocation) },
        shared: s,
        dimensions,
    };
    let map = &world.types;
    let x = world.dimensions.size_x();
    let y = world.size_y();
    let index = TileIndex::from_base(tile);
    let mut flat = MapLeafOracle::default();
    observe(tile, &raw mut flat);
    if crate::tile_map::is_tile_flat(map, index, x, y) != Some(flat.tile_flat != 0) {
        return u8::from(false);
    }
    match map.read(index) {
        TileType::MP_CLEAR => {
            let mut clear = MapLeafOracle::default();
            observe(tile, &raw mut clear);
            if is_snow_tile(map, index).map(u32::from) != Some(clear.clear_snow)
                || get_clear_density(map, index).map(u32::from) != Some(clear.clear_density)
                || get_clear_counter(map, index).map(u32::from) != Some(clear.clear_counter)
            {
                return u8::from(false);
            }
            if is_clear_ground(map, index, ClearGround::CLEAR_FIELDS) == Some(true) {
                if [
                    (clear.fence_ne, DiagDirection::DIAGDIR_NE),
                    (clear.fence_se, DiagDirection::DIAGDIR_SE),
                    (clear.fence_sw, DiagDirection::DIAGDIR_SW),
                    (clear.fence_nw, DiagDirection::DIAGDIR_NW),
                ]
                .into_iter()
                .any(|(expected, dir)| {
                    require_field(map, index).map(|fields| {
                        get_fence(&fields, dir, || crate::services_assert::not_reached())
                    }) != Some(expected)
                }) || require_field(map, index).map(|fields| get_field_type(&fields))
                    != Some(clear.field_type)
                    || require_field(map, index)
                        .map(|fields| u32::from(get_industry_index_of_field(&fields).base()))
                        != Some(clear.field_industry)
                {
                    return u8::from(false);
                }
            } else if allocation.assertions
                && require_field(map, index)
                    .map(|fields| get_field_type(&fields))
                    .is_some()
            {
                return u8::from(false);
            }
        }
        TileType::MP_TREES => {
            let mut tree = MapLeafOracle::default();
            observe(tile, &raw mut tree);
            if get_tree_ground(map, index).map(|g| u32::from(g.to_underlying()))
                != Some(tree.tree_ground)
                || get_tree_density(map, index).map(u32::from) != Some(tree.tree_density)
                || get_tree_type(map, index).map(|t| u32::from(t.to_underlying()))
                    != Some(tree.tree_type)
                || get_tree_count(map, index).map(u32::from) != Some(tree.tree_count)
                || get_tree_growth(map, index).map(|g| u32::from(g.to_underlying()))
                    != Some(tree.tree_growth)
            {
                return u8::from(false);
            }
        }
        _ => {}
    }
    let kind = map.read(index);
    u8::from(
        (!allocation.assertions
            || kind == TileType::MP_CLEAR
            || is_snow_tile(map, index).is_none())
            && (!allocation.assertions
                || kind == TileType::MP_TREES
                || get_tree_type(map, index).is_none())
            && (!allocation.assertions
                || kind == TileType::MP_WATER
                || crate::water_map::is_coast(map, index).is_none())
            && (allocation.assertions || is_snow_tile(map, index).is_some())
            && map_read_probe(&world, index, mutate, observe),
    )
}

/// Follower fields the native evidence adapters print and compare after each call.
#[repr(C)]
pub struct FollowerOutput {
    pub followed: bool,
    pub old_tile: u32,
    pub new_tile: u32,
    pub tiles_skipped: i32,
    pub new_td_bits: u16,
    pub old_td: u8,
    pub exitdir: u8,
    pub is_tunnel: bool,
    pub is_bridge: bool,
    pub is_station: bool,
    pub err: u8,
}
fn follower_output(state: &State, followed: bool) -> FollowerOutput {
    FollowerOutput {
        followed,
        old_tile: state.old_tile.base(),
        new_tile: state.new_tile.base(),
        tiles_skipped: state.tiles_skipped,
        new_td_bits: state.new_td_bits.to_underlying(),
        old_td: state.old_td.to_underlying(),
        exitdir: state.exitdir.to_underlying(),
        is_tunnel: state.is_tunnel,
        is_bridge: state.is_bridge,
        is_station: state.is_station,
        err: state.err.to_underlying(),
    }
}
/// A boxed production follower, initialised by `Init(const VehicleType *v,
/// RailTypes)` when `from_vehicle`, else by `Init(Owner, RailTypes)`.
/// # Safety
/// `v` is null or a vehicle that stays live while the follower is used;
/// `openttd_test_follower_delete` frees the result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_follower_new(
    mode: u8,
    v: *mut VehicleRecord,
    owner: u8,
    types: u64,
    allow90: bool,
    from_vehicle: bool,
) -> *mut State {
    let mode = TransportType::from_underlying(mode);
    let v = std::ptr::NonNull::new(v).map(VehicleRef);
    let types = RailTypes::from_base(types);
    Box::into_raw(Box::new(if from_vehicle {
        State::vehicle(mode, v, types, allow90)
    } else {
        State::new(mode, v, CompanyID::from_base(owner), types, allow90)
    }))
}
/// Frees a follower from `openttd_test_follower_new`.
/// # Safety
/// `state` came from `openttd_test_follower_new` and is not used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_follower_delete(state: *mut State) {
    drop(unsafe { Box::from_raw(state) });
}
/// `CFollowTrackT::Follow` from `tile` and `td`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_follower_follow(
    s: *const Services,
    state: *mut State,
    tile: u32,
    td: u8,
) -> FollowerOutput {
    let state = unsafe { &mut *state };
    let followed = state.follow(
        unsafe { &*s },
        TileIndex::from_base(tile),
        Trackdir::from_underlying(td),
    );
    follower_output(state, followed)
}
/// The production `MaskReservedTracks` step after a successful follow.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_follower_mask(
    s: *const Services,
    state: *mut State,
) -> FollowerOutput {
    let state = unsafe { &mut *state };
    let masked = state.mask_reserved_tracks(Pbs::acquire(unsafe { &*s }));
    follower_output(state, masked)
}
/// `CFollowTrackT::GetSpeedLimit` on `tile`, with no minimum speed requested.
/// # Safety
/// `v` is null or a live vehicle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_follower_speed(
    s: *const Services,
    mode: u8,
    v: *mut VehicleRecord,
    tile: u32,
) -> i32 {
    get_speed_limit(
        &World::new(unsafe { &*s }),
        TransportType::from_underlying(mode),
        std::ptr::NonNull::new(v).map(VehicleRef),
        TileIndex::from_base(tile),
        None,
    )
}

/// `Station::GetPlatformLength(TileIndex, DiagDirection)` when `directional`,
/// else `Station::GetPlatformLength(TileIndex)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_platform_length(
    s: *const Services,
    station: *mut BaseStation,
    tile: u32,
    dir: u8,
    directional: bool,
) -> u32 {
    let world = World::new(unsafe { &*s });
    let tile = TileIndex::from_base(tile);
    if directional {
        get_platform_length_in_direction(&world, tile, DiagDirection::from_underlying(dir))
    } else {
        get_platform_length(&world, station, tile)
    }
}

/// `GenerateWorldSetAbortCallback`, for fixtures that replace the registered cleanup.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_world_set_abort_callback(callback: Option<GWAbortProc>) {
    crate::genworld::generate_world_set_abort_callback(callback);
}

/// The registered `GenWorldInfo::abortp`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_world_abort_callback() -> Option<GWAbortProc> {
    crate::genworld::abortp()
}

/// `GenerateLandscape`.
/// # Safety
/// As `landscape_generation::generate_landscape`: native abortion during
/// progress returns false, and no native exception or Rust panic unwinds
/// across the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_generate_landscape_abi(
    a: *const GenerationServices,
    frame: *mut GenerationFrame,
    input: *const HeightmapInput,
    mode: u8,
) -> u8 {
    u8::from(unsafe {
        crate::landscape_generation::generate_landscape(
            a,
            frame,
            input,
            crate::genworld::GenWorldMode::from_underlying(mode),
        )
    })
}

/// `LoadHeightmap`, which has no production caller beside `GenerateLandscape`.
/// # Safety
/// As `landscape_generation::load_heightmap`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_load_heightmap_abi(
    a: *const GenerationServices,
    input: *const HeightmapInput,
    dft: u8,
) -> u8 {
    u8::from(unsafe {
        crate::landscape_generation::load_heightmap(
            a,
            input,
            crate::fileio_type::DetailedFileType::from_underlying(dft),
        )
    })
}

/// `FlatEmptyWorld`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_flat_empty_world(
    a: *const GenerationServices,
    tile_height: u8,
) {
    unsafe { crate::landscape_generation::flat_empty_world(a, tile_height) }
}

/// `LoadTownData` coordinate policy, compared with the original native expression.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_town_data_target(
    services: *const crate::town::import::ImportServices,
    rotation: u8,
    x: f32,
    y: f32,
) -> u32 {
    unsafe { &*services }
        .target(
            crate::heightmap::HeightmapRotation::from_underlying(rotation),
            x,
            y,
        )
        .base()
}

/// `IsMapSurroundedByWater`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_map_surrounded_by_water_abi(s: &Services) -> u8 {
    u8::from(crate::landscape::is_map_surrounded_by_water(
        &crate::map_func::World::new(s),
    ))
}

/// `HighestSnowLine`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_snow_line_highest(s: &Services) -> u8 {
    crate::snow_line::highest_snow_line(s)
}

/// `CleanUpRoadBits` over a town's planned road bits.
#[unsafe(no_mangle)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the roads console's static_cast<RoadBits>(bits)"
)]
pub unsafe extern "C" fn openttd_test_clean_up_road_bits(
    shared: *const Services,
    tile: u32,
    bits: u32,
) -> u32 {
    u32::from(
        crate::road::clean_up_road_bits(
            unsafe { &*shared },
            TileIndex::from_base(tile),
            RoadBits::from_underlying(bits as u8),
        )
        .to_underlying(),
    )
}

/// `_station_kdtree.Insert(st->index)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_insert(s: *const Services, st: *mut BaseStation) {
    crate::station::spatial::insert(unsafe { &*s }, st);
}
/// `Station::MoveSign`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_move_sign(
    s: *const Services,
    st: *mut BaseStation,
    tile: u32,
) {
    crate::station::spatial::station_move_sign(unsafe { &*s }, st, TileIndex::from_base(tile));
}
/// `ForAllStationsRadius`, visiting each station through `visit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_radius(
    s: *const Services,
    center: u32,
    distance: u32,
    context: *mut std::ffi::c_void,
    visit: extern "C" fn(*mut std::ffi::c_void, *mut BaseStation),
) {
    crate::station::spatial::for_all_stations_radius(
        unsafe { &*s },
        TileIndex::from_base(center),
        distance,
        |st| {
            visit(context, st);
        },
    );
}
/// `ModifyStationRatingAround`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_rating_around(
    s: *const Services,
    tile: u32,
    owner: u8,
    amount: i32,
    radius: u32,
) {
    crate::station::spatial::modify_station_rating_around(
        unsafe { &*s },
        TileIndex::from_base(tile),
        CompanyID::from_base(owner),
        amount,
        radius,
    );
}
/// `ModifyStationRatingAround`'s per-station update.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_modify_rating(st: *mut BaseStation, amount: i32) {
    unsafe {
        crate::station_service::modify_rating(st, amount);
    }
}
/// Exercise production unload preparation with native fixture callback frames.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_prepare(
    front: VehicleRef,
    world: *const crate::station_service::World,
    loading: *const crate::station_service::Loading,
) {
    // SAFETY: The module's contract: live tables, not mutated during the call.
    let (world, loading) = unsafe { (&*world, &*loading) };
    crate::station_service::prepare_unload(front, world, loading);
}
/// `delete cp`, for the consoles' packets no list holds.
///
/// # Safety
/// `cp` is a live packet of the pool in no list, not read after.
#[expect(
    unsafe_code,
    reason = "the exported symbol, and deletes the console's live packet"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_cargo_packet_delete(
    cp: *mut crate::cargo_storage::CargoPacket,
) {
    // SAFETY: The caller's contract: a live packet of the pool, which no list holds.
    unsafe { crate::cargo_storage::CargoPacket::delete(cp) };
}
/// `new CargoPayment(front)`, for the consoles, which leave the vehicle's link alone.
#[expect(
    unsafe_code,
    reason = "the exported symbol, and borrows the console's shared table"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_cargo_payment_new(
    s: *const Services,
    front: VehicleRef,
) -> *mut crate::cargo_payment::CargoPayment {
    // SAFETY: The module contract: the console's shared table is live for the call.
    crate::cargo_payment::CargoPayment::create(unsafe { &*s }, front)
}
/// `Station::GetPrimaryRoadStop(const RoadVehicle *)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_primary_stop(
    s: *const Services,
    st: *mut BaseStation,
    vehicle: VehicleRef,
) -> *mut crate::roadstop_base::RoadStop {
    crate::road_stop::primary_for_vehicle(unsafe { &*s }, st, vehicle)
}
/// `RoadStop::GetNextRoadStop`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_next_stop(
    s: *const Services,
    stop: *mut crate::roadstop_base::RoadStop,
    vehicle: VehicleRef,
) -> *mut crate::roadstop_base::RoadStop {
    crate::road_stop::next_for_vehicle(unsafe { &*s }, stop, vehicle)
}
/// `GetRailTileArea`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_rail_area(
    s: *const Services,
    st: *mut BaseStation,
    tile: u32,
    area: u8,
) -> crate::tilearea::TileArea {
    crate::newgrf_station::get_rail_tile_area(
        unsafe { &*s },
        st,
        crate::tile_type::TileIndex::from_base(tile),
        crate::newgrf_station::TriggerArea::from_underlying(area),
    )
}

/// The station kd-tree's builds, insertions, removals and searches over
/// fixed ids, compared with the original `Kdtree` template.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_tree_sequence(
    s: *const Services,
    context: *mut std::ffi::c_void,
    visit: extern "C" fn(*mut std::ffi::c_void, u32, u16),
) {
    let s = unsafe { &*s };
    let xy = |id: u16, dim: usize| if dim == 0 { id % 3 } else { id % 5 };
    let split = |keys: &mut [crate::kdtree::SplitKey<u16>]| crate::kdtree::native_split(s, keys);
    let mut tree = crate::kdtree::Kdtree::new();
    let observe = |tree: &crate::kdtree::Kdtree<u16>, phase| {
        tree.contained([0, 0], [10, 10], &xy, |id| visit(context, phase, id));
        tree.contained([1, 1], [2, 4], &xy, |id| visit(context, phase + 100, id));
        if tree.count() != 0 {
            visit(context, phase + 200, tree.nearest([1, 2], &xy));
        }
    };
    tree.build(0..20, &xy, &split);
    observe(&tree, 0);
    let mut first = Vec::new();
    tree.contained([0, 0], [10, 10], &xy, |id| first.push(id));
    for (phase, id) in [(1, first[0]), (2, first[1])] {
        tree.remove(id, &xy, &split);
        observe(&tree, phase);
    }
    for id in 20..40 {
        tree.insert(id, &xy, &split);
        observe(&tree, u32::from(id));
    }
    for (phase, id) in [(40, 20), (41, 30), (42, 39)] {
        tree.remove(id, &xy, &split);
        observe(&tree, phase);
    }
    tree.build([], &xy, &split);
    observe(&tree, 43);
    tree.insert(12, &xy, &split);
    observe(&tree, 44);
}

// Mixed widths force padding; the recursive pointer checks the generated native type.
crate::abi::shared_records! {
    fn abi_record;
    "OpenTTDAbiRecordFixture" ["record_test"] => pub struct AbiRecordFixture {
        pub tag: u8,
        pub value: crate::tile_type::TileIndex,
        pub count: usize,
        pub data: *mut u8,
        pub next: *const AbiRecordFixture,
    }
}

/// Nested `CommandCost` results on the stack stay distinct, and each is
/// destroyed on return.
/// # Safety
/// The supplied table constructs and destroys native objects in the advertised storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_command_stack_probe(
    s: &crate::services::CommandCostServices,
) -> u8 {
    u8::from(unsafe {
        /* SAFETY: synchronous costs never escape or outlive this call. */
        crate::command::with_cost(s, |outer| {
            crate::command::with_cost(s, |inner| {
                outer.zero();
                inner.zero();
                outer.0 != inner.0 && outer.succeeded() && inner.succeeded()
            })
        })
    })
}

/// Observe GRF text bytes and language state, which saves do not contain.
/// # Safety
/// The visitor is synchronous and may read, but cannot mutate, the text table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_text_dump(
    context: *const std::ffi::c_void,
    visitor: unsafe extern "C" fn(
        *const std::ffi::c_void,
        u32,
        u32,
        u8,
        u32,
        u32,
        crate::services::ByteSpan,
    ),
) -> u8 {
    unsafe { crate::newgrf_text::visit(context, visitor) }
}

/// Exercise the aircraft controller over native fixture handles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_aircraft_event(
    leaves: *const crate::aircraft::Leaves,
    id: crate::aircraft::Vehicle,
    pass: bool,
) -> u8 {
    u8::from(unsafe { crate::aircraft::event(leaves, id, pass) })
}

/// Exercise native record returns and enum arguments.
/// # Safety
/// The table returns only ABI marker values, never dereferenced handles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_ground_abi_calls(
    calls: *const crate::ground::ABICalls,
) -> u8 {
    unsafe { crate::ground::abi_calls(calls) }
}

/// Exercise production object generation through native fixture storage, with the
/// fixture's progress calls in `world` and no world frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_object_generate(
    s: *const crate::objects::ObjectServices,
    world: &crate::genworld::WorldServices,
    out: *mut crate::services::CommandCost,
    tmp: *mut crate::services::CommandCost,
    aux: *mut crate::services::CommandCost,
) -> u8 {
    let world = crate::genworld::GenWorld {
        s: world,
        frame: std::ptr::null_mut(),
    };
    u8::from(unsafe { crate::objects::generate_objects(s, &world, out, tmp, aux) })
}

/// Exercise production tree generation with native fixture callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_trees_generate(
    services: *const crate::trees::TreeServices,
    shared: *const Services,
) -> u8 {
    u8::from(unsafe { crate::trees::generate(services, shared) })
}

/// `_local_wait_queue` for the commands console, which inspects it in place.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_network_wait_queue() -> *const crate::network_command::CommandQueue {
    crate::network_command::wait_queue()
}

/// `_local_wait_queue.clear()` through the queue's own clear.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_network_wait_queue_clear() {
    crate::network_command::clear_wait_queue();
}

/// A deep copy of an engine's bindings, which no pool owns.
/// # Safety
/// The fixture owns the result, and `openttd_test_engine_bindings_drop` frees it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_bindings_clone(
    source: &crate::engine::bindings::Bindings,
) -> *mut crate::engine::bindings::Bindings {
    Box::into_raw(Box::new(source.clone()))
}
/// Frees a copy from `openttd_test_engine_bindings_clone`.
/// # Safety
/// `snapshot` is freed once, after every view of it has ended.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_bindings_drop(
    snapshot: *mut crate::engine::bindings::Bindings,
) {
    drop(unsafe { Box::from_raw(snapshot) });
}
/// Empties an engine's cargo sprite groups.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_sprites_clear(
    destination: &mut crate::industrytype::NativeVec<crate::engine::bindings::CargoBinding>,
) {
    *destination = crate::industrytype::NativeVec::new();
}
/// Empties an engine's wagon overrides.
/// # Safety
/// No view of the overrides' engine lists outlives the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_overrides_clear(
    destination: &mut crate::industrytype::NativeVec<crate::engine::bindings::WagonOverride>,
) {
    *destination = crate::industrytype::NativeVec::new();
}
/// Replaces a vector of plain elements of `size` bytes aligned to `align`, such as an engine's
/// badges, a fixture file's labels or a sprite group's groups, adjusts or ranges, with `count`
/// elements from `items`.
/// # Safety
/// `destination` is a `RustVector` of such elements, which have no destructor, and `items` is
/// readable for `count` of them and may alias `destination`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_vector_assign(
    destination: *mut crate::industrytype::NativeVec<u8>,
    items: *const u8,
    count: usize,
    size: usize,
    align: usize,
) {
    // SAFETY: The caller's contract; every `NativeVec` has the same header whatever its
    // element, and the element layout is the caller's.
    unsafe {
        crate::industrytype::NativeVec::assign_bytes(destination, items, count, size, align);
    }
}
/// `new T()` of the group kind `kind`: a group with the original's default members, in the
/// sprite-group pool. The caller sets a constructor's arguments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_new(
    shared: &Services,
    kind: crate::newgrf_spritegroup::SpriteGroupKind,
) -> *mut crate::newgrf_spritegroup::SpriteGroup {
    use crate::newgrf_spritegroup::{
        CallbackResultSpriteGroup, DeterministicSpriteGroup, IndustryProductionSpriteGroup,
        RandomizedSpriteGroup, RealSpriteGroup, ResultSpriteGroup, SpriteGroupKind,
        TileLayoutSpriteGroup, allocate_group,
    };
    // SAFETY: Fixtures run serialized.
    unsafe {
        match kind {
            SpriteGroupKind::REAL => allocate_group(shared, RealSpriteGroup::new).cast(),
            SpriteGroupKind::DETERMINISTIC => {
                allocate_group(shared, DeterministicSpriteGroup::new).cast()
            }
            SpriteGroupKind::RANDOMIZED => {
                allocate_group(shared, RandomizedSpriteGroup::new).cast()
            }
            SpriteGroupKind::CALLBACK => {
                allocate_group(shared, |base| CallbackResultSpriteGroup { base, result: 0 }).cast()
            }
            SpriteGroupKind::RESULT => allocate_group(shared, |base| ResultSpriteGroup {
                base,
                num_sprites: 0,
                sprite: 0,
            })
            .cast(),
            SpriteGroupKind::LAYOUT => allocate_group(shared, TileLayoutSpriteGroup::new).cast(),
            SpriteGroupKind::PRODUCTION => {
                allocate_group(shared, IndustryProductionSpriteGroup::new).cast()
            }
            _ => crate::services_assert::not_reached(),
        }
    }
}
/// `delete group` of a group of the sprite-group pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_delete(
    group: *mut crate::newgrf_spritegroup::SpriteGroup,
) {
    // SAFETY: The fixture's live pooled group, not read after.
    unsafe { crate::newgrf_spritegroup::destroy_group(group) };
}
/// The destructor of an unpooled group's members (a fixture's stack group): its vectors or its
/// layout, freed in place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_drop(
    group: *mut crate::newgrf_spritegroup::SpriteGroup,
) {
    // SAFETY: The fixture's live unpooled group, not read after.
    unsafe { crate::newgrf_spritegroup::drop_group_in_place(group) };
}
/// `SpriteGroup::CanAllocateItem(n)`, which grants the next `n` allocations' assertion credit.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_sprite_group_can_allocate(n: usize) -> u8 {
    u8::from(crate::newgrf_spritegroup::can_allocate_item(n))
}
/// The sprite-group pool's descriptor, for the fixtures' pool reads.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_sprite_group_pool() -> *const crate::pool::PoolDescriptor {
    crate::newgrf_spritegroup::pool_descriptor()
}
/// `e->grf_prop.SetSpriteGroup(cargo, group)` of the live engine record `engine`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_engine_sprite(
    engine: *const crate::engine::Lifecycle,
    cargo: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    crate::vehicle::EngineRef::of(engine)
        .grf_prop()
        .set_sprite_group(crate::cargo_type::CargoType::from_base(cargo), group);
}
/// `SetWagonOverrideSprites` of the live engine record `engine`.
/// # Safety
/// `ids` is readable for `count` ids.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_override(
    engine: *const crate::engine::Lifecycle,
    cargo: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
    ids: *const crate::engine_type::EngineID,
    count: usize,
) {
    let ids = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(ids, count) }
    };
    crate::engine::bindings::set_wagon_override_sprites(
        crate::vehicle::EngineRef::of(engine),
        crate::cargo_type::CargoType::from_base(cargo),
        group,
        ids,
    );
}

/// `HouseSpec::Specs().resize(count)` for a fixture: new slots are `HouseSpec{}`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_house_specs_resize(count: usize) {
    // SAFETY: Fixtures run serialized; no view of the vector outlives the call.
    unsafe { crate::house::house_specs() }.resize(count, crate::house::HouseSpec::EMPTY);
}
/// `*target = *source` of two house specs for a fixture: a deep copy, badges included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_house_spec_copy(
    target: *mut crate::house::HouseSpec,
    source: *const crate::house::HouseSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// The candidate-only aircraft fixtures' airport: slot 0 enabled, not overridden and with `fsm`
/// as its state machine, and a process-lifetime dummy spec with the same state machine, which
/// the export returns for the fixture's airport table.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_airport_spec_fsm(
    fsm: *const std::ffi::c_void,
) -> *const crate::newgrf_airport::AirportSpec {
    use crate::newgrf_airport::AirportSpec;
    let slot = AirportSpec::get_without_override(0);
    // SAFETY: The module's contract: fixtures run serialized; a slot of the static array.
    unsafe {
        (*slot).fsm = fsm;
        (*slot).enabled = true;
        (*slot).grf_prop.override_id =
            u16::from(crate::airport::AirportTypes::AT_INVALID.to_underlying());
    }
    Box::leak(Box::new(AirportSpec {
        fsm,
        ..AirportSpec::DEFAULT
    }))
}
/// `*target = *source` of two airport specs for a fixture: a deep copy, layouts and badges
/// included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_spec_copy(
    target: *mut crate::newgrf_airport::AirportSpec,
    source: *const crate::newgrf_airport::AirportSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// The destruction of a fixture's own `AirportSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_spec_drop(
    spec: *mut crate::newgrf_airport::AirportSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `*target = *source` of two airport tile specs for a fixture: a deep copy, badges included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_tile_spec_copy(
    target: *mut crate::newgrf_airport::AirportTileSpec,
    source: *const crate::newgrf_airport::AirportTileSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// The destruction of a fixture's own `AirportTileSpec`, which frees its badges.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_tile_spec_drop(
    spec: *mut crate::newgrf_airport::AirportTileSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// Frees a fixture's `GRFFile`: deletes its specs through `shared`, then frees its vectors.
/// The record's storage stays the caller's.
/// # Safety
/// `file` is a live record that started zeroed or as [`crate::newgrf::GRFFile::new`], and is
/// not used after the call but to release its storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_file_drop(
    shared: &Services,
    file: *mut crate::newgrf::GRFFile,
) {
    // SAFETY: The caller's contract.
    let handle = unsafe { crate::newgrf::GRFFileRef::of(shared, file) };
    handle.stations_clear();
    handle.housespec_clear();
    handle.objectspec_clear();
    handle.airportspec_clear();
    handle.airtspec_clear();
    handle.roadstops_clear();
    // SAFETY: The caller's contract; no handle outlives the clears above.
    unsafe { std::ptr::drop_in_place(file) };
}

/// A `GRFTextWrapper`'s shared list, or null without one: what the original's
/// `std::shared_ptr<GRFTextList>::get()` gives a fixture that lists every text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_text_wrapper_list(
    text: *const crate::newgrf_text_type::GRFTextWrapper,
) -> *const crate::newgrf_text_type::GRFTextList {
    // SAFETY: The module's contract: the wrapper is live for the call.
    unsafe { &*text }.list().cast_const()
}

/// `new Town(tile)`, for the consoles and Catch2 tests.
#[expect(
    unsafe_code,
    reason = "the export and the process-lifetime shared table"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_town_new(
    shared: *const crate::services::Services,
    tile: u32,
) -> *mut crate::town::Town {
    let pool = &crate::town::TOWN_POOL;
    let fits = pool.can_allocate(1);
    crate::services_assert::native_assert!(fits);
    // SAFETY: The module's contract: the process-lifetime shared table.
    pool.allocate(unsafe { &*shared }, |index| {
        crate::town::Town::new(index, TileIndex::from_base(tile))
    })
}

/// `t->GetOrCreateCargoSupplied(cargo)`, for the consoles and Catch2 tests.
#[expect(unsafe_code, reason = "the export and the fixture's live town")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_town_supplied_entry(
    t: *mut crate::town::Town,
    cargo: u8,
) -> *mut crate::town::SuppliedCargo {
    // SAFETY: The module's contract: the fixture's live town.
    unsafe { crate::town::supplied_entry(t, crate::cargo_type::CargoType::from_base(cargo)) }
}

/// `*spec = StationSpec()` for a fixture's own storage, which holds no spec yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_spec_default(
    spec: *mut crate::newgrf_station::StationSpec,
) {
    // SAFETY: The module's contract: the fixture's storage holds no live spec.
    unsafe { spec.write(crate::newgrf_station::StationSpec::DEFAULT) };
}
/// The destruction of a fixture's own `StationSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_spec_drop(
    spec: *mut crate::newgrf_station::StationSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `*spec = RoadStopSpec{}` for a fixture's own storage, which holds no spec yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_road_stop_spec_default(
    spec: *mut crate::newgrf_roadstop::RoadStopSpec,
) {
    // SAFETY: The module's contract: the fixture's storage holds no live spec.
    unsafe { spec.write(crate::newgrf_roadstop::RoadStopSpec::DEFAULT) };
}
/// The destruction of a fixture's own `RoadStopSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_road_stop_spec_drop(
    spec: *mut crate::newgrf_roadstop::RoadStopSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `grf_prop.SetSpriteGroup(cargo, group)` of a station or road-stop spec's props.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_grf_props_sprite(
    props: *mut crate::engine::bindings::GrfProps,
    cargo: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    crate::engine::bindings::GrfPropsRef(props)
        .set_sprite_group(crate::cargo_type::CargoType::from_base(cargo), group);
}
/// `new Industry(tile)`, in the production pool's lowest free slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_new(
    shared: *const Services,
    tile: u32,
) -> *mut crate::industry::Industry {
    let pool = &crate::industry::INDUSTRY_POOL;
    let fits = pool.can_allocate(1);
    crate::services_assert::native_assert!(fits);
    // SAFETY: The module's contract: the live shared table.
    pool.allocate(unsafe { &*shared }, |index| {
        crate::industry::Industry::new(index, TileIndex::from_base(tile))
    })
}
/// `new (IndustryID(index)) Industry(tile)`, in the free slot `index` of the production pool.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_new_at(
    index: u16,
    tile: u32,
) -> *mut crate::industry::Industry {
    crate::industry::INDUSTRY_POOL
        .allocate_at(
            crate::industry_type::IndustryID::from_base(index),
            |index| crate::industry::Industry::new(index, TileIndex::from_base(tile)),
        )
        .expect("a free slot")
}
/// `Industry{}` with no index, for a fixture's own storage, which holds no industry yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_default(industry: *mut crate::industry::Industry) {
    let index = crate::industry_type::IndustryID::Invalid;
    // SAFETY: The module's contract: the fixture's storage holds no live industry.
    unsafe {
        industry.write(crate::industry::Industry::new(
            index,
            TileIndex::INVALID_TILE,
        ));
    };
}
/// The destruction of a fixture's own industry, outside the pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_drop(industry: *mut crate::industry::Industry) {
    // SAFETY: The module's contract: the fixture's own live industry, dropped once.
    unsafe { std::ptr::drop_in_place(industry) };
}
/// `i->produced.emplace_back().cargo = cargo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_add_produced(
    industry: *mut crate::industry::Industry,
    cargo: u8,
) {
    let slot = crate::industry::ProducedCargo::new(crate::cargo_type::CargoType::from_base(cargo));
    // SAFETY: The module's contract: the fixture's live industry.
    unsafe { (*industry).produced.push(slot) };
}
/// `Industry::industries[type].insert(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_register(kind: u8, id: u16) {
    crate::industry::industry_registry_insert(
        crate::industry_type::IndustryType::from_base(kind),
        crate::industry_type::IndustryID::from_base(id),
    );
}
/// `Industry::industries[type].erase(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_unregister(kind: u8, id: u16) {
    crate::industry::industry_registry_erase(
        crate::industry_type::IndustryType::from_base(kind),
        crate::industry_type::IndustryID::from_base(id),
    );
}
/// `&_economy.industry_daily_change_counter`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_daily_counter() -> *mut u32 {
    crate::industry::daily_counter()
}
/// `&_industry_builder.wanted_inds`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_wanted_inds() -> *mut u32 {
    crate::industry::wanted_inds()
}
/// `new Subsidy(cargo_type, src, dst, remaining)`, in the production pool's lowest free slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_subsidy_new(
    shared: *const Services,
    cargo: u8,
    src: crate::source_type::Source,
    dst: crate::source_type::Source,
    remaining: u16,
) -> *mut crate::subsidy_base::Subsidy {
    let pool = &crate::subsidy_base::SUBSIDY_POOL;
    let fits = pool.can_allocate(1);
    crate::services_assert::native_assert!(fits);
    // SAFETY: The module's contract: the live shared table.
    pool.allocate(unsafe { &*shared }, |index| crate::subsidy_base::Subsidy {
        cargo_type: crate::cargo_type::CargoType::from_base(cargo),
        remaining,
        src,
        dst,
        ..crate::subsidy_base::Subsidy::new(index)
    })
}
/// `RunTileLoop` over a fixture's own tables.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_tile_loop(input: *const crate::landscape_generation::Loop) {
    // SAFETY: The module's contract: live tables, and the serialized cursor.
    unsafe { crate::tile_loop::run((*input).settings, (*input).services) };
}
/// `OnTick_Station` over a fixture's own tables.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_tick(
    services: *const crate::station_service::World,
    links: *const crate::station_service::Links,
    visits: *const crate::vehicle::visits::Services,
) {
    // SAFETY: The module's contract: live tables.
    unsafe { crate::station_service::on_tick_station(&*services, &*links, &*visits) };
}
