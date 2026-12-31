/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_station.h` and `newgrf_station.cpp`: functions for dealing with station classes and
//! custom stations, without the spec association, which is `station_association.rs`. Submodule
//! `draw` has the drawing functions.
//!
//! # The resolver
//!
//! [`StationScopeResolver`] is the original's scope as one record that both languages use in
//! place: a Rust caller builds it inside its own [`StationResolverObject`], and the C++
//! `StationScopeResolver` embeds it for the debug window and the fixtures that still build the
//! C++ object. The scope's functions take the record on either path; the town scope is built on
//! first use, in the Rust object's own member or in the C++ object's `std::optional`.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex, and the station table is in place from game start.
//! A scope's station is null or a live `BaseStation`, and its spec is live: specs live while
//! their `GRFFile` does, which outlives every game. A scope's record is live for its object's
//! evaluation, which may reenter a scope function with the same record, so the record is read
//! and written through its pointer, field by field, and no Rust reference to it lives across a
//! call.
use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::{gb, has_bit, sb, set_bit};
use crate::bridge_type::BridgeableTileInfo;
use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::{CargoType, CargoTypes, is_valid_cargo_type};
use crate::company_func::current_company;
use crate::debug::debug;
use crate::direction_type::{Axis, DiagDirection, Direction};
use crate::engine::bindings::GrfProps;
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::math::clamp;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_animation_type::StationAnimationInfo;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, StationCallbackMask, StationCallbackMasks,
};
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_commons::{
    CargoGRFFileProps, NewGRFSpriteLayout, convert_8bit_boolean_callback,
    get_error_message_from_location_callback_result, get_nearby_tile,
};
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::{
    RandomTriggersBase, RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods,
    ResolverScopes, ScopeClass, ScopeData, ScopeResolver, SpecializedResolverObject, SpriteGroup,
    VarSpriteGroupScope, result_num_sprites, result_sprite,
};
use crate::picker_gui::class_index_of;
use crate::random_func;
use crate::raw_field::read_field;
use crate::services::{CommandCost, Cost, Services as Shared};
use crate::services_assert::{native_assert, shared};
use crate::slope_type::{Corner, Slope};
use crate::sprites::SPR_RAIL_PLATFORM_Y_FRONT;
use crate::station_base::{Airport, GoodsEntry, get_primary_road_stop};
use crate::strings_type::StringID;
use crate::viewport::mark_tile_dirty_by_tile;

use crate::station_type::{
    RoadStopType, StationAnimationTrigger, StationRandomTrigger, StationRandomTriggers,
};
use crate::table::strings::{
    STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION, STR_STATION_CLASS_DFLT, STR_STATION_CLASS_WAYP,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_common::calendar_date;
use crate::town::Town;
use crate::town::resolver::{NativeTownHolder, TownHolder, TownScope};
use std::{ffi::c_void, ptr};

pub(crate) mod draw;

/// Maximum number of parts per station.
pub(crate) const NUM_STATIONSSPECS_PER_STATION: usize = 255;

/// `TriggerArea`: the area a station trigger covers.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TriggerArea(u8);
crate::enum_type::impl_underlying!(TriggerArea, u8; #[cfg(feature = "native-test-support")] from_underlying);
impl TriggerArea {
    /// The trigger tile.
    pub(crate) const TA_TILE: Self = Self(0);
    /// The trigger tile's platform.
    pub(crate) const TA_PLATFORM: Self = Self(1);
    /// The whole station.
    pub(crate) const TA_WHOLE: Self = Self(2);
}

/// `GetRailTileArea`: get the tile area of a rail station with trigger area type. `st` is the
/// rail station or rail waypoint, `tile` the origin tile and `ta` the trigger area type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "TileArea(start, w, h) keeps the original's implicit uint to uint16_t conversion"
)]
pub(crate) fn get_rail_tile_area(
    shared: &Shared,
    st: *const BaseStation,
    tile: TileIndex,
    ta: TriggerArea,
) -> TileArea {
    match ta {
        TriggerArea::TA_TILE => TileArea::new(tile, 1, 1),

        TriggerArea::TA_PLATFORM => {
            let world = World::new(shared);
            let axis = world.get_rail_station_axis(tile);
            let delta = world.dimensions.offs_by_axis(axis);

            let mut end = tile;
            while world.is_rail_station_tile(end + delta)
                && world.is_compatible_train_station_tile(end + delta, tile)
            {
                /* Nothing */
                end += delta;
            }
            let mut start = tile;
            while world.is_rail_station_tile(start - delta)
                && world.is_compatible_train_station_tile(start - delta, tile)
            {
                /* Nothing */
                start = start - delta;
            }

            let map = world.dimensions;
            TileArea::new(
                start,
                map.tile_x(end)
                    .wrapping_sub(map.tile_x(start))
                    .wrapping_add(1) as u16,
                map.tile_y(end)
                    .wrapping_sub(map.tile_y(start))
                    .wrapping_add(1) as u16,
            )
        }

        // `st->GetTileArea(Station::IsExpected(st) ? StationType::Rail : StationType::RailWaypoint)`.
        TriggerArea::TA_WHOLE => base_station_base::train_station(st),

        _ => crate::services_assert::not_reached(),
    }
}

/// `GetPlatformInfo`: evaluate a tile's position within a station, and return the result in a
/// bit-stuffed format.
/// If not centered: `.TNLcCpP`, if centered: `.TNL..CP`
/// - T = Tile layout number (`GetStationGfx`)
/// - N = Number of platforms
/// - L = Length of platforms
/// - C = Current platform number from start, c = from end
/// - P = Position along platform from start, p = from end
///
/// If centered, C/P start from the centre and c/p are not available.
#[expect(
    clippy::cast_sign_loss,
    reason = "SB(retval, ...) stores the original's int values into uint32_t bits"
)]
pub(crate) fn get_platform_info(
    axis: Axis,
    tile: u8,
    mut platforms: i32,
    mut length: i32,
    mut x: i32,
    mut y: i32,
    centred: bool,
) -> u32 {
    let mut retval = 0;

    if axis == Axis::AXIS_X {
        std::mem::swap(&mut platforms, &mut length);
        std::mem::swap(&mut x, &mut y);
    }

    if centred {
        x = x.wrapping_sub(platforms / 2);
        y = y.wrapping_sub(length / 2);
        x = clamp(x, -8, 7);
        y = clamp(y, -8, 7);
        sb(&mut retval, 0, 4, (y & 0xF) as u32);
        sb(&mut retval, 4, 4, (x & 0xF) as u32);
    } else {
        sb(&mut retval, 0, 4, 15.min(y) as u32);
        sb(
            &mut retval,
            4,
            4,
            15.min(length.wrapping_sub(y).wrapping_sub(1)) as u32,
        );
        sb(&mut retval, 8, 4, 15.min(x) as u32);
        sb(
            &mut retval,
            12,
            4,
            15.min(platforms.wrapping_sub(x).wrapping_sub(1)) as u32,
        );
    }
    sb(&mut retval, 16, 4, 15.min(length) as u32);
    sb(&mut retval, 20, 4, 15.min(platforms) as u32);
    sb(&mut retval, 24, 8, u32::from(tile));

    retval
}

/// `FindRailStationEnd`: find the end of a railway station, from the `tile`, in the direction
/// of `delta`. `check_type` stops when the custom station type changes, `check_axis` when the
/// station direction changes. Returns the found end of the railway station.
fn find_rail_station_end(
    world: &World<'_>,
    mut tile: TileIndex,
    delta: crate::map_type::TileIndexDiff,
    check_type: bool,
    check_axis: bool,
) -> TileIndex {
    let mut orig_type = 0;
    let mut orig_axis = Axis::AXIS_X;
    let sid = world.get_station_index(tile);

    if check_type {
        orig_type = world.get_custom_station_spec_index(tile);
    }
    if check_axis {
        orig_axis = world.get_rail_station_axis(tile);
    }

    loop {
        let new_tile = world.dimensions.tile_add(tile, delta);

        if !world.is_tile_type(new_tile, TileType::MP_STATION)
            || world.get_station_index(new_tile) != sid
        {
            break;
        }
        if !world.has_station_rail(new_tile) {
            break;
        }
        if check_type && world.get_custom_station_spec_index(new_tile) != orig_type {
            break;
        }
        if check_axis && world.get_rail_station_axis(new_tile) != orig_axis {
            break;
        }

        tile = new_tile;
    }
    tile
}

/// `GetPlatformInfoHelper`.
#[expect(
    clippy::cast_possible_wrap,
    reason = "int tx = TileX(tile) keeps the original's implicit uint to int conversions"
)]
fn get_platform_info_helper(
    world: &World<'_>,
    tile: TileIndex,
    check_type: bool,
    check_axis: bool,
    centred: bool,
) -> u32 {
    let map = world.dimensions;
    let end = |x, y| find_rail_station_end(world, tile, map.diff(x, y), check_type, check_axis);
    let mut tx = map.tile_x(tile) as i32;
    let mut ty = map.tile_y(tile) as i32;
    let sx = map.tile_x(end(-1, 0)) as i32;
    let sy = map.tile_y(end(0, -1)) as i32;
    let mut ex = (map.tile_x(end(1, 0)) as i32).wrapping_add(1);
    let mut ey = (map.tile_y(end(0, 1)) as i32).wrapping_add(1);

    tx = tx.wrapping_sub(sx);
    ex = ex.wrapping_sub(sx);
    ty = ty.wrapping_sub(sy);
    ey = ey.wrapping_sub(sy);

    get_platform_info(
        world.get_rail_station_axis(tile),
        world.get_station_gfx(tile).base(),
        ex,
        ey,
        tx,
        ty,
        centred,
    )
}

/// `GetRailContinuationInfo`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SetBit(res, i + 8) keeps the original's uint loop index as the bit position"
)]
fn get_rail_continuation_info(world: &World<'_>, tile: TileIndex) -> u32 {
    use crate::direction_type::{DiagDirection as DD, Direction as D};
    /* Tile offsets and exit dirs for X axis */
    const X_DIR: [Direction; 8] = [
        D::DIR_SW,
        D::DIR_NE,
        D::DIR_SE,
        D::DIR_NW,
        D::DIR_S,
        D::DIR_E,
        D::DIR_W,
        D::DIR_N,
    ];
    const X_EXITS: [DiagDirection; 8] = [
        DD::DIAGDIR_SW,
        DD::DIAGDIR_NE,
        DD::DIAGDIR_SE,
        DD::DIAGDIR_NW,
        DD::DIAGDIR_SW,
        DD::DIAGDIR_NE,
        DD::DIAGDIR_SW,
        DD::DIAGDIR_NE,
    ];

    /* Tile offsets and exit dirs for Y axis */
    const Y_DIR: [Direction; 8] = [
        D::DIR_SE,
        D::DIR_NW,
        D::DIR_SW,
        D::DIR_NE,
        D::DIR_S,
        D::DIR_W,
        D::DIR_E,
        D::DIR_N,
    ];
    const Y_EXITS: [DiagDirection; 8] = [
        DD::DIAGDIR_SE,
        DD::DIAGDIR_NW,
        DD::DIAGDIR_SW,
        DD::DIAGDIR_NE,
        DD::DIAGDIR_SE,
        DD::DIAGDIR_NW,
        DD::DIAGDIR_SE,
        DD::DIAGDIR_NW,
    ];

    let axis = world.get_rail_station_axis(tile);

    /* Choose appropriate lookup table to use */
    let dir = if axis == Axis::AXIS_X { X_DIR } else { Y_DIR };
    let diagdir = if axis == Axis::AXIS_X {
        X_EXITS
    } else {
        Y_EXITS
    };

    let mut res = 0;

    for i in 0..X_DIR.len() {
        let neighbour_tile = tile + world.dimensions.tile_offs_by_dir(dir[i]);
        let trackbits = crate::track_func::track_status_to_track_bits(
            crate::movement::table(world.shared).get_tile_track_status_in_world(
                world,
                neighbour_tile,
                crate::transport_type::TransportType::TRANSPORT_RAIL,
                0,
                DiagDirection::INVALID_DIAGDIR,
            ),
        );
        if trackbits != crate::track_type::TrackBits::TRACK_BIT_NONE {
            /* If there is any track on the tile, set the bit in the second byte */
            set_bit(&mut res, (i + 8) as u8);

            /* With tunnels and bridges the tile has tracks, but they are not necessarily connected
             * with the next tile because the ramp is not going in the right direction. */
            if world.is_tile_type(neighbour_tile, TileType::MP_TUNNELBRIDGE)
                && world.get_tunnel_bridge_direction(neighbour_tile) != diagdir[i]
            {
                continue;
            }

            /* If any track reaches our exit direction, set the bit in the lower byte */
            if (trackbits & crate::track_func::diagdir_reaches_tracks(diagdir[i]))
                != crate::track_type::TrackBits::TRACK_BIT_NONE
            {
                set_bit(&mut res, i as u8);
            }
        }
    }

    res
}

crate::abi::shared_records! {
    fn abi_record;
    /// A `std::optional<uint32_t>` of the station variable cache.
    #[derive(Clone, Copy)]
    "OpenTTDStationCachedVariable" ["station_resolver"] => pub struct CachedVariable {
        /// `has_value()`.
        pub has_value: bool,
        /// The value, where `has_value`.
        pub value: u32,
    }
    /// `StationScopeResolver::Cache`: station variable cache. This caches 'expensive' station
    /// variable lookups which iterate over several tiles that may be called multiple times per
    /// `Resolve()`.
    #[derive(Clone, Copy)]
    "OpenTTDStationScopeCache" ["station_resolver"] => pub struct Cache {
        pub v40: CachedVariable,
        pub v41: CachedVariable,
        pub v45: CachedVariable,
        pub v46: CachedVariable,
        pub v47: CachedVariable,
        pub v49: CachedVariable,
    }
    /// `StationScopeResolver`: scope resolver for stations. The C++ `StationScopeResolver`
    /// embeds it.
    #[derive(Clone, Copy)]
    "OpenTTDStationScopeResolver" ["station_resolver"] => pub struct StationScopeResolver {
        /// %Tile of the station.
        pub tile: TileIndex => "TileIndex",
        /// Instance of the station.
        pub st: *mut BaseStation => "OpenTTDBaseStation *",
        /// Station (type) specification.
        pub statspec: *const StationSpec => "const StationSpec *",
        /// Type of cargo of the station.
        pub cargo_type: CargoType => "CargoType",
        /// Station axis, used only for the slope check callback.
        pub axis: Axis => "Axis",
        /// Station variable cache.
        pub cache: Cache,
    }
    /// One entry of `StationSpec::layouts`, the original's
    /// `std::pair<const uint16_t, std::vector<uint8_t>>`: a custom platform layout and its key.
    "OpenTTDStationLayout" ["station_spec"] => pub struct StationLayout {
        /// The key: platforms and length combined (`GetStationLayoutKey`).
        pub first: u16,
        /// The layout's tiles.
        pub second: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `StationSpec`: station specification. The members of its `NewGRFSpecBase` base come
    /// first.
    "StationSpec" ["station_spec"] => pub struct StationSpec {
        /// Class index of this spec, invalid until class is allocated.
        pub class_index: StationClassID => "StationClassID",
        /// Index within class of this spec, invalid until inserted into class.
        pub index: u16,
        /// Link to `NewGRF`.
        pub grf_prop: GrfProps => "OpenTTDEngineGRFProps",
        /// Name of this station.
        pub name: StringID => "StringID",
        /// Bitmask of number of platforms available for the station. 0..6 correspond to
        /// 1..7, while bit 7 corresponds to >7 platforms.
        pub disallowed_platforms: u8,
        /// Bitmask of platform lengths available for the station. 0..6 correspond to 1..7,
        /// while bit 7 corresponds to >7 tiles long.
        pub disallowed_lengths: u8,
        /// Array of tile layouts. A minimum of 8 is required is required for stations:
        /// 0-1 = plain platform, 2-3 = platform with building, 4-5 = platform with roof, left
        /// side, 6-7 = platform with roof, right side.
        pub renderdata: NativeVec<NewGRFSpriteLayout> => "RustVector<NewGRFSpriteLayout>",
        /// Cargo threshold for choosing between little and lots of cargo. Little/lots are
        /// equivalent to the moving/loading states for vehicles.
        pub cargo_threshold: u16,
        /// Bitmask of cargo types which cause trigger re-randomizing.
        pub cargo_triggers: CargoTypes => "CargoTypes",
        /// Bitmask of station callbacks that have to be called.
        pub callback_mask: StationCallbackMasks => "StationCallbackMasks",
        /// Bitmask of flags, bit 0: use different sprite set; bit 1: divide cargo about by
        /// station size.
        pub flags: StationSpecFlags => "StationSpecFlags",
        /// List of tile flags.
        pub tileflags: NativeVec<TileFlags> => "RustVector<StationSpecTileFlags>",
        /// Per tile layout bridge information.
        pub bridgeable_info: NativeVec<BridgeableTileInfo> => "RustVector<BridgeableTileInfo>",
        /// The animation information.
        pub animation: StationAnimationInfo => "AnimationInfo<StationAnimationTriggers>",
        /// Custom platform layouts, keyed by platform and length combined, sorted by key. The
        /// original's `std::unordered_map` is only found, inserted, replaced and copied whole,
        /// so no order of it is observable.
        pub layouts: NativeVec<StationLayout> => "RustVector<OpenTTDStationLayout>",
        /// The badges.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
}

impl crate::engine::bindings::CargoGrfPropsSpec for StationSpec {
    fn grf_prop_of(spec: *const Self) -> crate::engine::bindings::GrfPropsRef {
        crate::engine::bindings::GrfPropsRef(
            spec.wrapping_byte_add(std::mem::offset_of!(Self, grf_prop))
                .cast_mut()
                .cast(),
        )
    }
}

impl CachedVariable {
    /// `std::nullopt`.
    const NONE: Self = Self {
        has_value: false,
        value: 0,
    };

    /// The value `value`.
    const fn some(value: u32) -> Self {
        Self {
            has_value: true,
            value,
        }
    }
}

/// The station table, which C++ fills.
#[repr(C)]
pub struct Services {
    /// The cargo storage table, for the cargo lists.
    pub(crate) cargo: *const crate::cargo_storage::Services,
    /// `StationResolverObject::town_scope` of a C++ object: its scope, or null.
    existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `StationResolverObject::town_scope.emplace(*this, t, readonly)` of a C++ object.
    make_town: unsafe extern "C" fn(*mut c_void, *mut Town, bool) -> *mut c_void,
    /// The shared table.
    shared: *const Shared,
}

#[cfg(test)]
impl Services {
    /// A table whose cargo storage is `cargo`; its
    /// other entries terminate.
    pub(crate) fn cargo_fixture(cargo: *const crate::cargo_storage::Services) -> Self {
        Self {
            cargo,
            ..Self::with_shared(ptr::null())
        }
    }
    /// A table whose only reachable entry is `shared`, the shared table.
    pub(crate) fn with_shared(shared: *const Shared) -> Self {
        use crate::test_tables::{unreachable1, unreachable3};
        Self {
            cargo: ptr::null(),
            existing_town: unreachable1,
            make_town: unreachable3,
            shared,
        }
    }
}

static REGISTRY: GameState<*const Services> = GameState::new(ptr::null());

/// Install the station table, returning the previous one.
///
/// # Safety
/// `native` is null or a table that lives until it is exchanged again.
#[expect(unsafe_code, reason = "installs the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_resolver_exchange(
    native: *const Services,
) -> *const Services {
    exchange(native)
}

/// Install `native`, returning the previous table; [`openttd_rust_station_resolver_exchange`]'s
/// body. The previous table is never dereferenced, and `services` reads the installed one under
/// the module's contract.
pub(crate) fn exchange(native: *const Services) -> *const Services {
    REGISTRY.exchange(native)
}

/// The station table.
#[expect(
    unsafe_code,
    reason = "the installed table, under the module's contract"
)]
pub(crate) fn services<'a>() -> &'a Services {
    // SAFETY: The module's contract: the table is installed before any entry.
    unsafe { REGISTRY.table() }
}

impl Services {
    /// The shared table.
    #[expect(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &Shared {
        // SAFETY: C++ points it at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}

/// The station command table.
#[expect(unsafe_code, reason = "the process-lifetime station command table")]
pub(crate) fn commands(shared: &Shared) -> &crate::station_cmd::CommandServicesTable {
    // SAFETY: The shared table returns the process-lifetime command table.
    unsafe { &*(shared.station_commands)() }
}

/// `st->goods[cargo].TotalCount()`: the amount of cargo waiting at `st`, or 0 where the goods
/// entry has no data. The road-stop resolver reads it too.
pub(crate) fn cargo_count(st: *mut BaseStation, cargo: CargoType) -> u32 {
    GoodsEntry::total_count(base_station_base::goods(st, cargo))
}

/// `BaseStation::TileBelongsToRailStation` of one station, with the virtual call's choice of
/// override and the station's index resolved once, over the entry's map descriptor.
pub(crate) struct RailStationTiles<'w, 'a> {
    /// The entry's map descriptor.
    world: &'w World<'a>,
    /// `Waypoint::TileBelongsToRailStation` rather than `Station`'s.
    waypoint: bool,
    /// The station's index.
    index: crate::station_type::StationID,
}

impl<'w, 'a> RailStationTiles<'w, 'a> {
    /// The station `st`'s override and index.
    pub(crate) fn of(world: &'w World<'a>, st: *mut BaseStation) -> Self {
        Self {
            world,
            waypoint: !Station::is_expected(st),
            index: base_station_base::index(st),
        }
    }

    /// `st->TileBelongsToRailStation(tile)`.
    pub(crate) fn tile_belongs_to_rail_station(&self, tile: TileIndex) -> bool {
        crate::station_base::tile_belongs_to_rail_station_in(
            self.world,
            self.waypoint,
            self.index,
            tile,
        )
    }
}

/// `GetEmptyMask`: get a mask of the cargo types that are empty at the station.
pub(crate) fn get_empty_mask(st: *mut BaseStation) -> CargoTypes {
    let mut mask = CargoTypes::from_base(0);
    for cargo in 0..CargoType::NUM_CARGO.base() {
        if cargo_count(st, CargoType::from_base(cargo)) == 0 {
            mask.set_bit(CargoType::from_base(cargo));
        }
    }
    mask
}

impl StationScopeResolver {
    /// `StationScopeResolver::StationScopeResolver`: constructor for station scopes.
    /// `statspec` is the station (type) specification, `st` the instance of the station and
    /// `tile` the %Tile of the station.
    pub(crate) const fn new(
        statspec: *const StationSpec,
        st: *mut BaseStation,
        tile: TileIndex,
    ) -> Self {
        Self {
            tile,
            st,
            statspec,
            cargo_type: CargoType::INVALID_CARGO,
            axis: Axis::INVALID_AXIS,
            cache: Cache {
                v40: CachedVariable::NONE,
                v41: CachedVariable::NONE,
                v45: CachedVariable::NONE,
                v46: CachedVariable::NONE,
                v47: CachedVariable::NONE,
                v49: CachedVariable::NONE,
            },
        }
    }
}

/// `StationScopeResolver::StationScopeResolver`, for the C++ scope's constructor.
///
/// # Safety
/// `scope` is the C++ scope's writable record.
#[expect(unsafe_code, reason = "writes the C++ scope's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_scope_new(
    scope: *mut StationScopeResolver,
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: u32,
) {
    // SAFETY: The caller's contract.
    unsafe {
        scope.write(StationScopeResolver::new(
            statspec,
            st,
            TileIndex::from_base(tile),
        ));
    }
}

/// `StationScopeResolver::GetRandomBits`.
///
/// # Safety
/// `scope` is a live record.
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_random_bits(scope: *const StationScopeResolver) -> u32 {
    let s = services();
    // SAFETY: The caller's contract.
    let (st, tile) = unsafe { ((*scope).st, (*scope).tile) };
    (if st.is_null() {
        0
    } else {
        u32::from(base_station_base::random_bits(st))
    }) | if tile == TileIndex::INVALID_TILE {
        0
    } else {
        u32::from(World::new(s.shared()).get_station_tile_random_bits(tile)) << 16
    }
}

/// `StationScopeResolver::GetRandomTriggers`.
///
/// # Safety
/// `scope` is a live record.
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_random_triggers(scope: *const StationScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let st = unsafe { (*scope).st };
    if st.is_null() {
        0
    } else {
        u32::from(base_station_base::waiting_random_triggers(st).base())
    }
}

/// `ClampTo<uint16_t>(date - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR)`: a build date,
/// clamped to a 16 bit value.
pub(crate) fn clamp_build_date(date: CalendarDate) -> u32 {
    u32::from(crate::math::clamp_to_u16(i64::from(
        (date - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR).base(),
    )))
}

/// `StationScopeResolver::GetVariable`: the variable `variable` with `parameter` of the scope
/// `scope` of the object `ro`; `available` is set to false where the variable does not exist.
///
/// # Safety
/// `scope` and `ro` are the evaluating object's live records and `available` is writable.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::too_many_lines,
    reason = "one arm for each variable of the original's switch"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetNearbyTile(parameter, ...) keeps the original's implicit uint32_t to uint8_t conversion"
)]
pub(crate) unsafe fn get_variable(
    scope: *mut StationScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let s = services();
    let shared = s.shared();
    let world = World::new(shared);
    // SAFETY: The caller's contract; the record's fields are read at each use below.
    let (this_tile, st, statspec) = unsafe { ((*scope).tile, (*scope).st, (*scope).statspec) };
    // SAFETY: The caller's contract: a resolver's file is live while it resolves.
    let grffile = || unsafe { GRFFileRef::of(shared, (*ro).grffile) };

    if st.is_null() {
        /* Station does not exist, so we're in a purchase list or the land slope check callback. */
        match variable {
            // Platforms, tracks & position
            0x40 | 0x41 | 0x46 | 0x47 | 0x49 => return 0x0211_0000,
            // Rail type (XXX Get current type from GUI?)
            0x42 => return 0,
            // Station owner
            0x43 => {
                return crate::newgrf_commons::get_company_info(
                    shared,
                    current_company(),
                    ptr::null(),
                );
            }
            // PBS status
            0x44 => return 2,
            // Land info of nearby tile
            0x67 => {
                // SAFETY: The caller's contract.
                let axis = unsafe { (*scope).axis };
                if axis != Axis::INVALID_AXIS && this_tile != TileIndex::INVALID_TILE {
                    let mut tile = this_tile;
                    if parameter != 0 {
                        // only perform if it is required
                        tile = get_nearby_tile(&world, parameter as u8, tile, true, axis);
                    }

                    let tileh = world.tile_slope(tile);
                    let swap = axis == Axis::AXIS_Y
                        && has_bit(tileh.to_underlying(), Corner::CORNER_W.to_underlying())
                            != has_bit(tileh.to_underlying(), Corner::CORNER_E.to_underlying());

                    return crate::newgrf_commons::get_nearby_tile_information(
                        &world,
                        tile,
                        grffile().grf_version() >= 8,
                    ) ^ if swap {
                        u32::from(Slope::SLOPE_EW.to_underlying())
                    } else {
                        0
                    };
                }
            }

            0x7A => {
                return crate::newgrf_badge::get_badge_variable_result(
                    grffile(),
                    // SAFETY: The module's contract: the badge vector of a live spec,
                    // borrowed for the search alone, which makes no call.
                    unsafe { (*statspec).badges.as_slice() },
                    parameter,
                );
            }

            // Build date, clamped to a 16 bit value
            0xFA => return clamp_build_date(calendar_date()),

            _ => {}
        }

        // SAFETY: The caller's contract.
        unsafe { available.write(false) };
        return u32::MAX;
    }

    // SAFETY: The caller's contract, for each cached variable: the record is tested and filled
    // in place, and no call in between reaches it.
    let cache = unsafe { &raw mut (*scope).cache };
    match variable {
        /* Calculated station variables */
        0x40 => unsafe {
            if !(*cache).v40.has_value {
                (*cache).v40 = CachedVariable::some(get_platform_info_helper(
                    &world, this_tile, false, false, false,
                ));
            }
            (*cache).v40.value
        },

        0x41 => unsafe {
            if !(*cache).v41.has_value {
                (*cache).v41 = CachedVariable::some(get_platform_info_helper(
                    &world, this_tile, true, false, false,
                ));
            }
            (*cache).v41.value
        },

        0x42 => {
            crate::newgrf_commons::get_terrain_type(
                &world,
                this_tile,
                crate::newgrf_commons::TileContext::TCX_NORMAL,
            ) | (u32::from(crate::type_registry::get_reverse_rail_type_translation(
                world.get_rail_type(this_tile),
                // SAFETY: A spec's file is live while the spec is.
                unsafe { GRFFileRef::new(shared, (*statspec).grf_prop.grffile.cast()) },
            )) << 8)
        }
        // Station owner
        0x43 => crate::newgrf_commons::get_company_info(
            shared,
            base_station_base::owner(st),
            ptr::null(),
        ),
        // PBS status
        0x44 => {
            if world.has_station_reservation(this_tile) {
                7
            } else {
                4
            }
        }
        0x45 => unsafe {
            if !(*cache).v45.has_value {
                (*cache).v45 = CachedVariable::some(get_rail_continuation_info(&world, this_tile));
            }
            (*cache).v45.value
        },

        0x46 => unsafe {
            if !(*cache).v46.has_value {
                (*cache).v46 = CachedVariable::some(get_platform_info_helper(
                    &world, this_tile, false, false, true,
                ));
            }
            (*cache).v46.value
        },

        0x47 => unsafe {
            if !(*cache).v47.has_value {
                (*cache).v47 = CachedVariable::some(get_platform_info_helper(
                    &world, this_tile, true, false, true,
                ));
            }
            (*cache).v47.value
        },

        0x49 => unsafe {
            if !(*cache).v49.has_value {
                (*cache).v49 = CachedVariable::some(get_platform_info_helper(
                    &world, this_tile, false, true, false,
                ));
            }
            (*cache).v49.value
        },

        // Animation frame of tile
        0x4A => u32::from(world.get_animation_frame(this_tile)),

        /* Variables which use the parameter */
        /* Variables 0x60 to 0x65 and 0x69 are handled separately below */
        // Animation frame of nearby tile
        0x66 => {
            let mut tile = this_tile;
            if parameter != 0 {
                tile = get_nearby_tile(&world, parameter as u8, tile, true, Axis::INVALID_AXIS);
            }
            if RailStationTiles::of(&world, st).tile_belongs_to_rail_station(tile) {
                u32::from(world.get_animation_frame(tile))
            } else {
                u32::MAX
            }
        }

        // Land info of nearby tile
        0x67 => {
            let axis = world.get_rail_station_axis(this_tile);
            let mut tile = this_tile;
            if parameter != 0 {
                // only perform if it is required
                tile = get_nearby_tile(&world, parameter as u8, tile, true, Axis::INVALID_AXIS);
            }

            let tileh = world.tile_slope(tile);
            let swap = axis == Axis::AXIS_Y
                && has_bit(tileh.to_underlying(), Corner::CORNER_W.to_underlying())
                    != has_bit(tileh.to_underlying(), Corner::CORNER_E.to_underlying());

            crate::newgrf_commons::get_nearby_tile_information(
                &world,
                tile,
                grffile().grf_version() >= 8,
            ) ^ if swap {
                u32::from(Slope::SLOPE_EW.to_underlying())
            } else {
                0
            }
        }

        // Station info of nearby tiles
        0x68 => {
            let nearby_tile =
                get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS);

            if !world.has_station_tile_rail(nearby_tile) {
                return 0xFFFF_FFFF;
            }

            let grfid = base_station_base::speclist(st)
                .get(usize::from(world.get_custom_station_spec_index(this_tile)))
                .grfid;
            let perpendicular =
                world.get_rail_station_axis(this_tile) != world.get_rail_station_axis(nearby_tile);
            let same_station =
                RailStationTiles::of(&world, st).tile_belongs_to_rail_station(nearby_tile);
            let mut res = gb(u32::from(world.get_station_gfx(nearby_tile).base()), 1, 2) << 12
                | u32::from(perpendicular) << 11
                | u32::from(same_station) << 10;

            if world.is_custom_station_spec_index(nearby_tile) {
                let base = BaseStation::get_by_tile(&world, nearby_tile);
                let index = usize::from(world.get_custom_station_spec_index(nearby_tile));
                let sm_grfid = base_station_base::speclist(base).get(index).grfid;
                let sm_localidx = base_station_base::speclist(base).get(index).localidx;
                res |= 1 << if sm_grfid == grfid { 8 } else { 9 }
                    | u32::from(crate::math::clamp_to_u8(i64::from(sm_localidx)));
            }
            res
        }

        // GRFID of nearby station tiles
        0x6A => {
            let nearby_tile =
                get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS);

            if !world.has_station_tile_rail(nearby_tile) {
                return 0xFFFF_FFFF;
            }
            if !world.is_custom_station_spec_index(nearby_tile) {
                return 0;
            }

            let base = BaseStation::get_by_tile(&world, nearby_tile);
            base_station_base::speclist(base)
                .get(usize::from(
                    world.get_custom_station_spec_index(nearby_tile),
                ))
                .grfid
        }

        // 16 bit Station ID of nearby tiles
        0x6B => {
            let nearby_tile =
                get_nearby_tile(&world, parameter as u8, this_tile, true, Axis::INVALID_AXIS);

            if !world.has_station_tile_rail(nearby_tile) {
                return 0xFFFF_FFFF;
            }
            if !world.is_custom_station_spec_index(nearby_tile) {
                return 0xFFFE;
            }

            let grfid = base_station_base::speclist(st)
                .get(usize::from(world.get_custom_station_spec_index(this_tile)))
                .grfid;

            let base = BaseStation::get_by_tile(&world, nearby_tile);
            let index = usize::from(world.get_custom_station_spec_index(nearby_tile));
            if base_station_base::speclist(base).get(index).grfid == grfid {
                return u32::from(base_station_base::speclist(base).get(index).localidx);
            }

            0xFFFE
        }

        0x7A => crate::newgrf_badge::get_badge_variable_result(
            grffile(),
            // SAFETY: The module's contract: the badge vector of a live spec,
            // borrowed for the search alone, which makes no call.
            unsafe { (*statspec).badges.as_slice() },
            parameter,
        ),

        /* General station variables */
        0x82 => 50,
        0x84 => base_station_base::string_id(st).base(),
        0x86 => 0,
        0xF0 => u32::from(base_station_base::facilities(st).base()),
        0xFA => clamp_build_date(base_station_base::build_date(st)),

        // SAFETY: The caller's contract.
        _ => unsafe {
            base_station_get_newgrf_variable(st, ro, variable, parameter as u8, available)
        },
    }
}

/// `StationScopeResolver::GetVariable`, for the C++ scope.
///
/// # Safety
/// As [`get_variable`].
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_variable(
    scope: *mut StationScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { get_variable(scope, ro, variable, parameter, available) }
}

/// `Debug(grf, 1, "Unhandled station variable 0x{:X}", variable)`, `available = false` and
/// `UINT_MAX`: the tail of both `GetNewGRFVariable` overrides.
///
/// # Safety
/// `available` is writable.
#[expect(unsafe_code, reason = "the caller's writable flag")]
unsafe fn unhandled_variable(variable: u8, available: *mut bool) -> u32 {
    debug!(grf, 1, "Unhandled station variable 0x{:X}", variable);

    // SAFETY: The caller's contract.
    unsafe { available.write(false) };
    u32::MAX
}

/// `BaseStation::GetNewGRFVariable`: the virtual call, which `Station` and `Waypoint`
/// override. `object` is the evaluating record, whose file translates cargo types.
///
/// # Safety
/// `st` is a live station, `object` a live record and `available` writable.
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn base_station_get_newgrf_variable(
    st: *mut BaseStation,
    object: *const ResolverObject,
    variable: u8,
    parameter: u8,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe {
        if Station::is_expected(st) {
            station_get_newgrf_variable(st, object, variable, parameter, available)
        } else {
            waypoint_get_newgrf_variable(st, object, variable, parameter, available)
        }
    }
}

/// `Station::GetNewGRFVariable`.
///
/// # Safety
/// As [`base_station_get_newgrf_variable`], with `st` a `Station`.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "uint32_t value = GetAcceptanceMask(this) and return this->airport.blocks.base() keep the original's implicit conversions"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one arm for each case of the original's three switches, in its order"
)]
unsafe fn station_get_newgrf_variable(
    st: *mut BaseStation,
    object: *const ResolverObject,
    variable: u8,
    parameter: u8,
    available: *mut bool,
) -> u32 {
    use crate::base_station_base::goods;
    use crate::station_base::goods_entry::State;
    use crate::station_service::acceptance_mask;
    let s = services();
    let shared = s.shared();
    match variable {
        // Accepted cargo types
        0x48 => {
            // SAFETY: The caller's contract: the station's owner is live.
            let value = unsafe { acceptance_mask(st) }.base() as u32;
            return value;
        }

        0x8A => {
            return u32::from(
                base_station_base::had_vehicle_of_type(Station::from(st)).to_underlying(),
            );
        }
        0xF1 => {
            return if Airport::tile(st) == TileIndex::INVALID_TILE {
                u32::from(crate::newgrf_airport::TTDPAirportType::ATP_TTDP_LARGE.to_underlying())
            } else {
                let spec = crate::station_base::station_airport_get_spec(st);
                // SAFETY: A slot of the static array or the dummy constant; a field-sized load.
                u32::from(unsafe { (*spec).ttd_airport_type }.to_underlying())
            };
        }
        0xF2 => return stop_status(st, RoadStopType::Truck),
        0xF3 => return stop_status(st, RoadStopType::Bus),
        0xF6 => return Airport::blocks(Station::from(st)).base() as u32,
        0xF7 => {
            return crate::bitmath_func::gb_u64(Airport::blocks(Station::from(st)).base(), 8, 8);
        }
        _ => {}
    }

    /* Handle cargo variables with parameter, 0x60 to 0x65 and 0x69 */
    if (0x60..=0x65).contains(&variable) || variable == 0x69 {
        // SAFETY: The caller's contract: a resolver's file is live while it resolves.
        let cargo = get_cargo_translation(
            parameter,
            unsafe { GRFFileRef::of(shared, (*object).grffile) },
            false,
        );

        if !is_valid_cargo_type(cargo) {
            return match variable {
                0x62 => 0xFFFF_FFFF,
                0x64 => 0xFF00,
                _ => 0,
            };
        }
        // `const GoodsEntry *ge = &this->goods[cargo]`, resolved by the cases that read its
        // members. The cargo list's cases read its data.
        let ge = || goods(st, cargo);

        match variable {
            0x60 => return cargo_count(st, cargo).min(4095),
            0x61 => {
                let ge = ge();
                return if GoodsEntry::has_vehicle_ever_tried_loading(ge) {
                    u32::from(GoodsEntry::time_since_pickup(ge))
                } else {
                    0
                };
            }
            0x62 => {
                let ge = ge();
                return if GoodsEntry::has_rating(ge) {
                    u32::from(GoodsEntry::rating(ge))
                } else {
                    0xFFFF_FFFF
                };
            }
            0x63 => return periods_in_transit(st, cargo),
            0x64 => {
                let ge = ge();
                return if GoodsEntry::has_vehicle_ever_tried_loading(ge) {
                    u32::from(GoodsEntry::last_speed(ge))
                        | (u32::from(GoodsEntry::last_age(ge)) << 8)
                } else {
                    0xFF00
                };
            }
            0x65 => {
                return if GoodsEntry::status(ge()).test(State::Acceptance) {
                    1 << 3
                } else {
                    0
                };
            }
            0x69 => return u32::from(GoodsEntry::convert_state(ge())),
            _ => {}
        }
    }

    /* Handle cargo variables (deprecated) */
    if (0x8C..=0xEC).contains(&variable) {
        let cargo = CargoType::from_base(gb(u32::from(variable - 0x8C), 3, 4) as u8);
        // `const GoodsEntry *g = &this->goods[...]`, resolved by the cases that read its
        // members. Four bits are a cargo below `NUM_CARGO`.
        let g = || goods(st, cargo);
        // The three bits leave no other value.
        return match gb(u32::from(variable - 0x8C), 0, 3) {
            0 => cargo_count(st, cargo),
            1 => {
                gb(cargo_count(st, cargo).min(4095), 0, 4)
                    | if GoodsEntry::status(g()).test(State::Acceptance) {
                        1 << 7
                    } else {
                        0
                    }
            }
            2 => u32::from(GoodsEntry::time_since_pickup(g())),
            3 => u32::from(GoodsEntry::rating(g())),
            4 => u32::from(first_station(st, cargo).base()),
            5 => periods_in_transit(st, cargo),
            6 => u32::from(GoodsEntry::last_speed(g())),
            _ => u32::from(GoodsEntry::last_age(g())),
        };
    }

    // SAFETY: The caller's contract.
    unsafe { unhandled_variable(variable, available) }
}

/// `(this->truck_stops != nullptr) ? this->truck_stops->status.base() : 0`, and the same of
/// `bus_stops`.
fn stop_status(st: *mut BaseStation, r#type: RoadStopType) -> u32 {
    let stop = get_primary_road_stop(st, r#type);
    if stop.is_null() {
        0
    } else {
        u32::from(crate::road_stop::status(stop).base())
    }
}

/// `ge->HasData() ? ge->GetData().cargo.PeriodsInTransit() : 0`.
#[expect(unsafe_code, reason = "the goods entry's live cargo list")]
fn periods_in_transit(st: *mut BaseStation, cargo: CargoType) -> u32 {
    let list = GoodsEntry::cargo(base_station_base::goods(st, cargo));
    if list.is_null() {
        0
    } else {
        // SAFETY: A goods entry's list lives while its station does.
        unsafe { (*list).periods_in_transit() }
    }
}

/// `(g->HasData() ? g->GetData().cargo.GetFirstStation() : StationID::Invalid())`.
#[expect(unsafe_code, reason = "the goods entry's live cargo list")]
fn first_station(st: *mut BaseStation, cargo: CargoType) -> crate::station_type::StationID {
    let list = GoodsEntry::cargo(base_station_base::goods(st, cargo));
    if list.is_null() {
        crate::station_type::StationID::Invalid
    } else {
        // SAFETY: A goods entry's list lives while its station does, and the storage table
        // for the process.
        unsafe { (*list).get_first_station() }
    }
}

/// `Waypoint::GetNewGRFVariable`.
///
/// # Safety
/// `available` is writable.
#[expect(unsafe_code, reason = "the caller's writable flag")]
#[expect(
    clippy::match_same_arms,
    reason = "the original's switch gives each variable its own case and comment"
)]
unsafe fn waypoint_get_newgrf_variable(
    _: *mut BaseStation,
    _: *const ResolverObject,
    variable: u8,
    _parameter: u8,
    available: *mut bool,
) -> u32 {
    match variable {
        // Accepted cargo types
        0x48 => return 0,
        0x8A => {
            return u32::from(
                crate::station_type::StationHadVehicleOfType::HVOT_WAYPOINT.to_underlying(),
            );
        }
        // airport type
        0xF1 => return 0,
        // truck stop status
        0xF2 => return 0,
        // bus stop status
        0xF3 => return 0,
        // airport flags
        0xF6 => return 0,
        // airport flags cont.
        0xF7 => return 0,
        _ => {}
    }

    /* Handle cargo variables with parameter, 0x60 to 0x65 */
    if (0x60..=0x65).contains(&variable) {
        return 0;
    }

    /* Handle cargo variables (deprecated) */
    if (0x8C..=0xEC).contains(&variable) {
        return match gb(u32::from(variable - 0x8C), 0, 3) {
            3 => u32::from(crate::station_base::INITIAL_STATION_RATING),
            4 => u32::from(crate::station_type::StationID::Invalid.base()),
            _ => 0,
        };
    }

    // SAFETY: The caller's contract.
    unsafe { unhandled_variable(variable, available) }
}

impl RandomTriggersBase for StationRandomTriggers {
    fn base(self) -> u32 {
        u32::from(self.base())
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<StationRandomTriggers> keeps the original's implicit C++ integer conversion"
    )]
    fn from_base(value: u32) -> Self {
        Self::from_base(value as u8)
    }
}

/// `StationResolverObject`: station resolver.
pub(crate) struct StationResolverObject {
    /// The base resolver.
    base: SpecializedResolverObject<StationRandomTriggers>,
    /// The station scope resolver.
    station_scope: StationScopeResolver,
    /// The town scope resolver (created on the first call).
    pub(crate) town_scope: Option<TownScope>,
}

impl StationResolverObject {
    /// `StationResolverObject::StationResolverObject`: resolver for stations. `statspec` is
    /// the station (type) specification, `base_station` the instance of the station, `tile`
    /// the %Tile of the station, `callback` the callback ID, and `callback_param1` and
    /// `callback_param2` the first (var 10) and second (var 18) parameters of the callback.
    /// The caller writes the original's defaults, `CBID_NO_CALLBACK`, `0` and `0`.
    #[expect(unsafe_code, reason = "the object's own record")]
    pub(crate) fn new(
        statspec: *const StationSpec,
        base_station: *mut BaseStation,
        tile: TileIndex,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        let mut object = Self {
            base: SpecializedResolverObject::new(ResolverObject::new(
                read_field!(statspec, grf_prop.grffile).cast(),
                callback,
                callback_param1,
                callback_param2,
            )),
            station_scope: StationScopeResolver::new(statspec, base_station, tile),
            town_scope: None,
        };
        // SAFETY: The object's own records; the caller's station is null or live.
        unsafe {
            station_resolver_object_body(&raw mut object.base.base, &raw mut object.station_scope);
        }
        object
    }

    /// `SpecializedResolverObject::SetWaitingRandomTriggers`.
    #[expect(unsafe_code, reason = "the object's own record")]
    pub(crate) fn set_waiting_random_triggers(&mut self, triggers: StationRandomTriggers) {
        // SAFETY: The object's own record.
        unsafe {
            SpecializedResolverObject::set_waiting_random_triggers(&raw mut self.base, triggers);
        }
    }

    /// `SpecializedResolverObject::GetUsedRandomTriggers`.
    #[expect(unsafe_code, reason = "the object's own record")]
    pub(crate) fn get_used_random_triggers(&self) -> StationRandomTriggers {
        // SAFETY: The object's own record.
        unsafe { SpecializedResolverObject::get_used_random_triggers(&raw const self.base) }
    }

    /// `object.station_scope.axis = axis`.
    pub(crate) fn set_axis(&mut self, axis: Axis) {
        self.station_scope.axis = axis;
    }

    /// `object.callback_param1 = callback_param1`, between two resolves of one object.
    pub(crate) fn set_callback_param1(&mut self, callback_param1: u32) {
        self.base.base.callback_param1 = callback_param1;
    }

    /// `StationResolverObject::ResolveReal`: the real sprite group of `group` for the station
    /// scope `station_scope`.
    ///
    /// # Safety
    /// `station_scope` is the evaluating object's live scope, and `group` a live
    /// `RealSpriteGroup`.
    #[expect(unsafe_code, reason = "the module's contract")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<uint>(group.loading.size()) and static_cast<uint>(group.loaded.size()) keep the original's conversions"
    )]
    pub(crate) unsafe fn resolve_real(
        station_scope: *const StationScopeResolver,
        group: *const SpriteGroup,
    ) -> *const SpriteGroup {
        use crate::newgrf_spritegroup::{loaded, loading};
        // SAFETY: The caller's contract.
        let (st, cargo_type, statspec) = unsafe {
            (
                (*station_scope).st,
                (*station_scope).cargo_type,
                (*station_scope).statspec,
            )
        };
        if st.is_null() || !Station::is_expected(st) {
            let loading = loading(group);
            if loading.len != 0 {
                // SAFETY: The group's vector holds `len` groups.
                return unsafe { *loading.data };
            }
            return ptr::null();
        }

        let mut cargo: u32 = 0;
        // `const Station *st = Station::From(this->station_scope.st);`

        match cargo_type {
            CargoGRFFileProps::SG_DEFAULT_NA | CargoGRFFileProps::SG_PURCHASE => cargo = 0,
            _ if cargo_type == CargoType::INVALID_CARGO => cargo = 0,

            CargoGRFFileProps::SG_DEFAULT => {
                for c in 0..CargoType::NUM_CARGO.base() {
                    cargo = cargo.wrapping_add(cargo_count(st, CargoType::from_base(c)));
                }
            }

            _ => {
                cargo = cargo_count(st, cargo_type);
            }
        }

        if read_field!(statspec, flags).test(StationSpecFlag::DivByStationSize) {
            let train_station = base_station_base::train_station(st);
            cargo /= u32::from(train_station.w) + u32::from(train_station.h);
        }
        cargo = cargo.min(0xfff);

        let cargo_threshold = u32::from(read_field!(statspec, cargo_threshold));
        if cargo > cargo_threshold {
            let loading = loading(group);
            if loading.len != 0 {
                let set = (cargo.wrapping_sub(cargo_threshold)).wrapping_mul(loading.len as u32)
                    / 4096_u32.wrapping_sub(cargo_threshold);
                // SAFETY: `set` is below the vector's length.
                return unsafe { *loading.data.add(set as usize) };
            }
        } else {
            let loaded = loaded(group);
            if loaded.len != 0 {
                let set = cargo.wrapping_mul(loaded.len as u32) / cargo_threshold.wrapping_add(1);
                // SAFETY: `set` is below the vector's length.
                return unsafe { *loaded.data.add(set as usize) };
            }
        }

        let loading = loading(group);
        if loading.len != 0 {
            // SAFETY: The group's vector holds `len` groups.
            return unsafe { *loading.data };
        }
        ptr::null()
    }
}

impl ResolverObjectMethods<'static> for StationResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        services().shared().sprite_groups()
    }
    /// The record, with the station's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut *self).cast::<c_void>();
        self.base.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::STATION,
                ScopeData {
                    station: &raw mut self.station_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::STATION, state)
        };
        &raw mut self.base.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base.base
    }
}

/// `StationResolverObject::StationResolverObject`'s body, after the base and the station scope
/// are built: choose the root sprite group of the record `ro` by the cargo waiting at the
/// station of `station_scope`, and remember the cargo type picked.
///
/// # Safety
/// `ro` and `station_scope` are the object's live records, whose station is null or live.
#[expect(unsafe_code, reason = "the module's contract")]
unsafe fn station_resolver_object_body(
    ro: *mut ResolverObject,
    station_scope: *mut StationScopeResolver,
) {
    let mut ctype = CargoGRFFileProps::SG_DEFAULT_NA;
    // SAFETY: The caller's contract.
    let (st, statspec) = unsafe { ((*station_scope).st, (*station_scope).statspec) };
    // `statspec->grf_prop`, whose address every lookup below reads.
    let grf_prop =
        <StationSpec as crate::engine::bindings::CargoGrfPropsSpec>::grf_prop_of(statspec);

    if st.is_null() {
        /* No station, so we are in a purchase list */
        ctype = CargoGRFFileProps::SG_PURCHASE;
    } else if Station::is_expected(st) {
        // `const Station *st = Station::From(this->station_scope.st);`
        /* Pick the first cargo that we have waiting */
        // The sorted vector, in its order; each entry is read before the count of its cargo.
        // SAFETY: The module's contract: the spec is live, and its vector does not change
        // during the game.
        let count = unsafe { (*statspec).grf_prop.spritegroups.len() };
        for i in 0..count {
            // SAFETY: As above; `i` is below the count.
            let cargo =
                CargoType::from_base(unsafe { (&(*statspec).grf_prop.spritegroups)[i].cargo });
            if cargo < CargoType::NUM_CARGO && cargo_count(st, cargo) > 0 {
                ctype = cargo;
                break;
            }
        }
    }

    // SAFETY: The caller's contract; field-sized stores to the records.
    unsafe {
        (*ro).root_spritegroup = grf_prop.get_sprite_group(ctype);
        if (*ro).root_spritegroup.is_null() {
            ctype = CargoGRFFileProps::SG_DEFAULT;
            (*ro).root_spritegroup = grf_prop.get_sprite_group(ctype);
        }

        /* Remember the cargo type we've picked */
        (*station_scope).cargo_type = ctype;
    }
}

/// `StationResolverObject::StationResolverObject`'s body, for the C++ object's constructor.
///
/// # Safety
/// As [`station_resolver_object_body`].
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_resolver_object(
    ro: *mut ResolverObject,
    station_scope: *mut StationScopeResolver,
) {
    // SAFETY: The caller's contract.
    unsafe { station_resolver_object_body(ro, station_scope) };
}

/// The holder of the C++ `StationResolverObject` `ro`'s town scope.
pub(crate) fn native_town_holder(ro: *mut c_void) -> NativeTownHolder {
    let s = services();
    NativeTownHolder::new(ro, s.existing_town, s.make_town)
}

/// `StationResolverObject::GetTown`: get the town scope associated with a station, if it
/// exists. On the first call, the town scope is created (if possible), in `holder`.
///
/// # Safety
/// `station_scope` is the object's live scope, whose station is null or live.
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_town<H: TownHolder>(
    station_scope: *const StationScopeResolver,
    mut holder: H,
) -> Option<H::Scope> {
    if let Some(town) = holder.existing() {
        return Some(town);
    }
    let shared = services().shared();
    // SAFETY: The caller's contract.
    let (st, tile) = unsafe { ((*station_scope).st, (*station_scope).tile) };
    let mut t: *mut Town = ptr::null_mut();
    if !st.is_null() {
        t = base_station_base::town(st).cast_mut();
    } else if tile != TileIndex::INVALID_TILE {
        t = crate::town::spatial::closest_town_from_tile(shared, tile, u32::MAX).cast_mut();
    }
    if t.is_null() {
        return None;
    }
    Some(holder.emplace(t, st.is_null()))
}

/// `StationResolverObject::GetTown`, for the C++ object.
///
/// # Safety
/// Live C++ station resolver `ro` whose scope's record is `station_scope`.
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_town_scope(
    station_scope: *const StationScopeResolver,
    ro: *mut c_void,
) -> *mut c_void {
    // SAFETY: The caller's contract.
    unsafe { get_town(station_scope, native_town_holder(ro)) }.unwrap_or(ptr::null_mut())
}

/// `StationResolverObject::GetScope`'s choice: `station_scope` for `VSG_SCOPE_SELF`,
/// `GetTown`'s scope for `VSG_SCOPE_PARENT` where there is a town, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn station_get_scope<T>(
    scope: VarSpriteGroupScope,
    station_scope: T,
    get_town: impl FnOnce() -> Option<T>,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => station_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => get_town().unwrap_or(default_scope),
        _ => default_scope,
    }
}

/// `StationResolverObject::GetScope`, for the C++ object's override.
///
/// # Safety
/// Live C++ station resolver `ro`, whose scope is `own` with the record `station_scope`.
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_scope(
    station_scope: *const StationScopeResolver,
    ro: *mut c_void,
    own: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    station_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        own,
        // SAFETY: The caller's contract.
        || unsafe { get_town(station_scope, native_town_holder(ro)) },
        default_scope,
    )
}

/// `StationResolverObject::GetDebugID`: the local ID of the spec of `station_scope`.
///
/// # Safety
/// `station_scope` is a live scope.
#[expect(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_debug_id(station_scope: *const StationScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let statspec = unsafe { (*station_scope).statspec };
    u32::from(read_field!(statspec, grf_prop.local_id))
}

/// `GetCustomStationRelocation`: resolve sprites for drawing a station tile. `statspec` is the
/// station spec, `st` the station (null in GUI), `tile` the station tile being drawn
/// (`INVALID_TILE` in GUI) and `var10` the value to put in variable 10; normally 0; 1 when
/// resolving the groundsprite and `StationSpecFlag::SeparateGround` is set. Returns the first
/// sprite of the Action 1 spriteset to use, minus an offset of `SPR_RAIL_PLATFORM_Y_FRONT`
/// (0x42D) to accommodate for weird `NewGRF` specs.
pub(crate) fn get_custom_station_relocation(
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: TileIndex,
    var10: u32,
) -> SpriteID {
    let mut object =
        StationResolverObject::new(statspec, st, tile, CallbackID::CBID_NO_CALLBACK, var10, 0);
    let group = object.resolve_result_sprite_group();

    /* A zero-length ResultSpriteGroup is valid because the output value is an offset, not a sprite ID within the ResultSpriteGroup. */
    if group.is_null() {
        return 0;
    }
    result_sprite(group).wrapping_sub(SPR_RAIL_PLATFORM_Y_FRONT)
}

/// `GetCustomStationFoundationRelocation`: resolve the sprites for custom station foundations.
/// `statspec` is the station spec, `st` the station, `tile` the station tile being drawn,
/// `layout` the spritelayout as returned by previous callback and `edge_info` information about
/// northern tile edges; whether they need foundations or merge into adjacent tile's
/// foundations. Returns the first sprite of a set of foundation sprites for various slopes, or
/// 0 if default foundations shall be drawn.
#[expect(
    clippy::cast_sign_loss,
    reason = "static_cast<uint32_t> of the int32_t register"
)]
pub(crate) fn get_custom_station_foundation_relocation(
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: TileIndex,
    layout: u32,
    edge_info: u32,
) -> SpriteID {
    /* callback_param1 == 2 means  we are resolving the foundation sprites. */
    let mut object = StationResolverObject::new(
        statspec,
        st,
        tile,
        CallbackID::CBID_NO_CALLBACK,
        2,
        layout | (edge_info << 16),
    );

    let group = object.resolve_result_sprite_group();
    /* Note: SpriteGroup::Resolve zeroes all registers, so register 0x100 is initialised to 0. (compatibility) */
    let offset = crate::newgrf_spritegroup::get_register(0x100) as u32;
    if group.is_null() || u32::from(result_num_sprites(group)) <= offset {
        return 0;
    }

    result_sprite(group) + offset
}

/// `GetStationCallback`: perform the station callback `callback` with `param1` and `param2`
/// for the spec `statspec` of the station `st` (null in the GUI) at `tile`; `regs100` receives
/// the additional result values from registers 100+.
pub(crate) fn get_station_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: TileIndex,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = StationResolverObject::new(statspec, st, tile, callback, param1, param2);
    object.resolve_callback(regs100)
}

/// `GetStationCallback`, for the C++ facade.
///
/// # Safety
/// `statspec` is live, `st` null or live, and `regs` holds `count` writable values or is null
/// with `count` zero.
#[expect(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_callback(
    callback: u16,
    param1: u32,
    param2: u32,
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: u32,
    regs: *mut i32,
    count: usize,
) -> u16 {
    // SAFETY: The caller's contract: `regs` addresses `count` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(regs, count) };
    get_station_callback(
        CallbackID::from_underlying(callback),
        param1,
        param2,
        statspec,
        st,
        TileIndex::from_base(tile),
        regs100,
    )
}

/// Helper class for animation control.
pub(crate) struct StationAnimationBase;

impl crate::newgrf_animation_base::AnimationBase for StationAnimationBase {
    type Tspec = StationSpec;
    type Tobj = BaseStation;
    type Textra = i32;
    type Tframehelper = crate::newgrf_animation_base::TileAnimationFrameAnimationHelper;
    type CallbackMasks = StationCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_STATION_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: StationCallbackMask = StationCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: StationCallbackMask = StationCallbackMask::AnimationNextFrame;

    /// `GetAnimStationCallback`: wrapper for animation control, see `GetStationCallback`.
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const StationSpec,
        obj: *mut BaseStation,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        get_station_callback(
            callback,
            param1,
            param2,
            spec,
            obj,
            tile,
            RegisterSpan::EMPTY,
        )
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_speed(spec: *const StationSpec) -> u8 {
        read_field!(spec, animation.speed)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_frames(spec: *const StationSpec) -> u8 {
        read_field!(spec, animation.frames)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_status(spec: *const StationSpec) -> crate::newgrf_animation_type::AnimationStatus {
        read_field!(spec, animation.status)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn callback_mask(spec: *const StationSpec) -> StationCallbackMasks {
        read_field!(spec, callback_mask)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn grffile(spec: *const StationSpec) -> *const crate::newgrf::GRFFile {
        read_field!(spec, grf_prop.grffile).cast()
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn grfid(spec: *const StationSpec) -> u32 {
        read_field!(spec, grf_prop.grfid)
    }
}

/// `PerformStationTileSlopeCheck`: check the slope of a tile of a new station. `north_tile` is
/// the northern tile of the station rect, `cur_tile` the tile to check, `statspec` the station
/// spec, `axis` the axis of the new station, `plat_len` the platform length and `numtracks`
/// the number of platforms. The succeeded or failed command is written to `out`.
#[expect(unsafe_code, reason = "the caller's live CommandCost")]
pub(crate) fn perform_station_tile_slope_check(
    out: *mut CommandCost,
    north_tile: TileIndex,
    cur_tile: TileIndex,
    statspec: *const StationSpec,
    axis: Axis,
    plat_len: u8,
    numtracks: u8,
) {
    let s = services();
    let shared = s.shared();
    let world = World::new(shared);
    let map = world.dimensions;
    let diff = cur_tile - north_tile;
    let slope = world.tile_slope(cur_tile);

    let mut object = StationResolverObject::new(
        statspec,
        ptr::null_mut(),
        cur_tile,
        CallbackID::CBID_STATION_LAND_SLOPE_CHECK,
        (u32::from(slope.to_underlying()) << 4)
            | (u32::from(slope.to_underlying())
                ^ if axis == Axis::AXIS_Y
                    && has_bit(slope.to_underlying(), Corner::CORNER_W.to_underlying())
                        != has_bit(slope.to_underlying(), Corner::CORNER_E.to_underlying())
                {
                    u32::from(Slope::SLOPE_EW.to_underlying())
                } else {
                    0
                }),
        (u32::from(numtracks) << 24)
            | (u32::from(plat_len) << 16)
            | if axis == Axis::AXIS_Y {
                map.tile_x(diff) << 8 | map.tile_y(diff)
            } else {
                map.tile_y(diff) << 8 | map.tile_x(diff)
            },
    );
    object.set_axis(axis);

    let mut regs100 = [0_i32; 16];
    let mut cb_res = object.resolve_callback(RegisterSpan::from(&mut regs100[..]));

    /* Failed callback means success. */
    if cb_res == CALLBACK_FAILED {
        // SAFETY: The command table's cost table lives for the process, and `out` is the
        // caller's live cost.
        unsafe { ((*commands(shared).cost).zero)(out) };
        return;
    }

    /* The meaning of bit 10 is inverted for a grf version < 8. */
    let grffile = read_field!(statspec, grf_prop.grffile).cast();
    // SAFETY: A spec's file is live while the spec is, and the original dereferences it.
    let grffile = unsafe { GRFFileRef::of(shared, grffile) };
    if grffile.grf_version() < 8 {
        cb_res ^= 1 << 10;
    }
    get_error_message_from_location_callback_result(
        // SAFETY: As for the failed callback.
        Cost(out, unsafe { &*commands(shared).cost }),
        cb_res,
        &regs100,
        grffile,
        STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
    );
}

/// `GetStationSpec`: the station spec of a custom station tile, or null.
pub(crate) fn get_station_spec(shared: &Shared, t: TileIndex) -> *const StationSpec {
    let world = &World::new(shared);
    station_spec_of(world, t, || BaseStation::get_by_tile(world, t))
}

/// [`get_station_spec`] over an entry's `World`, with the station of the tile, which the original
/// looks up only for a custom spec.
pub(crate) fn station_spec_of(
    world: &World<'_>,
    t: TileIndex,
    station: impl FnOnce() -> *mut BaseStation,
) -> *const StationSpec {
    if !world.is_custom_station_spec_index(t) {
        return ptr::null();
    }

    let st = station();
    let specindex = usize::from(world.get_custom_station_spec_index(t));
    let list = base_station_base::speclist(st);
    if specindex < list.size() {
        list.get(specindex).spec
    } else {
        ptr::null()
    }
}

/// [`get_station_spec`], for C++'s drawing code and inspection window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_spec(t: u32) -> *const StationSpec {
    get_station_spec(services().shared(), TileIndex::from_base(t))
}

/// `AnimateStationTile`: animate the custom station tile `tile`.
#[expect(
    unsafe_code,
    reason = "field reads of a live spec, under the module's contract"
)]
pub(crate) fn animate_station_tile(tile: TileIndex) {
    let s = services();
    let shared = s.shared();
    let ss = get_station_spec(shared, tile);
    if ss.is_null() {
        return;
    }

    StationAnimationBase::animate_tile(
        ss,
        BaseStation::get_by_tile(&World::new(shared), tile),
        tile,
        read_field!(ss, flags).test(StationSpecFlag::Cb141RandomBits),
        0,
    );
}

/// `TriggerStationAnimation`: trigger the station animation of `st` that `trigger` with
/// `cargo_type` reaches, over the trigger's coverage area around `trigger_tile`.
#[expect(unsafe_code, reason = "the spec's live file")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "uint16_t random_bits = Random() and var18_extra |= cargo_map[cargo_type] << 8 keep the original's implicit narrowing"
)]
pub(crate) fn trigger_station_animation(
    st: *mut BaseStation,
    trigger_tile: TileIndex,
    trigger: StationAnimationTrigger,
    cargo_type: CargoType,
) {
    /* List of coverage areas for each animation trigger */
    static TAS: [TriggerArea; StationAnimationTrigger::End.to_underlying() as usize] = [
        TriggerArea::TA_TILE,     // Built
        TriggerArea::TA_WHOLE,    // NewCargo
        TriggerArea::TA_WHOLE,    // CargoTaken
        TriggerArea::TA_PLATFORM, // VehicleArrives
        TriggerArea::TA_PLATFORM, // VehicleDeparts
        TriggerArea::TA_PLATFORM, // VehicleLoads
        TriggerArea::TA_WHOLE,    // AcceptanceTick
        TriggerArea::TA_TILE,     // TileLoop
        TriggerArea::TA_PLATFORM, // PathReservation
    ];

    native_assert!(!st.is_null());

    let s = services();
    let shared = s.shared();

    /* Check the cached animation trigger bitmask to see if we need
     * to bother with any further processing. */
    if !base_station_base::cached_anim_triggers(st).test(trigger) {
        return;
    }

    let random_bits = random_func::random() as u16;

    /* Check all tiles over the station to check if the specindex is still in use */
    let world = World::new(shared);
    let belongs = RailStationTiles::of(&world, st);
    let area = get_rail_tile_area(
        shared,
        st,
        trigger_tile,
        TAS[usize::from(trigger.to_underlying())],
    );
    for tile in area.tiles(shared.map()) {
        if belongs.tile_belongs_to_rail_station(tile) {
            let ss = get_station_spec(shared, tile);
            if !ss.is_null() && read_field!(ss, animation.triggers).test(trigger) {
                let mut var18_extra: u8 = 0;
                if is_valid_cargo_type(cargo_type) {
                    // SAFETY: A spec with Action 3 sprites has its live file.
                    let grffile = unsafe { GRFFileRef::of(shared, (*ss).grf_prop.grffile.cast()) };
                    var18_extra |= (u32::from(grffile.cargo_map(cargo_type)) << 8) as u8;
                }
                StationAnimationBase::change_animation_frame(
                    CallbackID::CBID_STATION_ANIMATION_TRIGGER,
                    ss,
                    st,
                    tile,
                    (u32::from(random_bits) << 16) | gb(random_func::random(), 0, 16),
                    u32::from(trigger.to_underlying()) | u32::from(var18_extra),
                    0,
                );
            }
        }
    }
}

/// `TriggerStationRandomisation`: trigger station randomisation. `st` is the station being
/// triggered, `trigger_tile` the specific tile of platform to trigger, `trigger` the trigger
/// type and `cargo_type` the cargo type causing the trigger.
#[expect(
    clippy::cast_possible_truncation,
    reason = "random_bits &= ~reseed and st->random_bits &= ~whole_reseed keep the original's implicit narrowing"
)]
#[expect(
    unsafe_code,
    reason = "field reads of a live spec, under the module's contract"
)]
pub(crate) fn trigger_station_randomisation(
    st: *mut BaseStation,
    trigger_tile: TileIndex,
    trigger: StationRandomTrigger,
    cargo_type: CargoType,
) {
    /* List of coverage areas for each animation trigger */
    const TAS: [TriggerArea; 6] = [
        TriggerArea::TA_WHOLE,
        TriggerArea::TA_WHOLE,
        TriggerArea::TA_PLATFORM,
        TriggerArea::TA_PLATFORM,
        TriggerArea::TA_PLATFORM,
        TriggerArea::TA_PLATFORM,
    ];

    native_assert!(!st.is_null());

    let s = services();
    let shared = s.shared();

    /* Check the cached cargo trigger bitmask to see if we need
     * to bother with any further processing.
     * Note: cached_cargo_triggers must be non-zero even for cargo-independent triggers. */
    // `st->cached_cargo_triggers`, read once for both tests: nothing between them writes it.
    let cached_cargo_triggers = base_station_base::cached_cargo_triggers(st);
    if cached_cargo_triggers == CargoTypes::from_base(0) {
        return;
    }
    if is_valid_cargo_type(cargo_type) && !cached_cargo_triggers.has_bit(cargo_type) {
        return;
    }

    let mut whole_reseed: u32 = 0;

    /* Bitmask of completely empty cargo types to be matched. */
    let mut empty_mask = CargoTypes::from_base(0);
    if trigger == StationRandomTrigger::CargoTaken {
        empty_mask = get_empty_mask(st);
    }

    /* Store triggers now for var 5F */
    let mut waiting_random_triggers = base_station_base::waiting_random_triggers(st);
    waiting_random_triggers.set(trigger);
    base_station_base::set_waiting_random_triggers(st, waiting_random_triggers);
    let mut used_random_triggers = StationRandomTriggers::EMPTY;

    /* Check all tiles over the station to check if the specindex is still in use */
    let world = World::new(shared);
    let belongs = RailStationTiles::of(&world, st);
    let area = get_rail_tile_area(
        shared,
        st,
        trigger_tile,
        TAS[usize::from(trigger.to_underlying())],
    );
    for tile in area.tiles(shared.map()) {
        if belongs.tile_belongs_to_rail_station(tile) {
            let ss = get_station_spec(shared, tile);
            if ss.is_null() {
                continue;
            }

            /* Cargo taken "will only be triggered if all of those
             * cargo types have no more cargo waiting." */
            if trigger == StationRandomTrigger::CargoTaken
                && (read_field!(ss, cargo_triggers) & !empty_mask) != CargoTypes::from_base(0)
            {
                continue;
            }

            if !is_valid_cargo_type(cargo_type)
                || read_field!(ss, cargo_triggers).has_bit(cargo_type)
            {
                let mut object =
                    StationResolverObject::new(ss, st, tile, CallbackID::CBID_RANDOM_TRIGGER, 0, 0);
                object.set_waiting_random_triggers(base_station_base::waiting_random_triggers(st));

                object.resolve_rerandomisation();

                used_random_triggers = used_random_triggers.with(object.get_used_random_triggers());

                let mut reseed = object.get_reseed_sum();
                if reseed != 0 {
                    whole_reseed |= reseed;
                    reseed >>= 16;

                    /* Set individual tile random bits */
                    let mut random_bits = world.get_station_tile_random_bits(tile);
                    random_bits &= !reseed as u8;
                    random_bits |= (random_func::random() & reseed) as u8;
                    world.set_station_tile_random_bits(tile, random_bits);

                    mark_tile_dirty_by_tile(shared, tile);
                }
            }
        }
    }

    /* Update whole station random bits */
    let mut waiting_random_triggers = base_station_base::waiting_random_triggers(st);
    waiting_random_triggers.reset(used_random_triggers);
    base_station_base::set_waiting_random_triggers(st, waiting_random_triggers);
    if (whole_reseed & 0xFFFF) != 0 {
        base_station_base::set_random_bits(
            st,
            base_station_base::random_bits(st) & !whole_reseed as u16,
        );
        let random = random_func::random() & whole_reseed;
        base_station_base::set_random_bits(st, base_station_base::random_bits(st) | random as u16);
    }
}

/// [`trigger_station_randomisation`], for the C++ facade.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_randomisation(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo: u8,
) {
    trigger_station_randomisation(
        st,
        TileIndex::from_base(tile),
        StationRandomTrigger::from_underlying(trigger),
        CargoType::from_base(cargo),
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationResolverServices" ["station_service"] => Services {
        cargo,
        existing_town,
        make_town,
        shared,
    };
}

/// `GetStationLayoutKey`, for the C++ callers: axis-independent layout dimensions.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_layout_key(platforms: u8, length: u8) -> u16 {
    get_station_layout_key(platforms, length)
}

/// `GetStationLayoutKey`: get the station layout key for a given station layout size.
/// `platforms` is the number of platforms and `length` the length of platforms.
pub(crate) const fn get_station_layout_key(platforms: u8, length: u8) -> u16 {
    (length as u16) << 8 | platforms as u16
}

/// `IsWaypointClass`, for the C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_is_waypoint_class_abi(global_id: u32) -> u8 {
    u8::from(is_waypoint_class(global_id))
}

/// `IsWaypointClass`: test if a `NewGRF` class is a waypoint class. Both station and road-stop
/// classes accept the historical high-byte-FF extension.
pub(crate) const fn is_waypoint_class(global_id: u32) -> bool {
    global_id == STATION_CLASS_LABEL_WAYPOINT || gb(global_id, 24, 8) == u8::MAX as u32
}

/// `STATION_CLASS_LABEL_WAYPOINT`: waypoint class label.
pub(crate) const STATION_CLASS_LABEL_WAYPOINT: u32 = u32::from_be_bytes(*b"WAYP");

/// Native station class index, retaining every original uint16 value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationClassID(u16);
crate::enum_type::impl_underlying!(StationClassID, u16);
impl StationClassID {
    /// the lowest valid value
    pub const STAT_CLASS_BEGIN: Self = Self(0);
    /// Default station class.
    pub const STAT_CLASS_DFLT: Self = Self(0);
    /// Waypoint class.
    pub const STAT_CLASS_WAYP: Self = Self(1);
    /// Maximum number of classes.
    pub const STAT_CLASS_MAX: Self = Self(u16::MAX);
}

/// `STATION_CLASS_LABEL_DEFAULT`: default station class label.
pub const STATION_CLASS_LABEL_DEFAULT: u32 = u32::from_be_bytes(*b"DFLT");

/// `StationClass`: the class registry of the station specs.
pub(crate) type StationClass = crate::newgrf_class::NewGRFClass<StationSpec>;

static STATION_REGISTRY: GameState<Registry<StationSpec>> = GameState::new(Registry::new());
impl ClassSpec for StationSpec {
    type Index = StationClassID;
    fn registry() -> *mut Registry<Self> {
        STATION_REGISTRY.get()
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn class_index(spec: *const Self) -> StationClassID {
        // SAFETY: The caller's contract.
        unsafe { (*spec).class_index }
    }
    fn index(spec: *const Self) -> u16 {
        crate::raw_field::record_accessors! {
            spec: StationSpec => spec;
            /// `index`.
            @private get index: u16;
        }
        index(spec)
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn set_index(spec: *mut Self, index: u16) {
        // SAFETY: The caller's contract.
        unsafe { (*spec).index = index };
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn local_id(spec: *const Self) -> u16 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.local_id }
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn grfid(spec: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.grfid }
    }
    /// `StationClass::IsUIAvailable`.
    fn is_ui_available(_class: crate::newgrf_class::ClassRef<Self>, _index: u32) -> bool {
        true
    }
    /// `StationClass::InsertDefaults`.
    #[expect(unsafe_code, reason = "inserts a null spec, which has no store")]
    fn insert_defaults() {
        const MAX: StationClassID = StationClassID::STAT_CLASS_MAX;
        /* Set up initial data */
        StationClass::get(StationClass::allocate(STATION_CLASS_LABEL_DEFAULT, MAX))
            .set_name(STR_STATION_CLASS_DFLT);
        // SAFETY: A null spec is inserted with no store.
        unsafe {
            StationClass::get(StationClass::allocate(STATION_CLASS_LABEL_DEFAULT, MAX))
                .insert(std::ptr::null_mut());
        }
        StationClass::get(StationClass::allocate(STATION_CLASS_LABEL_WAYPOINT, MAX))
            .set_name(STR_STATION_CLASS_WAYP);
        // SAFETY: As above.
        unsafe {
            StationClass::get(StationClass::allocate(STATION_CLASS_LABEL_WAYPOINT, MAX))
                .insert(std::ptr::null_mut());
        }
    }
}

/// A live station spec, read in place. It is valid until the next reset of the specs, which only the
/// loading of `NewGRF`s brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationSpecRef(ptr::NonNull<StationSpec>);

impl StationSpecRef {
    /// `StationClass::Get(cls_id)->GetSpec(id)`, which is none past the specs of the class and for
    /// the type of the original game.
    #[must_use]
    pub fn of_class(cls_id: i32, id: i32) -> Option<Self> {
        let class = StationClass::get(station_class_index(cls_id));
        Self::from_ptr(class.get_spec(id.cast_unsigned()))
    }

    /// `StationClass::Get(cls_id)->Specs()`: the specs of a class that are not null.
    #[expect(unsafe_code, reason = "loads one element of the class's specs")]
    pub fn iterate_class(cls_id: i32) -> impl Iterator<Item = Self> {
        let (specs, count) = StationClass::get(station_class_index(cls_id)).specs();
        // SAFETY: The class module's contract: the span is live until specs are assigned.
        (0..count).filter_map(move |index| Self::from_ptr(unsafe { specs.add(index).read() }))
    }

    /// The spec at an address, unless that is null.
    pub(crate) const fn from_ptr(spec: *const StationSpec) -> Option<Self> {
        match ptr::NonNull::new(spec.cast_mut()) {
            Some(spec) => Some(Self(spec)),
            None => None,
        }
    }

    /// The address of the spec.
    pub(crate) const fn as_ptr(self) -> *const StationSpec {
        self.0.as_ptr()
    }

    crate::raw_field::record_accessors! {
        self => self.as_ptr();
        /// Name of this station.
        @public get name: StringID;
        /// Bitmask of number of platforms available for the station. 0..6 correspond to 1..7, while
        /// bit 7 corresponds to >7 platforms.
        @public get disallowed_platforms: u8;
        /// Bitmask of platform lengths available for the station. 0..6 correspond to 1..7, while bit
        /// 7 corresponds to >7 tiles long.
        @public get disallowed_lengths: u8;
    }

    /// Class index of this spec.
    #[must_use]
    pub fn class_index(self) -> StationClassID {
        StationSpec::class_index(self.as_ptr())
    }

    /// Index within class of this spec.
    #[must_use]
    pub fn index(self) -> u16 {
        StationSpec::index(self.as_ptr())
    }

    /// `spec->badges`.
    #[expect(unsafe_code, reason = "borrows the live vector for its view")]
    #[must_use]
    pub fn badges(self) -> BadgeSpan {
        // SAFETY: The specs keep their addresses and badges until the next loading; the borrow
        // covers the vector alone and ends with the view's construction.
        unsafe { (*self.as_ptr()).badges.badge_view() }
    }
}

/// `PickerCallbacksNewGRFClass<StationClass>::GetClassIndex(cls_id)`.
#[must_use]
pub fn station_class_index(cls_id: i32) -> StationClassID {
    class_index_of::<StationSpec>(cls_id)
}

/// `StationClass::Get(cls_id)->name`.
#[must_use]
pub fn station_class_name(cls_id: i32) -> StringID {
    StationClass::get(station_class_index(cls_id)).name()
}

/// `IsWaypointClass(*StationClass::Get(cls_id))`.
#[must_use]
pub fn is_station_class_for_waypoints(cls_id: i32) -> bool {
    is_waypoint_class(StationClass::get(station_class_index(cls_id)).global_id())
}

/// `IsStationAvailable`: check whether a station type can be build. Returns true if building is
/// allowed.
#[expect(unsafe_code, reason = "names the live file of the spec")]
#[must_use]
pub fn is_station_available(statspec: Option<StationSpecRef>) -> bool {
    let Some(statspec) = statspec else {
        return true;
    };
    if !StationAnimationBase::callback_mask(statspec.as_ptr()).test(StationCallbackMask::Avail) {
        return true;
    }

    let cbid = CallbackID::CBID_STATION_AVAILABILITY;
    let cb_res = get_station_callback(
        cbid,
        0,
        0,
        statspec.as_ptr(),
        ptr::null_mut(),
        TileIndex::INVALID_TILE,
        RegisterSpan::EMPTY,
    );
    if cb_res == CALLBACK_FAILED {
        return true;
    }

    // SAFETY: The file of a spec lives until the specs are reset.
    let grffile =
        unsafe { GRFFileRef::of(shared(), StationAnimationBase::grffile(statspec.as_ptr())) };
    convert_8bit_boolean_callback(grffile, cbid, cb_res)
}

/// `StationSpecFlag`: native station specification flag bit position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationSpecFlag(u8);
impl StationSpecFlag {
    /// Use different sprite set for ground sprites.
    pub const SeparateGround: Self = Self(0);
    /// Divide cargo amount by station size.
    pub const DivByStationSize: Self = Self(1);
    /// Callback 141 needs random bits.
    pub const Cb141RandomBits: Self = Self(2);
    /// Draw custom foundations.
    pub const CustomFoundations: Self = Self(3);
    /// Extended foundation block instead of simple.
    pub const ExtendedFoundations: Self = Self(4);
}

/// `StationSpecFlags`: native station specification flags, including unnamed bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationSpecFlags(u8);
crate::strong_typedef_type::impl_base!(StationSpecFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(StationSpecFlags, StationSpecFlag, u8; test);

/// `StationSpecTileFlag` (`StationSpec::TileFlag` of the original): native tile flag bit
/// position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileFlag(u8);
impl TileFlag {
    /// Tile should contain catenary pylons.
    pub const Pylons: Self = Self(0);
    /// Tile should NOT contain catenary wires.
    pub const NoWires: Self = Self(1);
    /// Tile is blocked to vehicles.
    pub const Blocked: Self = Self(2);
}
/// `StationSpecTileFlags` (`StationSpec::TileFlags` of the original): native station tile
/// flags, including unnamed bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileFlags(u8);
crate::strong_typedef_type::impl_base!(TileFlags, u8; from_base);
crate::base_bitset_type::impl_enum_bitset!(TileFlags, TileFlag, u8; EMPTY, from_element, test);
impl TileFlags {
    /// Native `EnumBitSet::Set(value, set)`: set or reset one flag.
    pub fn set(&mut self, flag: TileFlag, set: bool) {
        self.0 = if set {
            crate::base_bitset_type::set_u8(self.0, flag.0)
        } else {
            crate::base_bitset_type::reset_u8(self.0, flag.0)
        };
    }
}

impl StationSpec {
    /// `StationSpec()`: every member zero or empty, `animation` at `AnimationInfo`'s
    /// defaults. The original leaves `class_index` and `index` unset until property 08 and
    /// `Insert` write them; nothing reads them before.
    pub const DEFAULT: Self = Self {
        class_index: StationClassID::STAT_CLASS_BEGIN,
        index: 0,
        grf_prop: GrfProps {
            local_id: 0,
            grfid: 0,
            grffile: ptr::null(),
            spritegroups: NativeVec::new(),
        },
        name: StringID::from_base(0),
        disallowed_platforms: 0,
        disallowed_lengths: 0,
        renderdata: NativeVec::new(),
        cargo_threshold: 0,
        cargo_triggers: CargoTypes::from_base(0),
        callback_mask: StationCallbackMasks::from_base(0),
        flags: StationSpecFlags(0),
        tileflags: NativeVec::new(),
        bridgeable_info: NativeVec::new(),
        animation: StationAnimationInfo::DEFAULT,
        layouts: NativeVec::new(),
        badges: NativeVec::new(),
    };

    /// `layouts.find(key)`: the custom layout of `key`, if there is one.
    pub(crate) fn find_layout(&self, key: u16) -> Option<&[u8]> {
        let layouts = self.layouts.as_slice();
        let it = layouts.partition_point(|entry| entry.first < key);
        match layouts.get(it) {
            Some(entry) if entry.first == key => Some(entry.second.as_slice()),
            _ => None,
        }
    }

    /// `layouts[key]`: the custom layout of `key`, inserted empty if there is none.
    pub(crate) fn layout_entry(&mut self, key: u16) -> &mut NativeVec<u8> {
        let it = self.layouts.partition_point(|entry| entry.first < key);
        if it == self.layouts.len() || self.layouts[it].first != key {
            self.layouts.insert(
                it,
                StationLayout {
                    first: key,
                    second: NativeVec::new(),
                },
            );
        }
        &mut self.layouts[it].second
    }
}

impl Clone for StationLayout {
    fn clone(&self) -> Self {
        Self {
            first: self.first,
            second: self.second.clone(),
        }
    }
}

#[cfg(test)]
pub(crate) mod evidence_tests;
#[cfg(test)]
mod tests {
    use super::*;

    /// `StationSpec::layouts` is the original's `std::unordered_map<uint16_t,
    /// std::vector<uint8_t>>`: `layouts[key]` inserts an empty layout for a new key and
    /// returns the existing one for a known key, which property 0E then assigns (replacing
    /// its bytes), and `find` answers the last bytes of each key and nothing for a missing
    /// key (`newgrf_act0_stations.cpp`, property 0E; `RailStationTileLayout`'s constructor).
    #[test]
    fn layouts_by_key_insert_replace_and_find_as_the_original_map() {
        let mut spec = StationSpec::DEFAULT;
        for (key, bytes) in [
            (0x0302_u16, &[1_u8, 2, 3][..]),
            (0x0201, &[4, 5]),
            (0x0101, &[6]),
        ] {
            let layout = spec.layout_entry(key);
            assert!(layout.is_empty());
            *layout = NativeVec::from_vec(bytes.to_vec());
        }
        // Replace an existing key by a shorter layout.
        let layout = spec.layout_entry(0x0302);
        assert_eq!(layout.as_slice(), [1, 2, 3]);
        *layout = NativeVec::from_vec(vec![7]);

        assert_eq!(spec.layouts.len(), 3);
        assert_eq!(spec.find_layout(0x0302), Some(&[7_u8][..]));
        assert_eq!(spec.find_layout(0x0201), Some(&[4_u8, 5][..]));
        assert_eq!(spec.find_layout(0x0101), Some(&[6_u8][..]));
        assert_eq!(spec.find_layout(0x0102), None);
    }

    /// `assert(st != nullptr)` is `TriggerStationAnimation`'s first statement after its table.
    #[test]
    fn trigger_station_animation_with_a_null_station_ends_at_the_native_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        trigger_station_animation(
            ptr::null_mut(),
            TileIndex::from_base(5),
            StationAnimationTrigger::NewCargo,
            CargoType::from_base(0),
        );
    }
}
