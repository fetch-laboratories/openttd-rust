/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station and waypoint resolver policy. State lives in the native resolver stack carrier
//! for its whole lifetime, including repeated common Action2 resolutions; native aliases and
//! evaluator reentry require field-sized reads and writes.
#![allow(
    unsafe_code,
    clippy::missing_safety_doc,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::if_not_else, // retain source branch order
    clippy::too_many_arguments
)]
use crate::cargo_type::{CargoType, CargoTypes, INVALID_CARGO, NUM_CARGO, is_valid_cargo_type};
use crate::debug::debug;
use crate::direction_type::Direction;
use crate::direction_type::{AXIS_X, AXIS_Y, Axis, INVALID_AXIS, INVALID_DIAGDIR};
use crate::game_state::GameState;
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_commons::{SG_DEFAULT, SG_DEFAULT_NA, SG_PURCHASE};
use crate::newgrf_specs::{SpecServices, Specs};
use crate::slope_func::{SLOPE_E, SLOPE_EW, SLOPE_W};
use crate::station_type::SRT_CARGO_TAKEN;
use crate::table::strings::{STR_STATION_CLASS_DFLT, STR_STATION_CLASS_WAYP};
use crate::tile_type::TileIndex;
use crate::{
    map_func::Map,
    services::{CommandCost, Services as Shared},
    station::BaseStation,
    station_cmd::RailSpec,
};
use std::{ffi::c_void, ptr};
const TA_PLATFORM: u8 = 1;
/// Maximum number of parts per station.
pub(crate) const NUM_STATIONSSPECS_PER_STATION: usize = 255;
pub(crate) const TA_WHOLE: u8 = 2;
/// `GetRailTileArea`: forward scan precedes backward scan, and both compare
/// each neighbour to the original trigger tile.
pub(crate) fn rail_tile_area(
    shared: &Shared,
    st: *const BaseStation,
    tile: u32,
    area: u8,
) -> crate::tilearea::TileArea {
    use crate::tilearea::TileArea;
    match area {
        0 => TileArea {
            tile: TileIndex(tile),
            w: 1,
            h: 1,
        },
        TA_PLATFORM => {
            let world = crate::map_func::World::new(shared);
            let delta = world
                .dimensions
                .offs_by_axis(
                    crate::direction_type::Axis(world.station_axis(tile)),
                    |ok| crate::services_assert::check(ok),
                )
                .cast_unsigned();
            let (mut start, mut end) = (tile, tile);
            while world.rail_station(end.wrapping_add(delta))
                && world.compatible_station(end.wrapping_add(delta), tile)
            {
                end = end.wrapping_add(delta);
            }
            while world.rail_station(start.wrapping_sub(delta))
                && world.compatible_station(start.wrapping_sub(delta), tile)
            {
                start = start.wrapping_sub(delta);
            }
            TileArea {
                tile: TileIndex(start),
                w: world
                    .dimensions
                    .tile_x(TileIndex(end))
                    .wrapping_sub(world.dimensions.tile_x(TileIndex(start)))
                    .wrapping_add(1) as u16,
                h: world
                    .dimensions
                    .tile_y(TileIndex(end))
                    .wrapping_sub(world.dimensions.tile_y(TileIndex(start)))
                    .wrapping_add(1) as u16,
            }
        }
        TA_WHOLE => unsafe { &*(shared.station_commands)() }.rail_area(st),
        _ => unreachable!(),
    }
}

#[repr(C)]
pub struct State {
    station: *mut BaseStation,
    spec: *const RailSpec,
    town: *const crate::services::TownHandle,
    tile: u32,
    cargo: u8,
    axis: u8,
    valid: u8,
    cache: [u32; 6],
}
#[repr(C)]
pub struct SpecIdentity {
    grfid: u32,
    local: u16,
}
#[repr(C)]
pub struct Reseed {
    reseed: u32,
    used: u8,
}
#[repr(C)]
pub struct Spec {
    threshold: u16,
    divide: bool,
}
#[repr(C)]
pub struct SlopeResult {
    callback: u16,
    registers: [i32; 16],
}
#[repr(C)]
pub struct Services {
    shared: *const Shared,
    pub(crate) cargo: *const crate::cargo_storage::Services,
    pub(crate) cargo_owner:
        extern "C" fn(*mut BaseStation, u8) -> *const crate::cargo_storage::StationCargoList,
    group_count: extern "C" fn(*const RailSpec) -> usize,
    group_cargo: extern "C" fn(*const RailSpec, usize) -> u8,
    group: extern "C" fn(*const RailSpec, u8) -> *const c_void,
    spec: extern "C" fn(*const RailSpec) -> Spec,
    axis: extern "C" fn(u32) -> crate::services::Axis,
    tile_random: extern "C" fn(u32) -> u8,
    station_random: extern "C" fn(*mut BaseStation) -> u16,
    waiting: extern "C" fn(*mut BaseStation) -> u8,
    set_waiting: extern "C" fn(*mut BaseStation, u8),
    set_random: extern "C" fn(*mut BaseStation, u16),
    pub(crate) cached_cargo: extern "C" fn(*mut BaseStation) -> u64,
    pub(crate) spec_cargo: extern "C" fn(*const RailSpec) -> u64,
    resolve_random: extern "C" fn(*const RailSpec, *mut BaseStation, u32, u8) -> Reseed,
    resolve_callback: extern "C" fn(
        u16,
        u32,
        u32,
        *const RailSpec,
        *mut BaseStation,
        u32,
        u8,
        *mut i32,
        usize,
    ) -> u16,
    company: extern "C" fn(u8, *const c_void) -> u32,
    nearby_station: extern "C" fn(u8, u32, crate::services::Axis) -> u32,
    build_date: extern "C" fn(*mut BaseStation) -> i32,
    airport_ttd_type: extern "C" fn(
        *const crate::station_cmd::AirportSpec,
    ) -> crate::newgrf_airport::TtdpAirportType,
    identity: extern "C" fn(*mut BaseStation, u8) -> SpecIdentity,
    town_scope: extern "C" fn(*mut c_void, *const crate::services::TownHandle, bool) -> *mut c_void,
    default_scope: extern "C" fn(*mut c_void, u8, u8) -> *mut c_void,
    slope_error: extern "C" fn(*mut CommandCost, *const SlopeResult, *const RailSpec),
}

#[cfg(test)]
impl Services {
    /// A table whose cargo storage is `cargo` and whose cargo lists `cargo_owner` answers; its
    /// other entries terminate.
    pub(crate) fn cargo_fixture(
        cargo: *const crate::cargo_storage::Services,
        cargo_owner: extern "C" fn(
            *mut BaseStation,
            u8,
        ) -> *const crate::cargo_storage::StationCargoList,
    ) -> Self {
        macro_rules! unused {
            (($($arg:ty),*) $(-> $result:ty)?) => {{
                extern "C" fn leaf($(_: $arg),*) $(-> $result)? { unreachable!() }
                leaf
            }};
        }
        Self {
            shared: ptr::null(),
            cargo,
            cargo_owner,
            group_count: unused!((*const RailSpec) -> usize),
            group_cargo: unused!((*const RailSpec, usize) -> u8),
            group: unused!((*const RailSpec, u8) -> *const c_void),
            spec: unused!((*const RailSpec) -> Spec),
            axis: unused!((u32) -> crate::services::Axis),
            tile_random: unused!((u32) -> u8),
            station_random: unused!((*mut BaseStation) -> u16),
            waiting: unused!((*mut BaseStation) -> u8),
            set_waiting: unused!((*mut BaseStation, u8)),
            set_random: unused!((*mut BaseStation, u16)),
            cached_cargo: unused!((*mut BaseStation) -> u64),
            spec_cargo: unused!((*const RailSpec) -> u64),
            resolve_random: unused!((*const RailSpec, *mut BaseStation, u32, u8) -> Reseed),
            resolve_callback: unused!((u16, u32, u32, *const RailSpec, *mut BaseStation, u32, u8, *mut i32, usize) -> u16),
            company: unused!((u8, *const c_void) -> u32),
            nearby_station: unused!((u8, u32, crate::services::Axis) -> u32),
            build_date: unused!((*mut BaseStation) -> i32),
            airport_ttd_type: unused!((*const crate::station_cmd::AirportSpec) -> crate::newgrf_airport::TtdpAirportType),
            identity: unused!((*mut BaseStation, u8) -> SpecIdentity),
            town_scope: unused!((*mut c_void, *const crate::services::TownHandle, bool) -> *mut c_void),
            default_scope: unused!((*mut c_void, u8, u8) -> *mut c_void),
            slope_error: unused!((*mut CommandCost, *const SlopeResult, *const RailSpec)),
        }
    }
}
static REGISTRY: GameState<*const Services> = GameState::new(ptr::null());
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_resolver_exchange(
    native: *const Services,
) -> *const Services {
    REGISTRY.exchange(native)
}
fn services<'a>() -> &'a Services {
    unsafe { REGISTRY.table() }
}
impl Services {
    fn shared(&self) -> &Shared {
        unsafe { &*self.shared }
    }
    fn commands(&self) -> &crate::station_cmd::CommandServicesTable {
        unsafe { &*(self.shared().station_commands)() }
    }
    fn world(&self) -> &crate::station_service::World {
        unsafe { &*self.commands().station }
    }
    fn map(&self) -> Map {
        self.shared().map()
    }
    fn count(&self, st: *mut BaseStation, cargo: u8) -> u32 {
        let list = (self.cargo_owner)(st, cargo);
        if list.is_null() {
            0
        } else {
            unsafe { (*list).total_count() }
        }
    }
    fn get_empty_mask(&self, st: *mut BaseStation) -> u64 {
        (0..NUM_CARGO).fold(0, |mask, c| {
            if self.count(st, c) == 0 {
                mask | 1_u64 << c
            } else {
                mask
            }
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_resolver_init(
    state: *mut State,
    spec: *const RailSpec,
    st: *mut BaseStation,
    tile: u32,
) -> *const c_void {
    let native = services();
    unsafe {
        state.write(State {
            station: st,
            spec,
            town: ptr::null(),
            tile,
            cargo: SG_DEFAULT_NA,
            axis: INVALID_AXIS,
            valid: 0,
            cache: [0; 6],
        });
    }
    let mut cargo = SG_DEFAULT_NA;
    if st.is_null() {
        cargo = SG_PURCHASE;
    } else if (native.world().is_station)(st) {
        for i in 0..(native.group_count)(spec) {
            let c = (native.group_cargo)(spec, i);
            if c < NUM_CARGO && native.count(st, c) > 0 {
                cargo = c;
                break;
            }
        }
    }
    let mut root = (native.group)(spec, cargo);
    if root.is_null() {
        cargo = SG_DEFAULT;
        root = (native.group)(spec, cargo);
    }
    unsafe {
        (&raw mut (*state).cargo).write(cargo);
    }
    root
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
pub(crate) fn get_platform_info(
    axis: Axis,
    tile: u8,
    mut platforms: i32,
    mut length: i32,
    mut x: i32,
    mut y: i32,
    centred: bool,
) -> u32 {
    if axis == Axis::AXIS_X {
        std::mem::swap(&mut platforms, &mut length);
        std::mem::swap(&mut x, &mut y);
    }
    let mut result = 0;
    if centred {
        x = x.wrapping_sub(platforms / 2).clamp(-8, 7);
        y = y.wrapping_sub(length / 2).clamp(-8, 7);
        result |= (y as u32 & 15) | ((x as u32 & 15) << 4);
    } else {
        result |= (y.min(15) as u32 & 15)
            | ((length.wrapping_sub(y).wrapping_sub(1).min(15) as u32 & 15) << 4)
            | ((x.min(15) as u32 & 15) << 8)
            | ((platforms.wrapping_sub(x).wrapping_sub(1).min(15) as u32 & 15) << 12);
    }
    result
        | ((length.min(15) as u32 & 15) << 16)
        | ((platforms.min(15) as u32 & 15) << 20)
        | (u32::from(tile) << 24)
}
fn find_end(
    native: &Services,
    mut tile: u32,
    delta: i32,
    check_type: bool,
    check_axis: bool,
) -> u32 {
    let sid = (native.shared().station_index)(tile);
    let kind = if check_type {
        (native.commands().custom_rail_index)(tile)
    } else {
        0
    };
    let axis = if check_axis {
        (native.axis)(tile).0
    } else {
        AXIS_X
    };
    loop {
        let next = native
            .map()
            .tile_add(TileIndex(tile), delta, crate::map_func::native_check)
            .0;
        if (native.shared().tile_type)(next) != crate::tile_type::MP_STATION
            || (native.shared().station_index)(next) != sid
        {
            break;
        }
        if !crate::map_func::World::new(native.shared()).station_has_rail(next) {
            break;
        }
        if check_type && (native.commands().custom_rail_index)(next) != kind {
            break;
        }
        if check_axis && (native.axis)(next).0 != axis {
            break;
        }
        tile = next;
    }
    tile
}
fn platform(
    native: &Services,
    tile: u32,
    check_type: bool,
    check_axis: bool,
    centred: bool,
) -> u32 {
    let map = native.map();
    let sx = map.tile_x(TileIndex(find_end(
        native,
        tile,
        map.diff(-1, 0),
        check_type,
        check_axis,
    )));
    let sy = map.tile_y(TileIndex(find_end(
        native,
        tile,
        map.diff(0, -1),
        check_type,
        check_axis,
    )));
    let ex = map
        .tile_x(TileIndex(find_end(
            native,
            tile,
            map.diff(1, 0),
            check_type,
            check_axis,
        )))
        .wrapping_add(1);
    let ey = map
        .tile_y(TileIndex(find_end(
            native,
            tile,
            map.diff(0, 1),
            check_type,
            check_axis,
        )))
        .wrapping_add(1);
    get_platform_info(
        (native.axis)(tile),
        (native.shared().station_gfx)(tile),
        ex.wrapping_sub(sx) as i32,
        ey.wrapping_sub(sy) as i32,
        map.tile_x(TileIndex(tile)).wrapping_sub(sx) as i32,
        map.tile_y(TileIndex(tile)).wrapping_sub(sy) as i32,
        centred,
    )
}
fn continuation(native: &Services, tile: u32) -> u32 {
    use crate::direction_type::{
        DIAGDIR_NE, DIAGDIR_NW, DIAGDIR_SE, DIAGDIR_SW, DIR_E, DIR_N, DIR_NE, DIR_NW, DIR_S,
        DIR_SE, DIR_SW, DIR_W,
    };
    let (dirs, exits) = if (native.axis)(tile).0 == AXIS_X {
        (
            [DIR_SW, DIR_NE, DIR_SE, DIR_NW, DIR_S, DIR_E, DIR_W, DIR_N],
            [
                DIAGDIR_SW, DIAGDIR_NE, DIAGDIR_SE, DIAGDIR_NW, DIAGDIR_SW, DIAGDIR_NE, DIAGDIR_SW,
                DIAGDIR_NE,
            ],
        )
    } else {
        (
            [DIR_SE, DIR_NW, DIR_SW, DIR_NE, DIR_S, DIR_W, DIR_E, DIR_N],
            [
                DIAGDIR_SE, DIAGDIR_NW, DIAGDIR_SW, DIAGDIR_NE, DIAGDIR_SE, DIAGDIR_NW, DIAGDIR_SE,
                DIAGDIR_NW,
            ],
        )
    };
    let map = native.map();
    let mut result = 0;
    for i in 0..8 {
        let neighbour = (TileIndex(tile)
            + map.tile_offs_by_dir(Direction(dirs[i]), crate::map_func::native_check))
        .0;
        let bits =
            crate::track_func::track_status_to_track_bits_raw(crate::movement::track_status(
                native.shared(),
                neighbour,
                crate::transport_type::TRANSPORT_RAIL,
                0,
                INVALID_DIAGDIR,
            ));
        if bits != 0 {
            result |= 1 << (i + 8);
            if (native.shared().tile_type)(neighbour) == crate::tile_type::MP_TUNNELBRIDGE
                && crate::map_func::World::new(native.shared())
                    .get_tunnel_bridge_direction(TileIndex(neighbour))
                    .0
                    != exits[i]
            {
                continue;
            }
            if bits & crate::track_func::diagdir_reaches_tracks_raw(exits[i]) != 0 {
                result |= 1 << i;
            }
        }
    }
    result
}
unsafe fn cached_variable(state: *mut State, var: u8, out: *mut u32) -> bool {
    let (slot, typed, axis, centred) = match var {
        0x40 => (0, false, false, false),
        0x41 => (1, true, false, false),
        0x45 => (2, false, false, false),
        0x46 => (3, false, false, true),
        0x47 => (4, true, false, true),
        0x49 => (5, false, true, false),
        _ => return false,
    };
    let native = services();
    if unsafe { (*state).valid } & (1 << slot) == 0 {
        let tile = unsafe { (*state).tile };
        let value = if var == 0x45 {
            continuation(native, tile)
        } else {
            platform(native, tile, typed, axis, centred)
        };
        unsafe {
            (&raw mut (*state).cache)
                .cast::<u32>()
                .add(slot)
                .write(value);
            (&raw mut (*state).valid).write((*state).valid | (1 << slot));
        }
    }
    unsafe {
        out.write((&raw const (*state).cache).cast::<u32>().add(slot).read());
    }
    true
}
/// Canonical lazy parent selection. A null result is retried on the next call,
/// just as the native optional scope is absent until successful construction.
/// Scope storage remains a native common-Action2 shell; Rust owns its selection.
unsafe fn resolver_town(state: *mut State) -> *const crate::services::TownHandle {
    let town = unsafe { (*state).town };
    if !town.is_null() {
        return town;
    }
    let native = services();
    let st = unsafe { (*state).station };
    let tile = unsafe { (*state).tile };
    let town = if !st.is_null() {
        (native.commands().station_town)(st)
    } else if tile != crate::tile_type::INVALID_TILE {
        crate::town::spatial::closest(native.shared(), tile, u32::MAX)
    } else {
        ptr::null()
    };
    unsafe {
        (&raw mut (*state).town).write(town);
    }
    town
}
/// Materialize the common native parent frame after ending every owner read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_town_scope(
    state: *mut State,
    resolver: *mut c_void,
) -> *mut c_void {
    let town = unsafe { resolver_town(state) };
    if town.is_null() {
        return ptr::null_mut();
    }
    let readonly = unsafe { (*state).station.is_null() };
    (services().town_scope)(resolver, town, readonly)
}
/// Complete self/parent/default selection; native services retain only the
/// existing common evaluator's scope frames and base resolver operation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_scope(
    state: *mut State,
    resolver: *mut c_void,
    station_scope: *mut c_void,
    scope: u8,
    relative: u8,
) -> *mut c_void {
    unsafe {
        get_scope(
            state,
            resolver,
            station_scope,
            crate::newgrf_spritegroup::VarSpriteGroupScope(scope),
            relative,
        )
    }
}
/// `StationResolverObject::GetScope`.
///
/// # Safety
/// `state` is the evaluating object's live state and `resolver` its C++ object.
pub(crate) unsafe fn get_scope(
    state: *mut State,
    resolver: *mut c_void,
    station_scope: *mut c_void,
    scope: crate::newgrf_spritegroup::VarSpriteGroupScope,
    relative: u8,
) -> *mut c_void {
    match scope {
        crate::newgrf_spritegroup::VarSpriteGroupScope::VSG_SCOPE_SELF => return station_scope,
        crate::newgrf_spritegroup::VarSpriteGroupScope::VSG_SCOPE_PARENT => {
            let town = unsafe { openttd_rust_station_town_scope(state, resolver) };
            if !town.is_null() {
                return town;
            }
        }
        _ => {}
    }
    (services().default_scope)(resolver, scope.0, relative)
}
fn unhandled(variable: u8, available: *mut bool) -> u32 {
    debug!(grf, 1, "Unhandled station variable 0x{:X}", variable);
    unsafe {
        available.write(false);
    }
    u32::MAX
}
fn cargo_variable(
    native: &Services,
    st: *mut BaseStation,
    owner: *mut crate::station_service::Service,
    c: u8,
    var: u8,
    legacy: bool,
) -> u32 {
    match var {
        0x60 => {
            let count = native.count(st, c);
            if legacy { count } else { count.min(4095) }
        }
        0x63 | 0x68 => {
            let list = (native.cargo_owner)(st, c);
            if list.is_null() {
                return if var == 0x68 {
                    u32::from(crate::station_type::INVALID_STATION)
                } else {
                    0
                };
            }
            unsafe {
                if var == 0x68 {
                    u32::from((*list).get_first_station(&*native.cargo).0)
                } else {
                    (*list).periods_in_transit()
                }
            }
        }
        _ => unsafe {
            crate::station_service::newgrf_cargo_variable(owner, CargoType(c), var, legacy)
        },
    }
}
/// Complete station/waypoint virtual variable policy, also used by other native
/// resolver shells. Cargo/state/list owners are acquired at the original points.
pub(crate) unsafe fn station_base_variable(
    st: *mut BaseStation,
    file: *const c_void,
    variable: u8,
    parameter: u8,
    available: *mut bool,
) -> u32 {
    let native = services();
    if !(native.world().is_station)(st) {
        return match variable {
            0x48 | 0xf1..=0xf3 | 0xf6 | 0xf7 | 0x60..=0x65 => 0,
            0x8a => u32::from(crate::station_type::HVOT_WAYPOINT),
            0x8c..=0xec => match (variable - 0x8c) & 7 {
                3 => u32::from(crate::station_base::INITIAL_STATION_RATING),
                4 => u32::from(crate::station_type::INVALID_STATION),
                _ => 0,
            },
            _ => unhandled(variable, available),
        };
    }
    match variable {
        0x48 => {
            return unsafe {
                crate::station_service::acceptance_mask((native.world().owner)(st)).0 as u32
            };
        }
        0x8a => {
            // SAFETY: The resolver's live station; one byte-sized load.
            return u32::from(unsafe {
                *(native.shared().station_had_vehicle_of_type_field)(
                    (crate::animated_tile::services().as_station)(st),
                )
            });
        }
        0xf1 => {
            return if (native.commands().airport_tile)(st) != crate::tile_type::INVALID_TILE {
                u32::from(
                    (native.airport_ttd_type)(crate::newgrf_airport::station_spec(st, unsafe {
                        &*native.commands().airport_runtime
                    }))
                    .0,
                )
            } else {
                u32::from(crate::newgrf_airport::ATP_TTDP_LARGE)
            };
        }
        0xf2 | 0xf3 => {
            let stops = unsafe { &*(native.shared().road_stops)() };
            let stop = (stops.head)(st, variable == 0xf2);
            return if stop.is_null() {
                0
            } else {
                u32::from(unsafe { (*((stops.state)(stop))).status })
            };
        }
        0xf6 | 0xf7 => {
            let bits = unsafe {
                ((*native.commands().aircraft).airport_blocks)(
                    (crate::animated_tile::services().as_station)(st)
                )
                .read()
                .0
            };
            return if variable == 0xf6 {
                bits as u32
            } else {
                (bits >> 8) as u32 & 255
            };
        }
        _ => {}
    }
    if (0x60..=0x65).contains(&variable) || variable == 0x69 {
        let c = crate::cargo_registry::openttd_rust_cargo_translate(parameter, file, false);
        if !is_valid_cargo_type(c) {
            return match variable {
                0x62 => u32::MAX,
                0x64 => 0xff00,
                _ => 0,
            };
        }
        let owner = (native.world().owner)(st);
        return cargo_variable(native, st, owner, c, variable, false);
    }
    if (0x8c..=0xec).contains(&variable) {
        let c = ((variable - 0x8c) >> 3) & 15;
        let owner = (native.world().owner)(st);
        return match (variable - 0x8c) & 7 {
            0 => cargo_variable(native, st, owner, c, 0x60, true),
            1 => {
                native.count(st, c).min(4095) & 15
                    | (unsafe {
                        crate::station_service::newgrf_cargo_variable(
                            owner,
                            CargoType(c),
                            0x65,
                            true,
                        )
                    } << 4)
            }
            2 => cargo_variable(native, st, owner, c, 0x61, true),
            3 => cargo_variable(native, st, owner, c, 0x62, true),
            4 => cargo_variable(native, st, owner, c, 0x68, true),
            5 => cargo_variable(native, st, owner, c, 0x63, true),
            6 => cargo_variable(native, st, owner, c, 0x66, true),
            7 => cargo_variable(native, st, owner, c, 0x67, true),
            _ => unreachable!(),
        };
    }
    unhandled(variable, available)
}
fn land_info(native: &Services, file: *const c_void, tile: u32, axis: u8) -> u32 {
    let slope = crate::map_func::World::new(native.shared()).tile_slope(TileIndex(tile));
    let swap = axis == AXIS_Y
        && (slope & crate::slope_type::Slope::SLOPE_W != crate::slope_type::Slope::SLOPE_FLAT)
            != (slope & crate::slope_type::Slope::SLOPE_E != crate::slope_type::Slope::SLOPE_FLAT);
    (native.shared().nearby_tile_information)(tile, (native.shared().grf_file_version)(file) >= 8)
        ^ if swap { u32::from(SLOPE_EW) } else { 0 }
}
fn build_date(date: i32) -> u32 {
    date.wrapping_sub(crate::timer_game_common::DAYS_TILL_ORIGINAL_BASE_YEAR)
        .clamp(0, i32::from(u16::MAX)) as u32
}
/// Full scope policy. Field-sized observations end before common evaluator or
/// parent storage reentry; caches survive every `DoResolve` of this native shell.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_variable(
    state: *mut State,
    resolver: *const c_void,
    file: *const c_void,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    unsafe { get_variable(state, resolver, file, variable, parameter, available) }
}
/// `StationScopeResolver::GetVariable`.
///
/// # Safety
/// `state` is the evaluating object's live state and `available` is writable.
pub(crate) unsafe fn get_variable(
    state: *mut State,
    resolver: *const c_void,
    file: *const c_void,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let native = services();
    let st = unsafe { (*state).station };
    let tile = unsafe { (*state).tile };
    let spec = unsafe { (*state).spec };
    if st.is_null() {
        // Station does not exist, so we're in a purchase list or the land slope check callback.
        return match variable {
            // Platforms, tracks & position
            0x40 | 0x41 | 0x46 | 0x47 | 0x49 => 0x0211_0000,
            // Rail type (XXX Get current type from GUI?)
            0x42 => 0,
            // Station owner
            0x43 => (native.company)((native.shared().current_company)(), ptr::null()),
            // PBS status
            0x44 => 2,
            // Land info of nearby tile
            0x67 if unsafe { (*state).axis } != INVALID_AXIS
                && tile != crate::tile_type::INVALID_TILE =>
            {
                let axis = unsafe { (*state).axis };
                // only perform if it is required
                let nearby = if parameter != 0 {
                    (native.nearby_station)(parameter as u8, tile, crate::services::Axis(axis))
                } else {
                    tile
                };
                land_info(native, file, nearby, axis)
            }
            0x7a => (native.shared().specs().station().badges)(spec).get_badge_variable_result_raw(
                native.shared(),
                resolver,
                parameter,
            ),
            0xfa => build_date(crate::timer_game_common::calendar_date().0),
            _ => {
                unsafe {
                    available.write(false);
                }
                u32::MAX
            }
        };
    }
    let mut cached = 0;
    if unsafe { cached_variable(state, variable, &raw mut cached) } {
        return cached;
    }
    match variable {
        0x42 => {
            (native.shared().terrain_type)(tile)
                | (u32::from(crate::type_registry::openttd_rust_rail_reverse(
                    crate::map_func::World::new(native.shared()).get_rail_type_raw(tile),
                    (native.shared().specs().station().grffile)(spec).cast(),
                )) << 8)
        }
        0x43 => (native.company)((native.world().station_owner)(st), ptr::null()),
        0x44 => {
            if crate::map_func::World::new(native.shared()).station_reserved(tile) {
                7
            } else {
                4
            }
        }
        0x4a => {
            u32::from(unsafe { ((*crate::animated_tile::services().industry_tiles).frame)(tile) })
        }
        0x66 => {
            let nearby = if parameter != 0 {
                (native.shared().nearby_tile)(parameter as u8, tile)
            } else {
                tile
            };
            if (crate::animated_tile::services().rail_belongs)(st, nearby) {
                u32::from(unsafe {
                    ((*crate::animated_tile::services().industry_tiles).frame)(nearby)
                })
            } else {
                u32::MAX
            }
        }
        0x67 => {
            let axis = (native.axis)(tile).0;
            let nearby = if parameter != 0 {
                (native.shared().nearby_tile)(parameter as u8, tile)
            } else {
                tile
            };
            land_info(native, file, nearby, axis)
        }
        0x68 | 0x6a | 0x6b => {
            let nearby = (native.shared().nearby_tile)(parameter as u8, tile);
            if !crate::map_func::World::new(native.shared()).station_rail_raw(nearby) {
                return u32::MAX;
            }
            let index = (native.commands().custom_rail_index)(nearby);
            if variable == 0x6a && index == 0 {
                return 0;
            }
            if variable == 0x6b && index == 0 {
                return 0xfffe;
            }
            let origin_id = if variable != 0x6a {
                (native.identity)(st, (native.commands().custom_rail_index)(tile) as u8).grfid
            } else {
                0
            };
            let mut value = if variable == 0x68 {
                (u32::from((native.shared().station_gfx)(nearby) >> 1 & 3) << 12)
                    | (u32::from((native.axis)(tile).0 != (native.axis)(nearby).0) << 11)
                    | (u32::from((crate::animated_tile::services().rail_belongs)(st, nearby)) << 10)
            } else {
                0
            };
            if index != 0 {
                let base = (crate::pbs::Pbs::acquire(native.shared()).0.station)(nearby);
                let id = (native.identity)(base, index as u8);
                if variable == 0x6a {
                    return id.grfid;
                }
                if variable == 0x6b {
                    return if id.grfid == origin_id {
                        u32::from(id.local)
                    } else {
                        0xfffe
                    };
                }
                value |=
                    (1 << if id.grfid != origin_id { 9 } else { 8 }) | u32::from(id.local.min(255));
            }
            value
        }
        0x7a => (native.shared().specs().station().badges)(spec).get_badge_variable_result_raw(
            native.shared(),
            resolver,
            parameter,
        ),
        0x82 => 50,
        0x84 => (native.commands().string_id)(st),
        0x86 => 0,
        0xf0 => u32::from((native.world().facilities)(st)),
        0xfa => build_date((native.build_date)(st)),
        _ => unsafe { station_base_variable(st, file, variable, parameter as u8, available) },
    }
}
/// `StationResolverObject::ResolveReal`.
///
/// # Safety
/// `state` is the evaluating object's live state and `group` a live `RealSpriteGroup`.
pub(crate) unsafe fn resolve_real(
    common: &crate::newgrf_spritegroup::Services,
    state: *const State,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) -> *const crate::newgrf_spritegroup::SpriteGroup {
    let native = services();
    let st = unsafe { (*state).station };
    let loading = crate::newgrf_spritegroup::loading(common, group);
    if st.is_null() || !(native.world().is_station)(st) {
        return if loading.len > 0 {
            unsafe { *loading.data }
        } else {
            ptr::null()
        };
    }
    let c = unsafe { (*state).cargo };
    let mut cargo = match c {
        INVALID_CARGO | SG_PURCHASE | SG_DEFAULT_NA => 0,
        SG_DEFAULT => (0..NUM_CARGO).fold(0_u32, |n, c| n.wrapping_add(native.count(st, c))),
        _ => native.count(st, c),
    };
    let spec = (native.spec)(unsafe { (*state).spec });
    if spec.divide {
        let a = native.commands().rail_area(st);
        cargo /= u32::from(a.w) + u32::from(a.h);
    }
    cargo = cargo.min(0xfff);
    let threshold = u32::from(spec.threshold);
    if cargo > threshold {
        if loading.len > 0 {
            let set = cargo
                .wrapping_sub(threshold)
                .wrapping_mul(loading.len as u32)
                / 4096_u32.wrapping_sub(threshold);
            return unsafe { *loading.data.add(set as usize) };
        }
    } else {
        let loaded = crate::newgrf_spritegroup::loaded(common, group);
        if loaded.len > 0 {
            let set = cargo.wrapping_mul(loaded.len as u32) / threshold.wrapping_add(1);
            return unsafe { *loaded.data.add(set as usize) };
        }
    }
    if loading.len > 0 {
        unsafe { *loading.data }
    } else {
        ptr::null()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_random_bits(state: *const State) -> u32 {
    unsafe { get_random_bits(state) }
}
/// `StationScopeResolver::GetRandomBits`.
///
/// # Safety
/// `state` is the evaluating object's live state.
pub(crate) unsafe fn get_random_bits(state: *const State) -> u32 {
    let native = services();
    let st = unsafe { (*state).station };
    let tile = unsafe { (*state).tile };
    (if st.is_null() {
        0
    } else {
        u32::from((native.station_random)(st))
    }) | if tile == crate::tile_type::INVALID_TILE {
        0
    } else {
        u32::from((native.tile_random)(tile)) << 16
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_random_triggers(state: *const State) -> u32 {
    unsafe { get_random_triggers(state) }
}
/// `StationScopeResolver::GetRandomTriggers`.
///
/// # Safety
/// As [`get_random_bits`].
pub(crate) unsafe fn get_random_triggers(state: *const State) -> u32 {
    let st = unsafe { (*state).station };
    if st.is_null() {
        0
    } else {
        u32::from((services().waiting)(st))
    }
}
/// Canonical existing-goods count used by other feature root selectors.
/// The station resolver services are installed before synchronous gameplay.
pub(crate) fn cargo_count(st: *mut BaseStation, cargo: u8) -> u32 {
    services().count(st, cargo)
}
/// `GetEmptyMask`: get a mask of the cargo types that are empty at the station.
pub(crate) fn get_empty_mask(st: *mut BaseStation) -> CargoTypes {
    CargoTypes(services().get_empty_mask(st))
}
/// Kept out of line: the PBS comparison probe interposes this symbol
/// (`tools/simulation/rails.py`'s `pbs_interpose`), so a Rust caller such as
/// `animated_tile::rail_event` must call it, not an inlined copy of its shim.
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_randomisation(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo: u8,
) {
    trigger_station_randomisation(
        st,
        TileIndex(tile),
        crate::station_type::StationRandomTrigger(trigger),
        CargoType(cargo),
    );
}
/// `TriggerStationRandomisation`: trigger station randomisation of station `st` at `tile`
/// for `trigger`, limited to `cargo` unless it is `INVALID_CARGO`.
pub(crate) fn trigger_station_randomisation(
    st: *mut BaseStation,
    tile: TileIndex,
    trigger: crate::station_type::StationRandomTrigger,
    cargo: CargoType,
) {
    let (tile, trigger, cargo) = (tile.0, trigger.0, cargo.0);
    let native = services();
    let mask = (native.cached_cargo)(st);
    if mask == 0 || is_valid_cargo_type(cargo) && mask & 1_u64.wrapping_shl(u32::from(cargo)) == 0 {
        return;
    }
    let empty = if trigger == SRT_CARGO_TAKEN {
        native.get_empty_mask(st)
    } else {
        0
    };
    (native.set_waiting)(
        st,
        (native.waiting)(st) | (1_u8.wrapping_shl(u32::from(trigger))),
    );
    let a = crate::animated_tile::services();
    let area = rail_tile_area(
        unsafe { &*a.shared },
        st,
        tile,
        if trigger <= SRT_CARGO_TAKEN {
            TA_WHOLE
        } else {
            TA_PLATFORM
        },
    );
    let map = native.map();
    let mut whole = 0;
    let mut used = 0;
    for y in 0..area.h {
        for x in 0..area.w {
            let t = area
                .tile
                .0
                .wrapping_add(map.diff(i32::from(x), i32::from(y)).cast_unsigned());
            if !(a.rail_belongs)(st, t) {
                continue;
            }
            let spec = (a.rail_spec)(t);
            if spec.is_null() {
                continue;
            }
            let triggers = (native.spec_cargo)(spec);
            if trigger == SRT_CARGO_TAKEN && triggers & !empty != 0 {
                continue;
            }
            if !is_valid_cargo_type(cargo) || triggers & 1_u64.wrapping_shl(u32::from(cargo)) != 0 {
                let r = (native.resolve_random)(spec, st, t, (native.waiting)(st));
                used |= r.used;
                if r.reseed != 0 {
                    whole |= r.reseed;
                    let bits = r.reseed >> 16;
                    let random = u32::from((native.tile_random)(t)) & !bits
                        | native.shared().random() & bits;
                    (native.commands().set_random_bits)(t, random as u8);
                    (native.shared().mark_dirty)(t);
                }
            }
        }
    }
    (native.set_waiting)(st, (native.waiting)(st) & !used);
    if whole & 0xffff != 0 {
        // The native compound assignments publish the cleared station bits
        // before Random, then read the live bits again for the final OR.
        (native.set_random)(st, (u32::from((native.station_random)(st)) & !whole) as u16);
        let random = native.shared().random() & whole;
        (native.set_random)(st, (u32::from((native.station_random)(st)) | random) as u16);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_callback(
    cb: u16,
    p1: u32,
    p2: u32,
    spec: *const RailSpec,
    st: *mut BaseStation,
    tile: u32,
    regs: *mut i32,
    count: usize,
) -> u16 {
    (services().resolve_callback)(cb, p1, p2, spec, st, tile, INVALID_AXIS, regs, count)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_slope_check(
    out: *mut CommandCost,
    north: u32,
    tile: u32,
    spec: *const RailSpec,
    axis: u8,
    length: u8,
    tracks: u8,
) {
    let native = services();
    let map = native.map();
    let diff = tile.wrapping_sub(north);
    let slope = u32::from(
        crate::map_func::World::new(native.shared())
            .tile_slope(TileIndex(tile))
            .0,
    );
    let swap =
        axis == AXIS_Y && (slope & u32::from(SLOPE_W) != 0) != (slope & u32::from(SLOPE_E) != 0);
    let p1 = (slope << 4) | (slope ^ if swap { u32::from(SLOPE_EW) } else { 0 });
    let p2 = u32::from(tracks) << 24
        | u32::from(length) << 16
        | if axis == AXIS_Y {
            map.tile_x(TileIndex(diff)) << 8 | map.tile_y(TileIndex(diff))
        } else {
            map.tile_y(TileIndex(diff)) << 8 | map.tile_x(TileIndex(diff))
        };
    let mut r = SlopeResult {
        callback: 0,
        registers: [0; 16],
    };
    r.callback = (native.resolve_callback)(
        crate::newgrf_callbacks::CBID_STATION_LAND_SLOPE_CHECK.0,
        p1,
        p2,
        spec,
        ptr::null_mut(),
        tile,
        axis,
        r.registers.as_mut_ptr(),
        16,
    );
    if r.callback == crate::newgrf_callbacks::CALLBACK_FAILED {
        unsafe {
            ((*native.commands().cost).zero)(out);
        }
        return;
    }
    let a = crate::animated_tile::services();
    let b = unsafe { &*a.station };
    if !(b.version8)(spec) {
        r.callback ^= 1 << 10;
    }
    (native.slope_error)(out, &raw const r, spec);
}
crate::abi::layouts! {
    fn abi_layout;
 "OpenTTDStationResolverState" ["station_service"] => State { station, spec, town, tile, cargo, axis, valid, cache };
 "OpenTTDStationSpecIdentity" ["station_service"] => SpecIdentity { grfid, local };
 "OpenTTDStationReseed" ["station_service"] => Reseed { reseed, used };
 "OpenTTDStationResolverSpec" ["station_service"] => Spec { threshold, divide };
 "OpenTTDStationSlopeResult" ["station_service"] => SlopeResult { callback, registers };
 "OpenTTDStationResolverServices" ["station_service"] => Services {
 shared, cargo, cargo_owner, group_count, group_cargo, group, spec, axis, tile_random, station_random, waiting, set_waiting, set_random,
 cached_cargo, spec_cargo, resolve_random, resolve_callback, company, nearby_station, build_date, airport_ttd_type, identity, town_scope, default_scope, slope_error
 };
}

/// Direct caller with no result-register span.
pub(crate) fn callback(
    cb: u16,
    p1: u32,
    p2: u32,
    spec: *const RailSpec,
    st: *mut BaseStation,
    tile: u32,
) -> u16 {
    openttd_rust_station_callback(cb, p1, p2, spec, st, tile, ptr::null_mut(), 0)
}
/// Command callers use the original fixed X axis and platform ordering.
pub(crate) fn platform_info(gfx: u8, length: u8, tracks: u8, x: u8, y: u8) -> u32 {
    get_platform_info(
        Axis::AXIS_X,
        gfx,
        i32::from(length),
        i32::from(tracks),
        i32::from(x),
        i32::from(y),
        false,
    )
}

/// `newgrf_station.h`: axis-independent layout dimensions.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_layout_key(platforms: u8, length: u8) -> u16 {
    get_station_layout_key(platforms, length)
}
pub(crate) const fn get_station_layout_key(platforms: u8, length: u8) -> u16 {
    (length as u16) << 8 | platforms as u16
}
/// Both station and road-stop classes accept the historical high-byte-FF extension.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_is_waypoint_class_abi(global_id: u32) -> u8 {
    u8::from(is_waypoint_class(global_id))
}
pub(crate) const fn is_waypoint_class(global_id: u32) -> bool {
    global_id == STATION_CLASS_LABEL_WAYPOINT
        || crate::bitmath_func::gb(global_id, 24, 8) == u8::MAX as u32
}

/// Waypoint class label from `newgrf_station.h`.
pub(crate) const STATION_CLASS_LABEL_WAYPOINT: u32 = u32::from_be_bytes(*b"WAYP");

/// Native station class index, retaining every original uint16 value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationClassID(pub u16);
impl StationClassID {
    /// Lowest valid class index.
    pub const STAT_CLASS_BEGIN: Self = Self(0);
    /// Default station class.
    pub const STAT_CLASS_DFLT: Self = Self(0);
    /// Waypoint class.
    pub const STAT_CLASS_WAYP: Self = Self(1);
    /// Maximum number of classes.
    pub const STAT_CLASS_MAX: Self = Self(u16::MAX);
}

/// Default station class label.
pub const STATION_CLASS_LABEL_DEFAULT: u32 = u32::from_be_bytes(*b"DFLT");

/// `StationClass`: the class registry of the station specs.
pub(crate) type StationClass = crate::newgrf_class::NewGRFClass<crate::station_cmd::RailSpec>;

static STATION_REGISTRY: GameState<Registry<crate::station_cmd::RailSpec>> =
    GameState::new(Registry::new());
static STATION_SERVICES: GameState<
    *const crate::newgrf_class::Services<crate::station_cmd::RailSpec>,
> = GameState::new(std::ptr::null());
impl ClassSpec for crate::station_cmd::RailSpec {
    type Index = crate::newgrf_station::StationClassID;
    type Triggers = u16;
    const SPEC_SERVICES: fn(&Specs) -> &SpecServices<Self, Self::Triggers> = Specs::station;
    fn registry() -> *mut Registry<Self> {
        STATION_REGISTRY.get()
    }
    fn services_slot() -> &'static GameState<*const crate::newgrf_class::Services<Self>> {
        &STATION_SERVICES
    }
    /// `StationClass::IsUIAvailable`.
    fn is_ui_available(_class: crate::newgrf_class::ClassRef<Self>, _index: u32) -> bool {
        true
    }
    /// `StationClass::InsertDefaults`.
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

/// Native station specification flag bit position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationSpecFlag(pub u8);
#[allow(non_upper_case_globals)]
impl StationSpecFlag {
    /// Use a different sprite set for ground sprites.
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

/// Native station specification flags, including unnamed bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationSpecFlags(pub u8);
impl StationSpecFlags {
    /// Native `EnumBitSet::Test`.
    #[must_use]
    pub const fn test(self, flag: StationSpecFlag) -> bool {
        (self.0 as u64) & (1_u64 << flag.0) != 0
    }
}

/// Original nested `StationSpec` tile flag vocabulary.
pub mod station_spec {
    /// Native tile flag bit position.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct TileFlag(pub u8);
    #[allow(non_upper_case_globals)]
    impl TileFlag {
        /// Tile should contain catenary pylons.
        pub const Pylons: Self = Self(0);
        /// Tile should not contain catenary wires.
        pub const NoWires: Self = Self(1);
        /// Tile is blocked to vehicles.
        pub const Blocked: Self = Self(2);
    }
    /// Native station tile flags, including unnamed bits.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct TileFlags(pub u8);
    impl TileFlags {
        /// Native `EnumBitSet::Test`.
        #[must_use]
        pub const fn test(self, flag: TileFlag) -> bool {
            (self.0 as u64) & (1_u64 << flag.0) != 0
        }
    }
}
